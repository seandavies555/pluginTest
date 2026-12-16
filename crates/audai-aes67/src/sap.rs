use crate::ptp::PtpClockRef;
use crate::rtp::AudioEncoding;
use serde::{Deserialize, Serialize};
use std::fmt::Write as _;
use std::net::Ipv4Addr;
use std::str;

pub const SAP_MULTICAST_ADDR: Ipv4Addr = Ipv4Addr::new(239, 255, 255, 255);
pub const SAP_PORT: u16 = 9875;
pub const DEFAULT_RTP_PORT: u16 = 5004;
pub const DEFAULT_PAYLOAD_TYPE: u8 = 97;
pub const DEFAULT_SAMPLE_RATE: u32 = 48_000;

const SAP_MIME_SDP: &[u8] = b"application/sdp\0";

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Aes67StreamDescriptor {
    pub name: String,
    pub multicast_addr: Ipv4Addr,
    pub port: u16,
    pub sample_rate: u32,
    pub channels: u16,
    pub encoding: AudioEncoding,
    pub payload_type: u8,
    pub ptime_ms: f32,
    pub origin_ip: Ipv4Addr,
    pub session_id: u64,
    #[serde(default)]
    pub ptp_refclk: Option<PtpClockRef>,
}

impl Aes67StreamDescriptor {
    pub fn frames_per_packet(&self) -> usize {
        let frames = (self.sample_rate as f32 * self.ptime_ms / 1000.0).round() as usize;
        frames.clamp(1, 1024)
    }

    pub fn msg_hash(&self) -> u16 {
        let mut h: u32 = 0x811C_9DC5;
        for b in self.name.as_bytes() {
            h ^= u32::from(*b);
            h = h.wrapping_mul(0x0100_0193);
        }
        for b in self.multicast_addr.octets() {
            h ^= u32::from(b);
            h = h.wrapping_mul(0x0100_0193);
        }
        h ^= u32::from(self.port);
        (h ^ (h >> 16)) as u16
    }

