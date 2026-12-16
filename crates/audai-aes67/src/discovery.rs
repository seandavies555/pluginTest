use crate::ptp::PtpClockRef;
use crate::sap::{
    Aes67StreamDescriptor, SAP_MULTICAST_ADDR, SAP_PORT, SapMessage, parse_sap_packet,
};
use crate::stream::bind_udp_receiver;
use parking_lot::Mutex;
use std::collections::HashMap;
use std::io::ErrorKind;
use std::net::Ipv4Addr;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

const STREAM_TIMEOUT: Duration = Duration::from_secs(90);

struct DiscoveredEntry {
    descriptor: Aes67StreamDescriptor,
    msg_hash: u16,
    last_seen: Instant,
}

pub struct SapDiscovery {
    running: Arc<AtomicBool>,
    entries: Arc<Mutex<HashMap<String, DiscoveredEntry>>>,
    last_error: Arc<Mutex<Option<String>>>,
    thread: Option<JoinHandle<()>>,
}

impl SapDiscovery {
    pub fn start(interface_ip: Ipv4Addr) -> Self {
        Self::start_on(SAP_MULTICAST_ADDR, SAP_PORT, interface_ip)
    }

    pub fn start_on(addr: Ipv4Addr, port: u16, interface_ip: Ipv4Addr) -> Self {
        let running = Arc::new(AtomicBool::new(true));
        let entries: Arc<Mutex<HashMap<String, DiscoveredEntry>>> =
            Arc::new(Mutex::new(HashMap::new()));
        let last_error: Arc<Mutex<Option<String>>> = Arc::new(Mutex::new(None));

        let r_flag = running.clone();
        let r_entries = entries.clone();
        let r_err = last_error.clone();

        let thread = thread::spawn(move || {
            let socket = match bind_udp_receiver(addr, port, interface_ip) {
                Ok(s) => s,
                Err(err) => {
                    *r_err.lock() = Some(format!("SAP listener bind failed: {err}"));
                    return;
                }
            };
            let _ = socket.set_read_timeout(Some(Duration::from_millis(250)));

            let mut buf = [0_u8; 4096];
            while r_flag.load(Ordering::Acquire) {
                match socket.recv(&mut buf) {
                    Ok(n) => {
                        if let Some(msg) = parse_sap_packet(&buf[..n]) {
                            apply_sap_message(&r_entries, msg);
                        }
                    }
                    Err(e) if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) => {}
                    Err(_) => {}
                }
                prune_stale(&r_entries);
            }
        });

        Self { running, entries, last_error, thread: Some(thread) }
    }

    pub fn streams(&self) -> Vec<Aes67StreamDescriptor> {
        let guard = self.entries.lock();
        let mut list: Vec<Aes67StreamDescriptor> =
            guard.values().map(|e| e.descriptor.clone()).collect();
        drop(guard);
        list.sort_by(|a, b| a.name.cmp(&b.name));
        list
    }

    pub fn observed_ptp_clock(&self) -> Option<PtpClockRef> {
        let guard = self.entries.lock();
        guard.values().find_map(|e| e.descriptor.ptp_refclk)
    }

    pub fn last_error(&self) -> Option<String> {
        self.last_error.lock().clone()
    }
}

impl Drop for SapDiscovery {
    fn drop(&mut self) {
        self.running.store(false, Ordering::Release);
        if let Some(handle) = self.thread.take() {
            let _ = handle.join();
        }
    }
}

fn apply_sap_message(entries: &Mutex<HashMap<String, DiscoveredEntry>>, msg: SapMessage) {
    let mut map = entries.lock();
    match msg {
        SapMessage::Announce(desc) => {
            let msg_hash = desc.msg_hash();
            let key = desc.key();
            map.insert(
                key,
                DiscoveredEntry { descriptor: desc, msg_hash, last_seen: Instant::now() },
            );
        }
        SapMessage::Delete { origin_ip, msg_hash, key } => {
            if let Some(k) = key {
                map.remove(&k);
            } else {
                map.retain(|_, v| !(v.descriptor.origin_ip == origin_ip && v.msg_hash == msg_hash));
            }
        }
    }
}

fn prune_stale(entries: &Mutex<HashMap<String, DiscoveredEntry>>) {
    let now = Instant::now();
    entries.lock().retain(|_, v| now.duration_since(v.last_seen) < STREAM_TIMEOUT);
}
