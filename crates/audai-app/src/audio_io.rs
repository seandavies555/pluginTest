use anyhow::{Context, Result, anyhow, bail};
use audai_dsp::chain::StereoFilterChain;
use audai_dsp::noise::PinkNoiseGenerator;
use audai_engine::hardware::{DryRunHardwareSink, HardwareEqSink, ProcessingTarget};
use audai_engine::rt::RtEngine;
use audai_engine::state::EngineShared;
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{
    Device, FromSample, Host, I24, Sample, SampleFormat, SizedSample, Stream, StreamConfig,
};
use serde::{Deserialize, Serialize};
use std::cell::UnsafeCell;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

const DRIFT_RING_SAMPLES: usize = 32768;
const MAX_CALLBACK_FRAMES: usize = 4096;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub(crate) enum StandaloneAudioMode {
    #[default]
    PinkNoiseCalibration,
    LivePassthrough,
    ExternalAmpTap,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct ChannelPair {
    pub(crate) left: u16,
    pub(crate) right: u16,
}

impl Default for ChannelPair {
    fn default() -> Self {
        Self { left: 0, right: 1 }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct AudioRoutingConfig {
    #[serde(default)]
    pub(crate) host_name: Option<String>,
    #[serde(default)]
    pub(crate) mode: StandaloneAudioMode,
    #[serde(default)]
    pub(crate) output_device: Option<String>,
    #[serde(default)]
    pub(crate) mic_device: Option<String>,
    #[serde(default)]
    pub(crate) ref_device: Option<String>,
    #[serde(default)]
    pub(crate) out_channels: ChannelPair,
    #[serde(default = "default_mic_channels")]
    pub(crate) mic_channels: ChannelPair,
    #[serde(default)]
    pub(crate) ref_channels: ChannelPair,
    #[serde(default)]
    pub(crate) tap_send_pink_noise: bool,
}

const fn default_mic_channels() -> ChannelPair {
    ChannelPair { left: 0, right: 0 }
}

impl Default for AudioRoutingConfig {
    fn default() -> Self {
        Self {
            host_name: None,
            mode: StandaloneAudioMode::PinkNoiseCalibration,
            output_device: None,
            mic_device: None,
            ref_device: None,
            out_channels: ChannelPair::default(),
            mic_channels: default_mic_channels(),
            ref_channels: ChannelPair::default(),
            tap_send_pink_noise: false,
        }
    }
}

#[derive(Debug, Clone)]
pub(crate) struct DeviceInfo {
    pub(crate) name: String,
    pub(crate) channels: u16,
}

#[derive(Debug, Clone, Default)]
pub(crate) struct AudioDeviceInventory {
    pub(crate) hosts: Vec<String>,
    pub(crate) active_host: String,
    pub(crate) inputs: Vec<DeviceInfo>,
    pub(crate) outputs: Vec<DeviceInfo>,
}

impl AudioDeviceInventory {
    pub(crate) fn scan(host_name: Option<&str>) -> Self {
        let available = cpal::available_hosts();
        let hosts: Vec<String> = available.iter().map(|id| id.name().to_owned()).collect();
        let (active_host, host) = resolve_host(host_name);

        let inputs = host.input_devices().map_or_default(|iter| {
            iter.filter_map(|d| {
                let name = device_name(&d)?;
                let channels = d.default_input_config().ok().map_or(2, |c| c.channels());
                Some(DeviceInfo { name, channels })
            })
            .collect()
        });
        let outputs = host.output_devices().map_or_default(|iter| {
            iter.filter_map(|d| {
                let name = device_name(&d)?;
                let channels = d.default_output_config().ok().map_or(2, |c| c.channels());
                Some(DeviceInfo { name, channels })
            })
            .collect()
        });
        Self { hosts, active_host, inputs, outputs }
    }

    pub(crate) fn input_channels(&self, name: Option<&str>) -> u16 {
        name.and_then(|n| self.inputs.iter().find(|d| d.name == n))
            .or_else(|| self.inputs.first())
            .map_or(2, |d| d.channels.max(1))
    }

    pub(crate) fn output_channels(&self, name: Option<&str>) -> u16 {
        name.and_then(|n| self.outputs.iter().find(|d| d.name == n))
            .or_else(|| self.outputs.first())
            .map_or(2, |d| d.channels.max(1))
    }
}

fn resolve_host(requested: Option<&str>) -> (String, Host) {
    if let Some(wanted) = requested {
        for id in cpal::available_hosts() {
            if id.name().eq_ignore_ascii_case(wanted)
                && let Ok(host) = cpal::host_from_id(id)
            {
                return (id.name().to_owned(), host);
            }
        }
    }
    let host = cpal::default_host();
    (host.id().name().to_owned(), host)
}

struct SampleSpsc {
    buf: Box<[UnsafeCell<f32>]>,
    mask: usize,
    head: AtomicUsize,
    tail: AtomicUsize,
}

// SAFETY: Single producer (cpal input callback) writes `buf[head & mask]` and publishes via
// Release; single consumer (output/tap callback) reads `buf[tail & mask]` after Acquire.
unsafe impl Send for SampleSpsc {}
unsafe impl Sync for SampleSpsc {}

impl SampleSpsc {
    fn new(capacity: usize) -> Arc<Self> {
        let cap = capacity.next_power_of_two().max(1024);
        let buf = (0..cap).map(|_| UnsafeCell::new(0.0)).collect::<Vec<_>>().into_boxed_slice();
        Arc::new(Self { buf, mask: cap - 1, head: AtomicUsize::new(0), tail: AtomicUsize::new(0) })
    }

    fn push(&self, sample: f32) {
        let head = self.head.load(Ordering::Relaxed);
        let tail = self.tail.load(Ordering::Acquire);
        if head.wrapping_sub(tail) >= self.buf.len() {
            self.tail.store(tail.wrapping_add(1), Ordering::Release);
        }
        // SAFETY: Producer owns slot `head & mask`.
        unsafe { *self.buf[head & self.mask].get() = sample };
        self.head.store(head.wrapping_add(1), Ordering::Release);
    }

    fn pop(&self) -> Option<f32> {
        let tail = self.tail.load(Ordering::Relaxed);
        let head = self.head.load(Ordering::Acquire);
        if tail == head {
            return None;
        }
        // SAFETY: Producer published slot `tail & mask`.
        let val = unsafe { *self.buf[tail & self.mask].get() };
        self.tail.store(tail.wrapping_add(1), Ordering::Release);
        Some(val)
    }

    fn available(&self) -> usize {
        let head = self.head.load(Ordering::Acquire);
        let tail = self.tail.load(Ordering::Relaxed);
        head.wrapping_sub(tail)
    }

    fn discard(&self, count: usize) {
        let avail = self.available().min(count);
        let tail = self.tail.load(Ordering::Relaxed);
        self.tail.store(tail.wrapping_add(avail), Ordering::Release);
    }
}

pub(crate) struct ActiveAudioSession {
    _streams: Vec<Stream>,
    pub(crate) sample_rate: f32,
    pub(crate) host_label: String,
}

impl ActiveAudioSession {
    pub(crate) fn start(
        routing: &AudioRoutingConfig,
        shared: Arc<EngineShared>,
        initial_chain: Option<StereoFilterChain>,
    ) -> Result<Self> {
        let (host_label, host) = resolve_host(routing.host_name.as_deref());

        let is_external = matches!(routing.mode, StandaloneAudioMode::ExternalAmpTap);
        shared.update_config(|cfg| {
            cfg.processing_target = if is_external {
                ProcessingTarget::ExternalHardware
            } else {
                ProcessingTarget::LocalInline
            };
        });

        if is_external && !routing.tap_send_pink_noise {
            return start_monitor_only_tap(&host, host_label, routing, shared, initial_chain);
        }

        start_output_driven(&host, host_label, routing, shared, initial_chain, is_external)
    }
}

fn start_monitor_only_tap(
    host: &Host,
    host_label: String,
    routing: &AudioRoutingConfig,
    shared: Arc<EngineShared>,
    initial_chain: Option<StereoFilterChain>,
) -> Result<ActiveAudioSession> {
    let ref_dev = find_input_device(host, routing.ref_device.as_deref())
        .ok_or_else(|| anyhow!("No reference input device available"))?;
    let mic_dev = find_input_device(host, routing.mic_device.as_deref())
        .ok_or_else(|| anyhow!("No measurement mic input device available"))?;

    let ref_supported = ref_dev.default_input_config().context("No default ref input config")?;
    let sample_rate = ref_supported.sample_rate() as f32;
    let same_device = devices_match(&ref_dev, &mic_dev);

    let mut rt = RtEngine::spawn_with_hardware(
        sample_rate,
        2,
        2,
        MAX_CALLBACK_FRAMES,
        shared,
        initial_chain,
        Some(Box::new(DryRunHardwareSink::new())),
    );
    let mut main_l = vec![0.0_f32; MAX_CALLBACK_FRAMES];
    let mut main_r = vec![0.0_f32; MAX_CALLBACK_FRAMES];
    let mut aux_l = vec![0.0_f32; MAX_CALLBACK_FRAMES];
    let mut aux_r = vec![0.0_f32; MAX_CALLBACK_FRAMES];

    let ref_pair = routing.ref_channels;
    let mic_pair = routing.mic_channels;

    if same_device {
        let ref_channels = usize::from(ref_supported.channels()).max(1);
        let stream = build_input_stream_any(&ref_dev, &ref_supported, move |samples| {
            let total_frames = samples.len() / ref_channels;
            let mut offset = 0;
            while offset < total_frames {
                let n = (total_frames - offset).min(MAX_CALLBACK_FRAMES);
                for i in 0..n {
                    let base = (offset + i) * ref_channels;
                    let frame = &samples[base..base + ref_channels];
                    main_l[i] = read_ch(frame, ref_pair.left);
                    main_r[i] = read_ch(frame, ref_pair.right);
                    aux_l[i] = read_ch(frame, mic_pair.left);
                    aux_r[i] = read_ch(frame, mic_pair.right);
                }
                let mut main_slices: [&mut [f32]; 2] = [&mut main_l[..n], &mut main_r[..n]];
                let aux_slices: [&[f32]; 2] = [&aux_l[..n], &aux_r[..n]];
                rt.process(&mut main_slices, &aux_slices);
                offset += n;
            }
        })?;
        stream.play().context("Failed to start combined tap input stream")?;
        return Ok(ActiveAudioSession { _streams: vec![stream], sample_rate, host_label });
    }

    let mic_ring_l = SampleSpsc::new(DRIFT_RING_SAMPLES);
    let mic_ring_r = SampleSpsc::new(DRIFT_RING_SAMPLES);
    let mic_stream =
        build_ring_input_stream(&mic_dev, mic_pair, mic_ring_l.clone(), mic_ring_r.clone())?;

    let ref_channels = usize::from(ref_supported.channels()).max(1);
    let ref_stream = build_input_stream_any(&ref_dev, &ref_supported, move |samples| {
        let total_frames = samples.len() / ref_channels;
        let mut offset = 0;
        while offset < total_frames {
            let n = (total_frames - offset).min(MAX_CALLBACK_FRAMES);
            for i in 0..n {
                let base = (offset + i) * ref_channels;
                let frame = &samples[base..base + ref_channels];
                main_l[i] = read_ch(frame, ref_pair.left);
                main_r[i] = read_ch(frame, ref_pair.right);
            }
            drain_stereo(&mic_ring_l, &mic_ring_r, &mut aux_l[..n], &mut aux_r[..n]);
            let mut main_slices: [&mut [f32]; 2] = [&mut main_l[..n], &mut main_r[..n]];
            let aux_slices: [&[f32]; 2] = [&aux_l[..n], &aux_r[..n]];
            rt.process(&mut main_slices, &aux_slices);
            offset += n;
        }
    })?;

    mic_stream.play().context("Failed to start mic input stream")?;
    ref_stream.play().context("Failed to start reference input stream")?;

    Ok(ActiveAudioSession { _streams: vec![mic_stream, ref_stream], sample_rate, host_label })
}

fn start_output_driven(
    host: &Host,
    host_label: String,
    routing: &AudioRoutingConfig,
    shared: Arc<EngineShared>,
    initial_chain: Option<StereoFilterChain>,
    is_external: bool,
) -> Result<ActiveAudioSession> {
    let out_device = find_output_device(host, routing.output_device.as_deref())?;
    let out_supported = out_device.default_output_config().context("No default output config")?;
    let sample_rate = out_supported.sample_rate() as f32;
    let out_channels = usize::from(out_supported.channels()).max(1);

    let mic_ring_l = SampleSpsc::new(DRIFT_RING_SAMPLES);
    let mic_ring_r = SampleSpsc::new(DRIFT_RING_SAMPLES);
    let ref_ring_l = SampleSpsc::new(DRIFT_RING_SAMPLES);
    let ref_ring_r = SampleSpsc::new(DRIFT_RING_SAMPLES);

    let mut input_streams = open_paired_input_streams(
        host,
        routing,
        mic_ring_l.clone(),
        mic_ring_r.clone(),
        ref_ring_l.clone(),
        ref_ring_r.clone(),
    )?;

    let hardware_sink: Option<Box<dyn HardwareEqSink>> =
        if is_external { Some(Box::new(DryRunHardwareSink::new())) } else { None };
    let mut rt = RtEngine::spawn_with_hardware(
        sample_rate,
        2,
        2,
        MAX_CALLBACK_FRAMES,
        shared,
        initial_chain,
        hardware_sink,
    );
    let mut pink = PinkNoiseGenerator::default();
    let mut buf_l = vec![0.0_f32; MAX_CALLBACK_FRAMES];
    let mut buf_r = vec![0.0_f32; MAX_CALLBACK_FRAMES];
    let mut aux_l = vec![0.0_f32; MAX_CALLBACK_FRAMES];
    let mut aux_r = vec![0.0_f32; MAX_CALLBACK_FRAMES];

    let mode = routing.mode;
    let out_pair = routing.out_channels;

    let out_stream = build_output_stream_any(&out_device, &out_supported, move |out_buf| {
        out_buf.fill(0.0);
        let total_frames = out_buf.len() / out_channels;
        let mut offset = 0;
        while offset < total_frames {
            let frames = (total_frames - offset).min(MAX_CALLBACK_FRAMES);
            let main_l = &mut buf_l[..frames];
            let main_r = &mut buf_r[..frames];
            let mic_l = &mut aux_l[..frames];
            let mic_r = &mut aux_r[..frames];

            match mode {
                StandaloneAudioMode::PinkNoiseCalibration | StandaloneAudioMode::ExternalAmpTap => {
                    pink.fill_stereo(main_l, main_r);
                }
                StandaloneAudioMode::LivePassthrough => {
                    drain_stereo(&ref_ring_l, &ref_ring_r, main_l, main_r);
                }
            }

            drain_stereo(&mic_ring_l, &mic_ring_r, mic_l, mic_r);

            let mut main_slices: [&mut [f32]; 2] = [main_l, main_r];
            let aux_slices: [&[f32]; 2] = [mic_l, mic_r];
            rt.process(&mut main_slices, &aux_slices);

            let ch_l = usize::from(out_pair.left).min(out_channels - 1);
            let ch_r = usize::from(out_pair.right).min(out_channels - 1);
            for i in 0..frames {
                let base = (offset + i) * out_channels;
                out_buf[base + ch_l] = main_slices[0][i];
                if ch_r != ch_l {
                    out_buf[base + ch_r] = main_slices[1][i];
                }
            }
            offset += frames;
        }
    })?;

    for s in &input_streams {
        s.play().context("Failed to start input stream")?;
    }
    out_stream.play().context("Failed to start output stream")?;

    input_streams.push(out_stream);
    Ok(ActiveAudioSession { _streams: input_streams, sample_rate, host_label })
}

fn open_paired_input_streams(
    host: &Host,
    routing: &AudioRoutingConfig,
    mic_ring_l: Arc<SampleSpsc>,
    mic_ring_r: Arc<SampleSpsc>,
    ref_ring_l: Arc<SampleSpsc>,
    ref_ring_r: Arc<SampleSpsc>,
) -> Result<Vec<Stream>> {
    let needs_ref_input = matches!(routing.mode, StandaloneAudioMode::LivePassthrough);
    let mic_dev = find_input_device(host, routing.mic_device.as_deref());
    let ref_dev =
        if needs_ref_input { find_input_device(host, routing.ref_device.as_deref()) } else { None };

    let mut streams = Vec::new();
    match (mic_dev, ref_dev) {
        (Some(mic_d), Some(ref_d)) if devices_match(&mic_d, &ref_d) => {
            streams.push(build_dual_ring_input_stream(
                &mic_d,
                routing.ref_channels,
                routing.mic_channels,
                ref_ring_l,
                ref_ring_r,
                mic_ring_l,
                mic_ring_r,
            )?);
        }
        (mic_opt, ref_opt) => {
            if let Some(mic_d) = mic_opt {
                streams.push(build_ring_input_stream(
                    &mic_d,
                    routing.mic_channels,
                    mic_ring_l,
                    mic_ring_r,
                )?);
            }
            if let Some(ref_d) = ref_opt {
                streams.push(build_ring_input_stream(
                    &ref_d,
                    routing.ref_channels,
                    ref_ring_l,
                    ref_ring_r,
                )?);
            }
        }
    }
    Ok(streams)
}

fn read_ch(frame: &[f32], ch: u16) -> f32 {
    if frame.is_empty() {
        return 0.0;
    }
    frame[usize::from(ch).min(frame.len() - 1)]
}

fn drain_stereo(ring_l: &SampleSpsc, ring_r: &SampleSpsc, dst_l: &mut [f32], dst_r: &mut [f32]) {
    let high_water = dst_l.len() * 8;
    if ring_l.available() > high_water {
        let excess = ring_l.available() - dst_l.len() * 2;
        ring_l.discard(excess);
        ring_r.discard(excess);
    }

    for (l, r) in dst_l.iter_mut().zip(dst_r.iter_mut()) {
        *l = ring_l.pop().unwrap_or(0.0);
        *r = ring_r.pop().unwrap_or(*l);
    }
}

fn build_ring_input_stream(
    device: &Device,
    pair: ChannelPair,
    ring_l: Arc<SampleSpsc>,
    ring_r: Arc<SampleSpsc>,
) -> Result<Stream> {
    let supported = device.default_input_config().context("No default input config")?;
    let channels = usize::from(supported.channels()).max(1);
    build_input_stream_any(device, &supported, move |samples| {
        for frame in samples.chunks_exact(channels) {
            ring_l.push(read_ch(frame, pair.left));
            ring_r.push(read_ch(frame, pair.right));
        }
    })
}

fn build_dual_ring_input_stream(
    device: &Device,
    ref_pair: ChannelPair,
    mic_pair: ChannelPair,
    ref_l: Arc<SampleSpsc>,
    ref_r: Arc<SampleSpsc>,
    mic_l: Arc<SampleSpsc>,
    mic_r: Arc<SampleSpsc>,
) -> Result<Stream> {
    let supported = device.default_input_config().context("No default input config")?;
    let channels = usize::from(supported.channels()).max(1);
    build_input_stream_any(device, &supported, move |samples| {
        for frame in samples.chunks_exact(channels) {
            ref_l.push(read_ch(frame, ref_pair.left));
            ref_r.push(read_ch(frame, ref_pair.right));
            mic_l.push(read_ch(frame, mic_pair.left));
            mic_r.push(read_ch(frame, mic_pair.right));
        }
    })
}

fn build_input_stream_any<F>(
    device: &Device,
    supported: &cpal::SupportedStreamConfig,
    on_samples: F,
) -> Result<Stream>
where
    F: FnMut(&[f32]) + Send + 'static,
{
    let fmt = supported.sample_format();
    let cfg: StreamConfig = (*supported).into();
    match fmt {
        SampleFormat::F32 => build_input_typed::<f32, _>(device, cfg, on_samples),
        SampleFormat::I16 => build_input_typed::<i16, _>(device, cfg, on_samples),
        SampleFormat::I24 => build_input_typed::<I24, _>(device, cfg, on_samples),
        SampleFormat::I32 => build_input_typed::<i32, _>(device, cfg, on_samples),
        SampleFormat::U16 => build_input_typed::<u16, _>(device, cfg, on_samples),
        SampleFormat::F64 => build_input_typed::<f64, _>(device, cfg, on_samples),
        other @ (SampleFormat::I8
        | SampleFormat::I64
        | SampleFormat::U8
        | SampleFormat::U24
        | SampleFormat::U32
        | SampleFormat::U64
        | SampleFormat::DsdU8
        | SampleFormat::DsdU16
        | SampleFormat::DsdU32
        | _) => bail!("Unsupported input sample format: {other:?}"),
    }
}

fn build_input_typed<T, F>(device: &Device, cfg: StreamConfig, mut on_samples: F) -> Result<Stream>
where
    T: SizedSample + Sample,
    f32: FromSample<T>,
    F: FnMut(&[f32]) + Send + 'static,
{
    let mut scratch = Vec::with_capacity(MAX_CALLBACK_FRAMES * usize::from(cfg.channels).max(1));
    let stream = device.build_input_stream(
        cfg,
        move |data: &[T], _| {
            scratch.clear();
            scratch.extend(data.iter().map(|&s| f32::from_sample(s)));
            on_samples(&scratch);
        },
        |err| eprintln!("Input stream error: {err}"),
        None,
    )?;
    Ok(stream)
}

fn build_output_stream_any<F>(
    device: &Device,
    supported: &cpal::SupportedStreamConfig,
    on_render: F,
) -> Result<Stream>
where
    F: FnMut(&mut [f32]) + Send + 'static,
{
    let fmt = supported.sample_format();
    let cfg: StreamConfig = (*supported).into();
    match fmt {
        SampleFormat::F32 => build_output_typed::<f32, _>(device, cfg, on_render),
        SampleFormat::I16 => build_output_typed::<i16, _>(device, cfg, on_render),
        SampleFormat::I24 => build_output_typed::<I24, _>(device, cfg, on_render),
        SampleFormat::I32 => build_output_typed::<i32, _>(device, cfg, on_render),
        SampleFormat::U16 => build_output_typed::<u16, _>(device, cfg, on_render),
        SampleFormat::F64 => build_output_typed::<f64, _>(device, cfg, on_render),
        other @ (SampleFormat::I8
        | SampleFormat::I64
        | SampleFormat::U8
        | SampleFormat::U24
        | SampleFormat::U32
        | SampleFormat::U64
        | SampleFormat::DsdU8
        | SampleFormat::DsdU16
        | SampleFormat::DsdU32
        | _) => bail!("Unsupported output sample format: {other:?}"),
    }
}

fn build_output_typed<T, F>(device: &Device, cfg: StreamConfig, mut on_render: F) -> Result<Stream>
where
    T: SizedSample + Sample + FromSample<f32>,
    F: FnMut(&mut [f32]) + Send + 'static,
{
    let mut scratch = vec![0.0_f32; MAX_CALLBACK_FRAMES * usize::from(cfg.channels).max(1)];
    let stream = device.build_output_stream(
        cfg,
        move |data: &mut [T], _| {
            if scratch.len() < data.len() {
                scratch.resize(data.len(), 0.0);
            }
            let buf = &mut scratch[..data.len()];
            on_render(buf);
            for (dst, &src) in data.iter_mut().zip(buf.iter()) {
                *dst = T::from_sample(src);
            }
        },
        |err| eprintln!("Output stream error: {err}"),
        None,
    )?;
    Ok(stream)
}

fn device_name(device: &Device) -> Option<String> {
    device.description().ok().map(|desc| desc.name().to_owned())
}

fn devices_match(a: &Device, b: &Device) -> bool {
    match (device_name(a), device_name(b)) {
        (Some(na), Some(nb)) => na == nb,
        _ => false,
    }
}

fn find_output_device(host: &Host, name: Option<&str>) -> Result<Device> {
    if let Some(wanted) = name
        && let Ok(mut devs) = host.output_devices()
        && let Some(found) = devs.find(|d| device_name(d).as_deref() == Some(wanted))
    {
        return Ok(found);
    }
    host.default_output_device().ok_or_else(|| anyhow!("No audio output device available"))
}

fn find_input_device(host: &Host, name: Option<&str>) -> Option<Device> {
    if let Some(wanted) = name
        && let Ok(mut devs) = host.input_devices()
        && let Some(found) = devs.find(|d| device_name(d).as_deref() == Some(wanted))
    {
        return Some(found);
    }
    host.default_input_device()
}
