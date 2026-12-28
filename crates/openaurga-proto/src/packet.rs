pub const MAGIC: [u8; 4] = *b"RHVA";
pub const HEADER_LEN: usize = 16;
pub const VERSION: u8 = 3;
const INVERTED: u8 = 0x80;

pub mod kind {
    pub const AUDIO: u8 = 1;
    pub const VIDEO: u8 = 2;
    pub const INPUT: u8 = 3;
    pub const HANDSHAKE: u8 = 4;
    pub const READY: u8 = 5;
    pub const LATENCY: u8 = 6;
    pub const COMMAND: u8 = 8;
    pub const HDMI: u8 = 20;
    pub const AUDIO_FORMAT: u8 = 21;
    pub const PARITY: u8 = 22;
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Packet {
    pub version: u8,
    pub kind: u8,
    pub total: u16,
    pub id: u16,
    pub no: u32,
    pub payload: Vec<u8>,
}

impl Packet {
    pub fn new(kind: u8, no: u32, payload: Vec<u8>) -> Self {
        Self { version: VERSION, kind, total: 0, id: 0, no, payload }
    }

    /// The acknowledgement the device expects for status packets: same header, no payload.
    pub fn echo(&self) -> Self {
        Self { payload: Vec::new(), ..self.clone() }
    }

    pub fn encode(&self) -> Vec<u8> {
        let mut b = Vec::with_capacity(HEADER_LEN + self.payload.len());
        b.extend(MAGIC);
        b.push(self.version);
        b.push(self.kind);
        b.extend(self.total.to_le_bytes());
        b.extend(self.id.to_le_bytes());
        b.extend(self.no.to_le_bytes());
        b.extend((self.payload.len() as u16).to_le_bytes());
        b.extend(&self.payload);
        b
    }

    /// The same packet with its payload inverted, which receivers undo.
    pub fn encode_inverted(&self) -> Vec<u8> {
        let mut b = self.encode();
        b[5] |= INVERTED;
        b[HEADER_LEN..].iter_mut().for_each(|x| *x = !*x);
        b
    }
}

pub fn u16_at(b: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_le_bytes(b.get(at..at + 2)?.try_into().ok()?))
}

pub fn u32_at(b: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(b.get(at..at + 4)?.try_into().ok()?))
}

/// Splits a datagram into packets. Stops at the first malformed one.
pub fn parse_datagram(mut b: &[u8]) -> Vec<Packet> {
    let mut out = Vec::new();
    while b.len() >= HEADER_LEN && b[..4] == MAGIC {
        let size = u16::from_le_bytes([b[14], b[15]]) as usize;
        let Some(body) = b.get(HEADER_LEN..HEADER_LEN + size) else { break };
        let mut payload = body.to_vec();
        if b[5] & INVERTED != 0 {
            payload.iter_mut().for_each(|x| *x = !*x);
        }
        out.push(Packet {
            version: b[4],
            kind: b[5] & !INVERTED,
            total: u16::from_le_bytes([b[6], b[7]]),
            id: u16::from_le_bytes([b[8], b[9]]),
            no: u32::from_le_bytes([b[10], b[11], b[12], b[13]]),
            payload,
        });
        b = &b[HEADER_LEN + size..];
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip_two_packets() {
        let a = Packet { version: 3, kind: 2, total: 7, id: 5, no: 0x01020304, payload: vec![1, 2, 3] };
        let b = Packet::new(kind::READY, 9, vec![]);
        let mut wire = a.encode();
        wire.extend(b.encode());
        assert_eq!(parse_datagram(&wire), vec![a, b]);
    }

    #[test]
    fn inverted_payload_is_restored() {
        let mut wire = Packet::new(kind::INPUT, 1, vec![0x0f, 0xff]).encode();
        wire[5] |= 0x80;
        wire[16] = !wire[16];
        wire[17] = !wire[17];
        assert_eq!(parse_datagram(&wire)[0], Packet::new(kind::INPUT, 1, vec![0x0f, 0xff]));
    }

    #[test]
    fn truncated_packet_is_ignored() {
        let wire = Packet::new(kind::AUDIO, 1, vec![0; 50]).encode();
        assert!(parse_datagram(&wire[..40]).is_empty());
        assert!(parse_datagram(b"RHVA").is_empty());
    }
}
