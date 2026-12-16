use crate::ptp::PtpClockRef;
use crate::rtp::{
    AudioEncoding, RtpHeader, decode_interleaved_pair, encode_rtp_stereo, parse_rtp_packet,
};
use crate::sap::{Aes67StreamDescriptor, SAP_MULTICAST_ADDR, SAP_PORT, build_sap_packet};
use anyhow::{Context, Result};
use parking_lot::Mutex;
use socket2::{Domain, Protocol, Socket, Type};
use std::io::ErrorKind;
use std::net::{Ipv4Addr, SocketAddr, SocketAddrV4, UdpSocket};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

const SAP_ANNOUNCE_INTERVAL: Duration = Duration::from_secs(10);

#[derive(Debug, Clone, Copy, Default)]
pub struct Aes67Stats {
    pub packets_rx: u64,
    pub packets_tx: u64,
    pub packets_lost: u64,
    pub frames_processed: u64,
}

#[derive(Default)]
pub struct AtomicAes67Stats {
    packets_rx: AtomicU64,
    packets_tx: AtomicU64,
    packets_lost: AtomicU64,
    frames_processed: AtomicU64,
}

impl AtomicAes67Stats {
    pub fn snapshot(&self) -> Aes67Stats {
        Aes67Stats {
            packets_rx: self.packets_rx.load(Ordering::Relaxed),
            packets_tx: self.packets_tx.load(Ordering::Relaxed),
            packets_lost: self.packets_lost.load(Ordering::Relaxed),
            frames_processed: self.frames_processed.load(Ordering::Relaxed),
        }
    }
}

pub fn detect_local_ipv4() -> Ipv4Addr {
    let Ok(sock) = UdpSocket::bind(SocketAddrV4::new(Ipv4Addr::UNSPECIFIED, 0)) else {
        return Ipv4Addr::LOCALHOST;
    };
    if sock.connect(SocketAddrV4::new(Ipv4Addr::new(192, 0, 2, 1), 80)).is_ok()
        && let Ok(SocketAddr::V4(v4)) = sock.local_addr()
        && !v4.ip().is_unspecified()
    {
        return *v4.ip();
    }
    Ipv4Addr::LOCALHOST
}

pub(crate) fn bind_udp_receiver(
    addr: Ipv4Addr,
    port: u16,
    interface_ip: Ipv4Addr,
) -> Result<UdpSocket> {
    let socket = Socket::new(Domain::IPV4, Type::DGRAM, Some(Protocol::UDP))
        .context("Failed to create UDP socket")?;
    socket.set_reuse_address(true).context("Failed to set SO_REUSEADDR")?;
    #[cfg(unix)]
    let _ = socket.set_reuse_port(true);

    let bind_ip = if addr.is_multicast() { Ipv4Addr::UNSPECIFIED } else { addr };
    let bind_addr = SocketAddrV4::new(bind_ip, port);
    socket
        .bind(&bind_addr.into())
        .with_context(|| format!("Failed to bind UDP receiver on {bind_addr}"))?;

    if addr.is_multicast() {
        socket
            .join_multicast_v4(&addr, &interface_ip)
            .with_context(|| format!("Failed to join multicast group {addr} on {interface_ip}"))?;
    }

    Ok(socket.into())
}

fn create_udp_sender(dest_addr: Ipv4Addr, interface_ip: Ipv4Addr) -> Result<UdpSocket> {
    let socket = Socket::new(Domain::IPV4, Type::DGRAM, Some(Protocol::UDP))
        .context("Failed to create UDP sender socket")?;
    let bind_addr = SocketAddrV4::new(interface_ip, 0);
    socket
        .bind(&bind_addr.into())
        .with_context(|| format!("Failed to bind UDP sender on {bind_addr}"))?;

    if dest_addr.is_multicast() {
        let _ = socket.set_multicast_if_v4(&interface_ip);
        let _ = socket.set_multicast_ttl_v4(32);
        let _ = socket.set_multicast_loop_v4(true);
    }

    Ok(socket.into())
}

