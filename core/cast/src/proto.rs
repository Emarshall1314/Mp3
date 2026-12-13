//! The Cast v2 wire format: each message is a 4-byte big-endian length followed by a protobuf
//! `CastMessage`. Only string payloads are used, so the encoding is written out by hand rather
//! than pulling in a protobuf toolchain.
//!
//! ```text
//! message CastMessage {
//!   required ProtocolVersion protocol_version = 1;  // 0: CASTV2_1_0
//!   required string source_id = 2;
//!   required string destination_id = 3;
//!   required string namespace = 4;
//!   required PayloadType payload_type = 5;          // 0: STRING, 1: BINARY
//!   optional string payload_utf8 = 6;
//!   optional bytes payload_binary = 7;
//! }
//! ```

/// Messages bigger than this are refused (the protocol's own limit is 64 KiB).
pub const MAX_MESSAGE: usize = 64 * 1024;

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Message {
    pub source: String,
    pub destination: String,
    pub namespace: String,
    pub payload: String,
}

fn varint(out: &mut Vec<u8>, mut v: u64) {
    while v >= 0x80 {
        out.push((v as u8) | 0x80);
        v >>= 7;
    }
    out.push(v as u8);
}

fn string_field(out: &mut Vec<u8>, field: u8, s: &str) {
    out.push((field << 3) | 2);
    varint(out, s.len() as u64);
    out.extend_from_slice(s.as_bytes());
}

impl Message {
    pub fn new(source: &str, destination: &str, namespace: &str, payload: &str) -> Self {
        Self {
            source: source.into(),
            destination: destination.into(),
            namespace: namespace.into(),
            payload: payload.into(),
        }
    }

    /// The message with its length prefix, ready to write.
    pub fn frame(&self) -> Vec<u8> {
        let mut body = Vec::with_capacity(self.payload.len() + 96);
        body.extend_from_slice(&[0x08, 0x00]);
        string_field(&mut body, 2, &self.source);
        string_field(&mut body, 3, &self.destination);
        string_field(&mut body, 4, &self.namespace);
        body.extend_from_slice(&[0x28, 0x00]);
        string_field(&mut body, 6, &self.payload);
        let mut out = Vec::with_capacity(body.len() + 4);
        out.extend_from_slice(&(body.len() as u32).to_be_bytes());
        out.extend_from_slice(&body);
        out
    }

    /// Parses one message body (without the length prefix).
    pub fn decode(mut b: &[u8]) -> Option<Self> {
        fn read_varint(b: &mut &[u8]) -> Option<u64> {
            let mut v = 0u64;
            for shift in (0..64).step_by(7) {
                let (&byte, rest) = b.split_first()?;
                *b = rest;
                v |= u64::from(byte & 0x7f) << shift;
                if byte & 0x80 == 0 {
                    return Some(v);
                }
            }
            None
        }
        let mut m = Message::default();
        while !b.is_empty() {
            let key = read_varint(&mut b)?;
            let (field, wire) = (key >> 3, key & 7);
            match wire {
                0 => {
                    read_varint(&mut b)?;
                }
                2 => {
                    let len = usize::try_from(read_varint(&mut b)?).ok()?;
                    if len > b.len() {
                        return None;
                    }
                    let (bytes, rest) = b.split_at(len);
                    b = rest;
                    let text = || String::from_utf8_lossy(bytes).into_owned();
                    match field {
                        2 => m.source = text(),
                        3 => m.destination = text(),
                        4 => m.namespace = text(),
                        6 => m.payload = text(),
                        _ => {}
                    }
                }
                5 => b = b.get(4..)?,
                1 => b = b.get(8..)?,
                _ => return None,
            }
        }
        Some(m)
    }
}

/// Collects bytes off the wire and yields whole messages.
#[derive(Debug, Default)]
pub struct Reader {
    buf: Vec<u8>,
}

impl Reader {
    pub fn push(&mut self, bytes: &[u8]) {
        self.buf.extend_from_slice(bytes);
    }

    /// The next whole message; `Err` when the stream is corrupt and the connection should close.
    pub fn next_message(&mut self) -> Result<Option<Message>, String> {
        if self.buf.len() < 4 {
            return Ok(None);
        }
        let len = u32::from_be_bytes([self.buf[0], self.buf[1], self.buf[2], self.buf[3]]) as usize;
        if len > MAX_MESSAGE {
            return Err(format!("message of {len} bytes"));
        }
        if self.buf.len() < 4 + len {
            return Ok(None);
        }
        let msg = Message::decode(&self.buf[4..4 + len]).ok_or("unreadable message")?;
        self.buf.drain(..4 + len);
        Ok(Some(msg))
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    #[test]
    fn round_trip_and_split_reads() {
        let long = "x".repeat(300);
        let a = Message::new(
            "sender-0",
            "receiver-0",
            "urn:x-cast:com.google.cast.tp.heartbeat",
            r#"{"type":"PING"}"#,
        );
        let b = Message::new(
            "sender-0",
            "web-5",
            "urn:x-cast:com.google.cast.media",
            &long,
        );
        let mut wire = a.frame();
        wire.extend(b.frame());
        let mut r = Reader::default();
        let mut got = Vec::new();
        for byte in wire.chunks(7) {
            r.push(byte);
            while let Some(m) = r.next_message().unwrap() {
                got.push(m);
            }
        }
        assert_eq!(got, [a, b]);
    }

    #[test]
    fn known_bytes() {
        // A CONNECT as a Cast sender library encodes it.
        let m = Message::new("a", "b", "n", "p");
        assert_eq!(
            m.frame(),
            [
                0, 0, 0, 16, 0x08, 0, 0x12, 1, b'a', 0x1a, 1, b'b', 0x22, 1, b'n', 0x28, 0, 0x32,
                1, b'p'
            ]
        );
    }

    #[test]
    fn refuses_huge_and_corrupt_messages() {
        let mut r = Reader::default();
        r.push(&[0, 1, 0, 1]);
        assert!(r.next_message().is_err());
        let mut r = Reader::default();
        r.push(&[0, 0, 0, 2, 0x12, 9]);
        assert!(r.next_message().is_err());
    }
}
