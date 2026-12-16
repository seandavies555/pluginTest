use serde::{Deserialize, Serialize};

pub const RTP_HEADER_LEN: usize = 12;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum AudioEncoding {
    #[default]
    L24,
    L16,
}

impl AudioEncoding {
    pub const fn bytes_per_sample(self) -> usize {
        match self {
            Self::L24 => 3,
            Self::L16 => 2,
        }
    }

    pub const fn sdp_name(self) -> &'static str {
        match self {
            Self::L24 => "L24",
            Self::L16 => "L16",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RtpHeader {
    pub payload_type: u8,
    pub sequence: u16,
    pub timestamp: u32,
    pub ssrc: u32,
    pub marker: bool,
}

pub fn parse_rtp_packet(packet: &[u8]) -> Option<(RtpHeader, &[u8])> {
    if packet.len() < RTP_HEADER_LEN {
        return None;
    }

    let b0 = packet[0];
    if (b0 >> 6) != 2 {
        return None;
    }
    let has_padding = (b0 & 0x20) != 0;
    let has_extension = (b0 & 0x10) != 0;
    let csrc_count = usize::from(b0 & 0x0F);

    let b1 = packet[1];
    let marker = (b1 & 0x80) != 0;
    let payload_type = b1 & 0x7F;
    let sequence = u16::from_be_bytes([packet[2], packet[3]]);
    let timestamp = u32::from_be_bytes([packet[4], packet[5], packet[6], packet[7]]);
    let ssrc = u32::from_be_bytes([packet[8], packet[9], packet[10], packet[11]]);

    let mut offset = RTP_HEADER_LEN + csrc_count * 4;
    if offset > packet.len() {
        return None;
    }

    if has_extension {
        if offset + 4 > packet.len() {
            return None;
        }
        let ext_words = usize::from(u16::from_be_bytes([packet[offset + 2], packet[offset + 3]]));
        offset += 4 + ext_words * 4;
        if offset > packet.len() {
            return None;
        }
    }

    let mut end = packet.len();
    if has_padding {
        let pad_len = usize::from(*packet.last()?);
        if pad_len == 0 || pad_len > end.saturating_sub(offset) {
            return None;
        }
        end -= pad_len;
    }

    Some((RtpHeader { payload_type, sequence, timestamp, ssrc, marker }, &packet[offset..end]))
}

pub fn decode_interleaved_pair(
    payload: &[u8],
    encoding: AudioEncoding,
    total_channels: u16,
    left_ch: u16,
    right_ch: u16,
    out_l: &mut Vec<f32>,
    out_r: &mut Vec<f32>,
) -> usize {
    let ch_count = usize::from(total_channels.max(1));
    let bps = encoding.bytes_per_sample();
    let frame_bytes = ch_count * bps;
    if frame_bytes == 0 {
        return 0;
    }

    let frames = payload.len() / frame_bytes;
    out_l.clear();
    out_r.clear();
    out_l.reserve(frames);
    out_r.reserve(frames);

    let l_idx = usize::from(left_ch).min(ch_count - 1);
    let r_idx = usize::from(right_ch).min(ch_count - 1);

    for frame in payload.chunks_exact(frame_bytes) {
        out_l.push(decode_sample(frame, l_idx, encoding));
        out_r.push(decode_sample(frame, r_idx, encoding));
    }
    frames
}

pub fn encode_rtp_stereo(
    header: RtpHeader,
    encoding: AudioEncoding,
    left: &[f32],
    right: &[f32],
    out_buf: &mut Vec<u8>,
) {
    let frames = left.len().min(right.len());
    let bps = encoding.bytes_per_sample();
    out_buf.clear();
    out_buf.reserve(RTP_HEADER_LEN + frames * 2 * bps);

    out_buf.push(0x80);
    out_buf.push((u8::from(header.marker) << 7) | (header.payload_type & 0x7F));
    out_buf.extend_from_slice(&header.sequence.to_be_bytes());
    out_buf.extend_from_slice(&header.timestamp.to_be_bytes());
    out_buf.extend_from_slice(&header.ssrc.to_be_bytes());

    for (&l, &r) in left.iter().take(frames).zip(right.iter().take(frames)) {
        encode_sample(l, encoding, out_buf);
        encode_sample(r, encoding, out_buf);
    }
}

#[inline]
fn decode_sample(frame: &[u8], ch_idx: usize, encoding: AudioEncoding) -> f32 {
    match encoding {
        AudioEncoding::L24 => {
            let off = ch_idx * 3;
            let raw = ((i32::from(frame[off]) << 24)
                | (i32::from(frame[off + 1]) << 16)
                | (i32::from(frame[off + 2]) << 8))
                >> 8;
            raw as f32 / 8_388_608.0
        }
        AudioEncoding::L16 => {
            let off = ch_idx * 2;
            let raw = i16::from_be_bytes([frame[off], frame[off + 1]]);
            f32::from(raw) / 32_768.0
        }
    }
}

#[inline]
fn encode_sample(sample: f32, encoding: AudioEncoding, out: &mut Vec<u8>) {
    let clamped = sample.clamp(-1.0, 1.0);
    match encoding {
        AudioEncoding::L24 => {
            let scaled = (clamped * 8_388_607.0).round() as i32;
            let v = scaled.clamp(-8_388_608, 8_388_607);
            let bytes = v.to_be_bytes();
            out.extend_from_slice(&bytes[1..4]);
        }
        AudioEncoding::L16 => {
            let scaled = (clamped * 32_767.0).round() as i32;
            let v = scaled.clamp(-32_768, 32_767) as i16;
            out.extend_from_slice(&v.to_be_bytes());
        }
    }
}
