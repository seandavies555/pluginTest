use anyhow::{Context, Result, anyhow};
use audai_dsp::chain::StereoFilterChain;
use audai_dsp::noise::PinkNoiseGenerator;
use audai_engine::rt::RtEngine;
use audai_engine::state::EngineShared;
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{Device, Stream, StreamConfig};
use serde::{Deserialize, Serialize};
use std::cell::UnsafeCell;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

const DRIFT_RING_SAMPLES: usize = 32768;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub(crate) enum StandaloneAudioMode {
    #[default]
    PinkNoiseCalibration,
    LivePassthrough,
}

#[derive(Debug, Clone, Default)]
pub(crate) struct AudioDeviceInventory {
    pub(crate) inputs: Vec<String>,
    pub(crate) outputs: Vec<String>,
}

impl AudioDeviceInventory {
    pub(crate) fn scan() -> Self {
        let host = cpal::default_host();
        let inputs = host
            .input_devices()
            .map_or_default(|iter| iter.filter_map(|d| device_name(&d)).collect());
        let outputs = host
            .output_devices()
            .map_or_default(|iter| iter.filter_map(|d| device_name(&d)).collect());
        Self { inputs, outputs }
    }
}

struct SampleSpsc {
    buf: Box<[UnsafeCell<f32>]>,
    mask: usize,
    head: AtomicUsize,
    tail: AtomicUsize,
}

// SAFETY: Single producer (cpal input callback) writes `buf[head & mask]` and publishes via
// Release; single consumer (cpal output callback) reads `buf[tail & mask]` after Acquire.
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
            // Drop oldest sample on clock-drift overrun so latency stays bounded.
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
    _out_stream: Stream,
    _mic_stream: Option<Stream>,
    _ref_stream: Option<Stream>,
    pub(crate) sample_rate: f32,
}

impl ActiveAudioSession {
    pub(crate) fn start(
        mode: StandaloneAudioMode,
        output_name: Option<&str>,
        mic_name: Option<&str>,
        ref_name: Option<&str>,
        shared: Arc<EngineShared>,
        initial_chain: Option<StereoFilterChain>,
    ) -> Result<Self> {
        let host = cpal::default_host();

        let out_device = find_output_device(&host, output_name)?;
        let out_cfg: StreamConfig =
            out_device.default_output_config().context("No default output config")?.into();
        let sample_rate = out_cfg.sample_rate as f32;
        let out_channels = usize::from(out_cfg.channels).max(1);

        let mic_ring_l = SampleSpsc::new(DRIFT_RING_SAMPLES);
        let mic_ring_r = SampleSpsc::new(DRIFT_RING_SAMPLES);
        let mic_stream = if let Some(mic_dev) = find_input_device(&host, mic_name) {
            Some(build_input_stream(&mic_dev, mic_ring_l.clone(), mic_ring_r.clone())?)
        } else {
            None
        };

        let ref_ring_l = SampleSpsc::new(DRIFT_RING_SAMPLES);
        let ref_ring_r = SampleSpsc::new(DRIFT_RING_SAMPLES);
        let ref_stream = if matches!(mode, StandaloneAudioMode::LivePassthrough)
            && let Some(ref_dev) = find_input_device(&host, ref_name)
        {
            Some(build_input_stream(&ref_dev, ref_ring_l.clone(), ref_ring_r.clone())?)
        } else {
            None
        };

        let mut rt = RtEngine::spawn(sample_rate, 2, 2, 4096, shared, initial_chain);
        let mut pink = PinkNoiseGenerator::default();
        let mut buf_l = vec![0.0_f32; 4096];
        let mut buf_r = vec![0.0_f32; 4096];
        let mut aux_l = vec![0.0_f32; 4096];
        let mut aux_r = vec![0.0_f32; 4096];

        let out_stream = out_device.build_output_stream(
            out_cfg,
            move |data: &mut [f32], _| {
                let frames = (data.len() / out_channels).min(buf_l.len());
                let main_l = &mut buf_l[..frames];
                let main_r = &mut buf_r[..frames];
                let mic_l = &mut aux_l[..frames];
                let mic_r = &mut aux_r[..frames];

                match mode {
                    StandaloneAudioMode::PinkNoiseCalibration => {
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

                for i in 0..frames {
                    let base = i * out_channels;
                    data[base] = main_slices[0][i];
                    if out_channels > 1 {
                        data[base + 1] = main_slices[1][i];
                    }
                    for extra in 2..out_channels {
                        data[base + extra] = 0.0;
                    }
                }
            },
            |err| eprintln!("Output stream error: {err}"),
            None,
        )?;

        if let Some(s) = &mic_stream {
            s.play().context("Failed to start mic input stream")?;
        }
        if let Some(s) = &ref_stream {
            s.play().context("Failed to start reference input stream")?;
        }
        out_stream.play().context("Failed to start output stream")?;

        Ok(Self {
            _out_stream: out_stream,
            _mic_stream: mic_stream,
            _ref_stream: ref_stream,
            sample_rate,
        })
    }
}

fn drain_stereo(ring_l: &SampleSpsc, ring_r: &SampleSpsc, dst_l: &mut [f32], dst_r: &mut [f32]) {
    // Keep ring latency bounded under asynchronous USB mic / DAC clock drift.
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

fn build_input_stream(
    device: &Device,
    ring_l: Arc<SampleSpsc>,
    ring_r: Arc<SampleSpsc>,
) -> Result<Stream> {
    let cfg: StreamConfig =
        device.default_input_config().context("No default input config")?.into();
    let channels = usize::from(cfg.channels).max(1);

    let stream = device.build_input_stream(
        cfg,
        move |data: &[f32], _| {
            for frame in data.chunks(channels) {
                let l = frame[0];
                let r = if channels > 1 { frame[1] } else { l };
                ring_l.push(l);
                ring_r.push(r);
            }
        },
        |err| eprintln!("Input stream error: {err}"),
        None,
    )?;

    Ok(stream)
}

fn device_name(device: &Device) -> Option<String> {
    device.description().ok().map(|desc| desc.name().to_owned())
}

fn find_output_device(host: &cpal::Host, name: Option<&str>) -> Result<Device> {
    if let Some(wanted) = name
        && let Ok(mut devs) = host.output_devices()
        && let Some(found) = devs.find(|d| device_name(d).as_deref() == Some(wanted))
    {
        return Ok(found);
    }
    host.default_output_device().ok_or_else(|| anyhow!("No audio output device available"))
}

fn find_input_device(host: &cpal::Host, name: Option<&str>) -> Option<Device> {
    if let Some(wanted) = name
        && let Ok(mut devs) = host.input_devices()
        && let Some(found) = devs.find(|d| device_name(d).as_deref() == Some(wanted))
    {
        return Some(found);
    }
    host.default_input_device()
}