#[derive(Debug, Clone, Copy)]
pub struct RxStreamConfig {
    pub addr: Ipv4Addr,
    pub port: u16,
    pub interface_ip: Ipv4Addr,
    pub encoding: AudioEncoding,
    pub channels: u16,
    pub left_ch: u16,
    pub right_ch: u16,
    pub payload_type: Option<u8>,
}

pub struct Aes67Receiver {
    running: Arc<AtomicBool>,
    stats: Arc<AtomicAes67Stats>,
    thread: Option<JoinHandle<()>>,
}

impl Aes67Receiver {
    pub fn start<F>(cfg: RxStreamConfig, mut on_frames: F) -> Result<Self>
    where
        F: FnMut(&[f32], &[f32]) + Send + 'static,
    {
        let socket = bind_udp_receiver(cfg.addr, cfg.port, cfg.interface_ip)?;
        socket.set_read_timeout(Some(Duration::from_millis(100)))?;

        let running = Arc::new(AtomicBool::new(true));
        let stats = Arc::new(AtomicAes67Stats::default());
        let r_flag = running.clone();
        let r_stats = stats.clone();

        let thread = thread::spawn(move || {
            let mut pkt_buf = [0_u8; 4096];
            let mut out_l = Vec::with_capacity(512);
            let mut out_r = Vec::with_capacity(512);
            let mut expected_seq: Option<u16> = None;

            while r_flag.load(Ordering::Acquire) {
                match socket.recv(&mut pkt_buf) {
                    Ok(n) => {
                        let Some((hdr, payload)) = parse_rtp_packet(&pkt_buf[..n]) else {
                            continue;
                        };
                        if let Some(pt) = cfg.payload_type
                            && hdr.payload_type != pt
                        {
                            continue;
                        }
                        if let Some(exp) = expected_seq {
                            let gap = hdr.sequence.wrapping_sub(exp);
                            if gap > 0 && gap < 1000 {
                                r_stats.packets_lost.fetch_add(u64::from(gap), Ordering::Relaxed);
                            }
                        }
                        expected_seq = Some(hdr.sequence.wrapping_add(1));

                        let frames = decode_interleaved_pair(
                            payload,
                            cfg.encoding,
                            cfg.channels,
                            cfg.left_ch,
                            cfg.right_ch,
                            &mut out_l,
                            &mut out_r,
                        );
                        if frames > 0 {
                            r_stats.packets_rx.fetch_add(1, Ordering::Relaxed);
                            r_stats.frames_processed.fetch_add(frames as u64, Ordering::Relaxed);
                            on_frames(&out_l, &out_r);
                        }
                    }
                    Err(e) if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) => {}
                    Err(_) => {}
                }
            }
        });

        Ok(Self { running, stats, thread: Some(thread) })
    }

    pub fn stats(&self) -> Aes67Stats {
        self.stats.snapshot()
    }
}

impl Drop for Aes67Receiver {
    fn drop(&mut self) {
        self.running.store(false, Ordering::Release);
        if let Some(handle) = self.thread.take() {
            let _ = handle.join();
        }
    }
}

#[derive(Debug, Clone)]
pub struct TxStreamConfig {
    pub descriptor: Aes67StreamDescriptor,
    pub interface_ip: Ipv4Addr,
    pub announce_sap: bool,
    pub sap_addr: Ipv4Addr,
    pub sap_port: u16,
}

impl TxStreamConfig {
    pub const fn new(descriptor: Aes67StreamDescriptor, interface_ip: Ipv4Addr) -> Self {
        Self {
            descriptor,
            interface_ip,
            announce_sap: true,
            sap_addr: SAP_MULTICAST_ADDR,
            sap_port: SAP_PORT,
        }
    }
}

pub struct Aes67Transmitter {
    running: Arc<AtomicBool>,
    stats: Arc<AtomicAes67Stats>,
    ptp_clock: Arc<Mutex<Option<PtpClockRef>>>,
    thread: Option<JoinHandle<()>>,
}

