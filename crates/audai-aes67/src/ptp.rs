use crate::stream::bind_udp_receiver;
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use std::fmt::Write as _;
use std::io::ErrorKind;
use std::net::Ipv4Addr;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

pub const PTP_MULTICAST_ADDR: Ipv4Addr = Ipv4Addr::new(224, 0, 1, 129);
pub const PTP_GENERAL_PORT: u16 = 320;

const PTP_MSG_ANNOUNCE: u8 = 0x0B;
const PTP_ANNOUNCE_MIN_LEN: usize = 64;
const PTP_TIMEOUT: Duration = Duration::from_secs(30);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct PtpClockRef {
    pub grandmaster_id: [u8; 8],
    pub domain: u8,
}

impl PtpClockRef {
    pub fn format_eui64(self) -> String {
        let mut out = String::with_capacity(23);
        for (i, b) in self.grandmaster_id.iter().enumerate() {
            if i > 0 {
                out.push('-');
            }
            let _ = write!(out, "{b:02X}");
        }
        out
    }

    pub fn format_sdp_value(self) -> String {
        format!("ptp=IEEE1588-2008:{}:{}", self.format_eui64(), self.domain)
    }

    pub fn parse_sdp_value(val: &str) -> Option<Self> {
        let rest = val.trim().strip_prefix("ptp=IEEE1588-2008:")?;
        let (gm_str, domain_str) = match rest.rsplit_once(':') {
            Some((gm, dom)) => (gm, Some(dom)),
            None => (rest, None),
        };
        let parts: Vec<&str> = gm_str.split('-').collect();
        if parts.len() != 8 {
            return None;
        }
        let mut id = [0_u8; 8];
        for (dst, hex) in id.iter_mut().zip(parts.iter()) {
            *dst = u8::from_str_radix(hex, 16).ok()?;
        }
        let domain = domain_str.and_then(|d| d.parse::<u8>().ok()).unwrap_or(0);
        Some(Self { grandmaster_id: id, domain })
    }
}

pub fn parse_ptp_announce(packet: &[u8]) -> Option<PtpClockRef> {
    if packet.len() < PTP_ANNOUNCE_MIN_LEN {
        return None;
    }
    let msg_type = packet[0] & 0x0F;
    let version = packet[1] & 0x0F;
    if msg_type != PTP_MSG_ANNOUNCE || version != 2 {
        return None;
    }
    let domain = packet[4];
    let mut grandmaster_id = [0_u8; 8];
    grandmaster_id.copy_from_slice(&packet[53..61]);
    Some(PtpClockRef { grandmaster_id, domain })
}

pub struct PtpMonitor {
    running: Arc<AtomicBool>,
    observed: Arc<Mutex<Option<(PtpClockRef, Instant)>>>,
    last_error: Arc<Mutex<Option<String>>>,
    thread: Option<JoinHandle<()>>,
}

impl PtpMonitor {
    pub fn start(interface_ip: Ipv4Addr) -> Self {
        Self::start_on(PTP_MULTICAST_ADDR, PTP_GENERAL_PORT, interface_ip)
    }

    pub fn start_on(addr: Ipv4Addr, port: u16, interface_ip: Ipv4Addr) -> Self {
        let running = Arc::new(AtomicBool::new(true));
        let observed: Arc<Mutex<Option<(PtpClockRef, Instant)>>> = Arc::new(Mutex::new(None));
        let last_error: Arc<Mutex<Option<String>>> = Arc::new(Mutex::new(None));

        let r_flag = running.clone();
        let r_obs = observed.clone();
        let r_err = last_error.clone();

        let thread = thread::spawn(move || {
            let socket = match bind_udp_receiver(addr, port, interface_ip) {
                Ok(s) => s,
                Err(err) => {
                    *r_err.lock() = Some(format!("PTP port {port} unavailable: {err}"));
                    return;
                }
            };
            let _ = socket.set_read_timeout(Some(Duration::from_millis(250)));

            let mut buf = [0_u8; 512];
            while r_flag.load(Ordering::Acquire) {
                match socket.recv(&mut buf) {
                    Ok(n) => {
                        if let Some(clock) = parse_ptp_announce(&buf[..n]) {
                            *r_obs.lock() = Some((clock, Instant::now()));
                        }
                    }
                    Err(e) if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) => {}
                    Err(_) => {}
                }
            }
        });

        Self { running, observed, last_error, thread: Some(thread) }
    }

    pub fn grandmaster(&self) -> Option<PtpClockRef> {
        let guard = self.observed.lock();
        guard.and_then(|(clock, seen)| (seen.elapsed() < PTP_TIMEOUT).then_some(clock))
    }

    pub fn last_error(&self) -> Option<String> {
        self.last_error.lock().clone()
    }
}

impl Drop for PtpMonitor {
    fn drop(&mut self) {
        self.running.store(false, Ordering::Release);
        if let Some(handle) = self.thread.take() {
            let _ = handle.join();
        }
    }
}
