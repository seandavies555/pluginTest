use anyhow::{Context, Result, anyhow, bail};
use audai_aes67::ptp::PtpClockRef;
use audai_aes67::rtp::AudioEncoding;
use audai_aes67::sap::{
    Aes67StreamDescriptor, DEFAULT_PAYLOAD_TYPE, DEFAULT_RTP_PORT, DEFAULT_SAMPLE_RATE,
};
use audai_aes67::stream::{
    Aes67Receiver, Aes67Transmitter, RxStreamConfig, TxStreamConfig, detect_local_ipv4,
};
use audai_dsp::chain::StereoFilterChain;
use audai_dsp::noise::PinkNoiseGenerator;
use audai_engine::hardware::ProcessingTarget;
use audai_engine::rt::RtEngine;
use audai_engine::state::EngineShared;
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{
    Device, FromSample, Host, I24, Sample, SampleFormat, SizedSample, Stream, StreamConfig,
};
use serde::{Deserialize, Serialize};
use std::cell::UnsafeCell;
use std::net::Ipv4Addr;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

pub(crate) const AES67_HOST_NAME: &str = "AES67 (Network)";

const DRIFT_RING_SAMPLES: usize = 32768;
const MAX_CALLBACK_FRAMES: usize = 4096;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub(crate) enum StandaloneAudioMode {
    #[default]
    #[serde(alias = "LivePassthrough")]
    OnDeviceEq,
    PinkNoiseCalibration,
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
pub(crate) struct Aes67RoutingConfig {
    #[serde(default)]
    pub(crate) interface_ip: String,
    #[serde(default = "default_tx_name")]
    pub(crate) tx_name: String,
    #[serde(default = "default_tx_addr")]
    pub(crate) tx_addr: String,
    #[serde(default = "default_rtp_port")]
    pub(crate) tx_port: u16,
    #[serde(default = "default_mic_addr")]
    pub(crate) mic_addr: String,
    #[serde(default = "default_rtp_port")]
    pub(crate) mic_port: u16,
    #[serde(default = "default_two")]
    pub(crate) mic_total_channels: u16,
    #[serde(default)]
    pub(crate) mic_encoding: AudioEncoding,
    #[serde(default = "default_ref_addr")]
    pub(crate) ref_addr: String,
    #[serde(default = "default_rtp_port")]
    pub(crate) ref_port: u16,
    #[serde(default = "default_two")]
    pub(crate) ref_total_channels: u16,
    #[serde(default)]
    pub(crate) ref_encoding: AudioEncoding,
}

fn default_tx_name() -> String {
    "Audai Out".to_owned()
}

fn default_tx_addr() -> String {
    "239.69.42.1".to_owned()
}

fn default_mic_addr() -> String {
    "239.69.42.2".to_owned()
}

fn default_ref_addr() -> String {
    "239.69.42.3".to_owned()
}

const fn default_rtp_port() -> u16 {
    DEFAULT_RTP_PORT
}

const fn default_two() -> u16 {
    2
}

impl Default for Aes67RoutingConfig {
    fn default() -> Self {
        Self {
            interface_ip: String::new(),
            tx_name: default_tx_name(),
            tx_addr: default_tx_addr(),
            tx_port: DEFAULT_RTP_PORT,
            mic_addr: default_mic_addr(),
            mic_port: DEFAULT_RTP_PORT,
            mic_total_channels: 2,
            mic_encoding: AudioEncoding::L24,
            ref_addr: default_ref_addr(),
            ref_port: DEFAULT_RTP_PORT,
            ref_total_channels: 2,
            ref_encoding: AudioEncoding::L24,
        }
    }
}

impl Aes67RoutingConfig {
    pub(crate) fn parsed_interface_ip(&self) -> Ipv4Addr {
        let trimmed = self.interface_ip.trim();
        if trimmed.is_empty() {
            Ipv4Addr::UNSPECIFIED
        } else {
            trimmed.parse::<Ipv4Addr>().unwrap_or(Ipv4Addr::UNSPECIFIED)
        }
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
    pub(crate) aes67: Aes67RoutingConfig,
}

const fn default_mic_channels() -> ChannelPair {
    ChannelPair { left: 0, right: 0 }
}

impl Default for AudioRoutingConfig {
    fn default() -> Self {
        Self {
            host_name: None,
            mode: StandaloneAudioMode::OnDeviceEq,
            output_device: None,
            mic_device: None,
            ref_device: None,
            out_channels: ChannelPair::default(),
            mic_channels: default_mic_channels(),
            ref_channels: ChannelPair::default(),
            aes67: Aes67RoutingConfig::default(),
        }
    }
}

impl AudioRoutingConfig {
    pub(crate) fn is_aes67(&self) -> bool {
        self.host_name.as_deref() == Some(AES67_HOST_NAME)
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
        let mut hosts: Vec<String> = available.iter().map(|id| id.name().to_owned()).collect();
        hosts.push(AES67_HOST_NAME.to_owned());

        if host_name == Some(AES67_HOST_NAME) {
            return Self {
                hosts,
                active_host: AES67_HOST_NAME.to_owned(),
                inputs: Vec::new(),
                outputs: Vec::new(),
            };
        }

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

// SAFETY: Single producer writes `buf[head & mask]` and publishes via Release;
// single consumer reads `buf[tail & mask]` after Acquire.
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

enum SessionBackend {
    Cpal { _streams: Vec<Stream> },
    Aes67 { tx: Aes67Transmitter, rx: Vec<Aes67Receiver> },
}

pub(crate) struct ActiveAudioSession {
    backend: SessionBackend,
    pub(crate) sample_rate: f32,
    pub(crate) host_label: String,
}

impl ActiveAudioSession {
    pub(crate) fn start(
        routing: &AudioRoutingConfig,
        shared: Arc<EngineShared>,
        initial_chain: Option<StereoFilterChain>,
        ptp_refclk: Option<PtpClockRef>,
    ) -> Result<Self> {
        shared.update_config(|cfg| {
            cfg.processing_target = ProcessingTarget::LocalInline;
        });

        if routing.is_aes67() {
            return start_aes67(routing, shared, initial_chain, ptp_refclk);
        }

        let (host_label, host) = resolve_host(routing.host_name.as_deref());
        start_output_driven(&host, host_label, routing, shared, initial_chain)
    }

    pub(crate) fn set_ptp_refclk(&self, clock: Option<PtpClockRef>) {
        if let SessionBackend::Aes67 { tx, .. } = &self.backend {
            tx.set_ptp_refclk(clock);
        }
    }

    pub(crate) fn telemetry_label(&self) -> Option<String> {
        match &self.backend {
            SessionBackend::Cpal { .. } => None,
            SessionBackend::Aes67 { tx, rx } => {
                let tx_s = tx.stats();
                let rx_pkts: u64 = rx.iter().map(|r| r.stats().packets_rx).sum();
                let rx_lost: u64 = rx.iter().map(|r| r.stats().packets_lost).sum();
                Some(format!("AES67 TX {} · RX {} ({} lost)", tx_s.packets_tx, rx_pkts, rx_lost))
            }
        }
    }
}

fn start_aes67(
    routing: &AudioRoutingConfig,
    shared: Arc<EngineShared>,
    initial_chain: Option<StereoFilterChain>,
    ptp_refclk: Option<PtpClockRef>,
) -> Result<ActiveAudioSession> {
    let a = &routing.aes67;
    let iface = a.parsed_interface_ip();
    let origin_ip = if iface.is_unspecified() { detect_local_ipv4() } else { iface };

    let tx_addr: Ipv4Addr =
        a.tx_addr.trim().parse().with_context(|| format!("Invalid AES67 TX IP '{}'", a.tx_addr))?;

    let mic_ring_l = SampleSpsc::new(DRIFT_RING_SAMPLES);
    let mic_ring_r = SampleSpsc::new(DRIFT_RING_SAMPLES);
    let ref_ring_l = SampleSpsc::new(DRIFT_RING_SAMPLES);
    let ref_ring_r = SampleSpsc::new(DRIFT_RING_SAMPLES);

    let rx_streams = open_aes67_receivers(
        routing,
        iface,
        mic_ring_l.clone(),
        mic_ring_r.clone(),
        ref_ring_l.clone(),
        ref_ring_r.clone(),
    )?;

    let sample_rate = DEFAULT_SAMPLE_RATE as f32;
    let mut rt = RtEngine::spawn(sample_rate, 2, 2, MAX_CALLBACK_FRAMES, shared, initial_chain);
    let mut pink = PinkNoiseGenerator::default();
    let mut aux_l = vec![0.0_f32; 512];
    let mut aux_r = vec![0.0_f32; 512];
    let mode = routing.mode;

    let session_id = SystemTime::now().duration_since(UNIX_EPOCH).map_or(1, |d| d.as_secs()).max(1);
    let tx_desc = Aes67StreamDescriptor {
        name: if a.tx_name.trim().is_empty() {
            default_tx_name()
        } else {
            a.tx_name.trim().to_owned()
        },
        multicast_addr: tx_addr,
        port: a.tx_port,
        sample_rate: DEFAULT_SAMPLE_RATE,
        channels: 2,
        encoding: AudioEncoding::L24,
        payload_type: DEFAULT_PAYLOAD_TYPE,
        ptime_ms: 1.0,
        origin_ip,
        session_id,
        ptp_refclk,
    };

    let tx =
        Aes67Transmitter::start(TxStreamConfig::new(tx_desc, iface), move |main_l, main_r| {
            let frames = main_l.len().min(main_r.len());
            if aux_l.len() < frames {
                aux_l.resize(frames, 0.0);
                aux_r.resize(frames, 0.0);
            }

            match mode {
                StandaloneAudioMode::PinkNoiseCalibration => pink.fill_stereo(main_l, main_r),
                StandaloneAudioMode::OnDeviceEq => {
                    drain_stereo(&ref_ring_l, &ref_ring_r, main_l, main_r);
                }
            }
            drain_stereo(&mic_ring_l, &mic_ring_r, &mut aux_l[..frames], &mut aux_r[..frames]);

            let mut main_slices: [&mut [f32]; 2] = [main_l, main_r];
            let aux_slices: [&[f32]; 2] = [&aux_l[..frames], &aux_r[..frames]];
            rt.process(&mut main_slices, &aux_slices);
        })?;

    Ok(ActiveAudioSession {
        backend: SessionBackend::Aes67 { tx, rx: rx_streams },
        sample_rate,
        host_label: AES67_HOST_NAME.to_owned(),
    })
}

fn open_aes67_receivers(
    routing: &AudioRoutingConfig,
    iface: Ipv4Addr,
    mic_ring_l: Arc<SampleSpsc>,
    mic_ring_r: Arc<SampleSpsc>,
    ref_ring_l: Arc<SampleSpsc>,
    ref_ring_r: Arc<SampleSpsc>,
) -> Result<Vec<Aes67Receiver>> {
    let a = &routing.aes67;
    let mic_addr: Ipv4Addr = a
        .mic_addr
        .trim()
        .parse()
        .with_context(|| format!("Invalid AES67 Mic IP '{}'", a.mic_addr))?;

    let mut rx_streams = vec![Aes67Receiver::start(
        RxStreamConfig {
            addr: mic_addr,
            port: a.mic_port,
            interface_ip: iface,
            encoding: a.mic_encoding,
            channels: a.mic_total_channels.max(1),
            left_ch: routing.mic_channels.left,
            right_ch: routing.mic_channels.right,
            payload_type: None,
        },
        move |l, r| {
            for (&sl, &sr) in l.iter().zip(r.iter()) {
                mic_ring_l.push(sl);
                mic_ring_r.push(sr);
            }
        },
    )?];

    if matches!(routing.mode, StandaloneAudioMode::OnDeviceEq) {
        let ref_addr: Ipv4Addr = a
            .ref_addr
            .trim()
            .parse()
            .with_context(|| format!("Invalid AES67 Ref IP '{}'", a.ref_addr))?;
        rx_streams.push(Aes67Receiver::start(
            RxStreamConfig {
                addr: ref_addr,
                port: a.ref_port,
                interface_ip: iface,
                encoding: a.ref_encoding,
                channels: a.ref_total_channels.max(1),
                left_ch: routing.ref_channels.left,
                right_ch: routing.ref_channels.right,
                payload_type: None,
            },
            move |l, r| {
                for (&sl, &sr) in l.iter().zip(r.iter()) {
                    ref_ring_l.push(sl);
                    ref_ring_r.push(sr);
                }
            },
        )?);
    }

    Ok(rx_streams)
}

fn start_output_driven(
    host: &Host,
    host_label: String,
    routing: &AudioRoutingConfig,
    shared: Arc<EngineShared>,
    initial_chain: Option<StereoFilterChain>,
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

    let mut rt = RtEngine::spawn(sample_rate, 2, 2, MAX_CALLBACK_FRAMES, shared, initial_chain);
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
                StandaloneAudioMode::PinkNoiseCalibration => {
                    pink.fill_stereo(main_l, main_r);
                }
                StandaloneAudioMode::OnDeviceEq => {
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
    Ok(ActiveAudioSession {
        backend: SessionBackend::Cpal { _streams: input_streams },
        sample_rate,
        host_label,
    })
}

fn open_paired_input_streams(
    host: &Host,
    routing: &AudioRoutingConfig,
    mic_ring_l: Arc<SampleSpsc>,
    mic_ring_r: Arc<SampleSpsc>,
    ref_ring_l: Arc<SampleSpsc>,
    ref_ring_r: Arc<SampleSpsc>,
) -> Result<Vec<Stream>> {
    let needs_ref_input = matches!(routing.mode, StandaloneAudioMode::OnDeviceEq);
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