    pub fn key(&self) -> String {
        format!("{}:{}:{}", self.origin_ip, self.multicast_addr, self.port)
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum SapMessage {
    Announce(Aes67StreamDescriptor),
    Delete { origin_ip: Ipv4Addr, msg_hash: u16, key: Option<String> },
}

pub fn build_sdp(desc: &Aes67StreamDescriptor) -> String {
    let mut sdp = String::with_capacity(320);
    let _ = write!(sdp, "v=0\r\n");
    let _ = write!(sdp, "o=- {} 1 IN IP4 {}\r\n", desc.session_id, desc.origin_ip);
    let _ = write!(sdp, "s={}\r\n", desc.name);
    let _ = write!(sdp, "i=Audai AES67 Audio Stream\r\n");
    let _ = write!(sdp, "c=IN IP4 {}/32\r\n", desc.multicast_addr);
    let _ = write!(sdp, "t=0 0\r\n");
    let _ = write!(sdp, "a=recvonly\r\n");
    let _ = write!(sdp, "m=audio {} RTP/AVP {}\r\n", desc.port, desc.payload_type);
    let _ = write!(
        sdp,
        "a=rtpmap:{} {}/{}/{}\r\n",
        desc.payload_type,
        desc.encoding.sdp_name(),
        desc.sample_rate,
        desc.channels
    );
    let _ = write!(sdp, "a=ptime:{}\r\n", desc.ptime_ms);
    if let Some(ptp) = desc.ptp_refclk {
        let _ = write!(sdp, "a=ts-refclk:{}\r\n", ptp.format_sdp_value());
    } else {
        let _ = write!(sdp, "a=ts-refclk:localmac=00-00-00-00-00-00\r\n");
    }
    let _ = write!(sdp, "a=mediaclk:direct=0\r\n");
    sdp
}

pub fn build_sap_packet(desc: &Aes67StreamDescriptor, delete: bool) -> Vec<u8> {
    let sdp = build_sdp(desc);
    let mut out = Vec::with_capacity(8 + SAP_MIME_SDP.len() + sdp.len());
    let flags: u8 = if delete { 0x24 } else { 0x20 };
    out.push(flags);
    out.push(0);
    out.extend_from_slice(&desc.msg_hash().to_be_bytes());
    out.extend_from_slice(&desc.origin_ip.octets());
    out.extend_from_slice(SAP_MIME_SDP);
    out.extend_from_slice(sdp.as_bytes());
    out
}

pub fn parse_sap_packet(packet: &[u8]) -> Option<SapMessage> {
    if packet.len() < 8 {
        return None;
    }

    let b0 = packet[0];
    let version = b0 >> 5;
    let is_ipv6 = (b0 & 0x10) != 0;
    let is_delete = (b0 & 0x04) != 0;
    let is_encrypted = (b0 & 0x02) != 0;
    let is_compressed = (b0 & 0x01) != 0;
    if version != 1 || is_ipv6 || is_encrypted || is_compressed {
        return None;
    }

    let auth_len = usize::from(packet[1]) * 4;
    let msg_hash = u16::from_be_bytes([packet[2], packet[3]]);
    let origin_ip = Ipv4Addr::new(packet[4], packet[5], packet[6], packet[7]);

    let mut offset = 8 + auth_len;
    if offset >= packet.len() {
        return None;
    }

    if packet[offset..].starts_with(SAP_MIME_SDP) {
        offset += SAP_MIME_SDP.len();
    } else if !packet[offset..].starts_with(b"v=0")
        && let Some(nul_pos) = packet[offset..].iter().position(|&b| b == 0)
    {
        offset += nul_pos + 1;
    }

    let sdp_text = str::from_utf8(packet.get(offset..)?).ok()?;
    if is_delete {
        let key = parse_sdp(sdp_text).map(|d| d.key());
        return Some(SapMessage::Delete { origin_ip, msg_hash, key });
    }

    let mut desc = parse_sdp(sdp_text)?;
    if desc.origin_ip.is_unspecified() {
        desc.origin_ip = origin_ip;
    }
    Some(SapMessage::Announce(desc))
}

pub fn parse_sdp(sdp: &str) -> Option<Aes67StreamDescriptor> {
    let mut name: Option<String> = None;
    let mut multicast_addr: Option<Ipv4Addr> = None;
    let mut origin_ip = Ipv4Addr::UNSPECIFIED;
    let mut session_id: u64 = 0;
    let mut port: Option<u16> = None;
    let mut payload_type: Option<u8> = None;
    let mut encoding = AudioEncoding::L24;
    let mut sample_rate = DEFAULT_SAMPLE_RATE;
    let mut channels: u16 = 2;
    let mut ptime_ms: f32 = 1.0;
    let mut ptp_refclk: Option<PtpClockRef> = None;

    for raw_line in sdp.lines() {
        let line = raw_line.trim();
        if let Some(val) = line.strip_prefix("s=") {
            name = Some(val.trim().to_owned());
        } else if let Some(val) = line.strip_prefix("o=") {
            let parts: Vec<&str> = val.split_whitespace().collect();
            if parts.len() >= 2
                && let Ok(sid) = parts[1].parse::<u64>()
            {
                session_id = sid;
            }
            if let Some(ip_str) = parts.last()
                && let Ok(ip) = ip_str.parse::<Ipv4Addr>()
            {
                origin_ip = ip;
            }
        } else if let Some(val) = line.strip_prefix("c=") {
            if let Some(ip_token) = val.split_whitespace().nth(2) {
                let ip_only = ip_token.split('/').next().unwrap_or(ip_token);
                if let Ok(ip) = ip_only.parse::<Ipv4Addr>() {
                    multicast_addr = Some(ip);
                }
            }
        } else if let Some(val) = line.strip_prefix("m=audio ") {
            let parts: Vec<&str> = val.split_whitespace().collect();
            if parts.len() >= 3 {
                port = parts[0].parse::<u16>().ok();
                payload_type = parts[2].parse::<u8>().ok();
            }
        } else if let Some(val) = line.strip_prefix("a=rtpmap:") {
            parse_rtpmap(val, &mut payload_type, &mut encoding, &mut sample_rate, &mut channels);
        } else if let Some(val) = line.strip_prefix("a=ptime:")
            && let Ok(p) = val.trim().parse::<f32>()
            && p > 0.0
        {
            ptime_ms = p;
        } else if let Some(val) = line.strip_prefix("a=ts-refclk:")
            && let Some(ptp) = PtpClockRef::parse_sdp_value(val)
        {
            ptp_refclk = Some(ptp);
        }
    }

    let multicast_addr = multicast_addr?;
    let port = port?;
    let name = name.unwrap_or_else(|| format!("{multicast_addr}:{port}"));

    Some(Aes67StreamDescriptor {
        name,
        multicast_addr,
        port,
        sample_rate,
        channels,
        encoding,
        payload_type: payload_type.unwrap_or(DEFAULT_PAYLOAD_TYPE),
        ptime_ms,
        origin_ip,
        session_id,
        ptp_refclk,
    })
}

fn parse_rtpmap(
    val: &str,
    payload_type: &mut Option<u8>,
    encoding: &mut AudioEncoding,
    sample_rate: &mut u32,
    channels: &mut u16,
) {
    let mut parts = val.split_whitespace();
    let Some(pt_str) = parts.next() else {
        return;
    };
    let Some(codec_str) = parts.next() else {
        return;
    };
    let Ok(pt) = pt_str.parse::<u8>() else {
        return;
    };
    if let Some(expected_pt) = *payload_type
        && expected_pt != pt
    {
        return;
    }

    let fields: Vec<&str> = codec_str.split('/').collect();
    if fields.len() < 2 {
        return;
    }
    if fields[0].eq_ignore_ascii_case("L24") {
        *encoding = AudioEncoding::L24;
    } else if fields[0].eq_ignore_ascii_case("L16") {
        *encoding = AudioEncoding::L16;
    } else {
        return;
    }
    if let Ok(sr) = fields[1].parse::<u32>() {
        *sample_rate = sr;
    }
    if let Some(ch_str) = fields.get(2)
        && let Ok(ch) = ch_str.parse::<u16>()
    {
        *channels = ch.max(1);
    }
    *payload_type = Some(pt);
}