impl Aes67Transmitter {
    pub fn start<F>(cfg: TxStreamConfig, mut on_render: F) -> Result<Self>
    where
        F: FnMut(&mut [f32], &mut [f32]) + Send + 'static,
    {
        let rtp_socket = create_udp_sender(cfg.descriptor.multicast_addr, cfg.interface_ip)?;
        let sap_socket = if cfg.announce_sap {
            Some(create_udp_sender(cfg.sap_addr, cfg.interface_ip)?)
        } else {
            None
        };

        let running = Arc::new(AtomicBool::new(true));
        let stats = Arc::new(AtomicAes67Stats::default());
        let ptp_clock = Arc::new(Mutex::new(cfg.descriptor.ptp_refclk));
        let r_flag = running.clone();
        let r_stats = stats.clone();
        let r_ptp = ptp_clock.clone();

        let thread = thread::spawn(move || {
            let mut desc = cfg.descriptor;
            let frames = desc.frames_per_packet();
            let sample_rate = desc.sample_rate.max(8_000);
            let packet_dur =
                Duration::from_nanos((frames as u64 * 1_000_000_000) / u64::from(sample_rate));
            let rtp_target = SocketAddrV4::new(desc.multicast_addr, desc.port);
            let sap_dest = SocketAddrV4::new(cfg.sap_addr, cfg.sap_port);
            let mut sap_announce = build_sap_packet(&desc, false);

            let mut left = vec![0.0_f32; frames];
            let mut right = vec![0.0_f32; frames];
            let mut pkt_buf = Vec::with_capacity(512);
            let ssrc = ((desc.session_id as u32) ^ 0xA0DA_1E67).max(1);
            let mut seq: u16 = 0;
            let mut ts: u32 = 0;

            let mut next_tick = Instant::now();
            let mut last_sap: Option<Instant> = None;

            while r_flag.load(Ordering::Acquire) {
                if let Some(sap_sock) = &sap_socket {
                    let latest_ptp = *r_ptp.lock();
                    let ptp_changed = latest_ptp != desc.ptp_refclk;
                    if ptp_changed {
                        desc.ptp_refclk = latest_ptp;
                        sap_announce = build_sap_packet(&desc, false);
                    }
                    if ptp_changed
                        || last_sap.is_none_or(|prev| prev.elapsed() >= SAP_ANNOUNCE_INTERVAL)
                    {
                        let _ = sap_sock.send_to(&sap_announce, sap_dest);
                        last_sap = Some(Instant::now());
                    }
                }

                left.fill(0.0);
                right.fill(0.0);
                on_render(&mut left, &mut right);

                let hdr = RtpHeader {
                    payload_type: desc.payload_type,
                    sequence: seq,
                    timestamp: ts,
                    ssrc,
                    marker: false,
                };
                encode_rtp_stereo(hdr, desc.encoding, &left, &right, &mut pkt_buf);

                if rtp_socket.send_to(&pkt_buf, rtp_target).is_ok() {
                    r_stats.packets_tx.fetch_add(1, Ordering::Relaxed);
                    r_stats.frames_processed.fetch_add(frames as u64, Ordering::Relaxed);
                }

                seq = seq.wrapping_add(1);
                ts = ts.wrapping_add(frames as u32);
                next_tick += packet_dur;

                let now = Instant::now();
                if next_tick + Duration::from_millis(20) < now {
                    next_tick = now;
                } else if let Some(wait) = next_tick.checked_duration_since(now) {
                    if let Some(sleep_dur) = wait.checked_sub(Duration::from_millis(1))
                        && !sleep_dur.is_zero()
                    {
                        thread::sleep(sleep_dur);
                    }
                    while Instant::now() < next_tick && r_flag.load(Ordering::Acquire) {
                        thread::yield_now();
                    }
                }
            }

            if let Some(sap_sock) = &sap_socket {
                let sap_del = build_sap_packet(&desc, true);
                let _ = sap_sock.send_to(&sap_del, sap_dest);
            }
        });

        Ok(Self { running, stats, ptp_clock, thread: Some(thread) })
    }

    pub fn set_ptp_refclk(&self, clock: Option<PtpClockRef>) {
        *self.ptp_clock.lock() = clock;
    }

    pub fn stats(&self) -> Aes67Stats {
        self.stats.snapshot()
    }
}

impl Drop for Aes67Transmitter {
    fn drop(&mut self) {
        self.running.store(false, Ordering::Release);
        if let Some(handle) = self.thread.take() {
            let _ = handle.join();
        }
    }
}
