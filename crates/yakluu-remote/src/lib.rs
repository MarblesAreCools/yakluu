//! The protocol between a paired phone and its computer, spoken on [`REMOTE_ALPN`].
//!
//! The phone opens one bidirectional stream and sends [`Frame::Hello`]. An unpaired
//! phone then sends [`Frame::Pair`] with the secret from a pairing code. After that,
//! the phone sends requests and the computer answers them and streams UI events.

use std::sync::OnceLock;

use data_encoding::{Encoding, Specification};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};

pub const REMOTE_ALPN: &[u8] = b"yakluu/remote/1";
pub const PROTOCOL_VERSION: u32 = 1;
/// Frames bigger than this are refused, in both directions.
pub const MAX_FRAME: usize = 1 << 20;

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub enum Frame {
    Hello {
        version: u32,
    },
    /// An unpaired phone proving it holds a fresh pairing code.
    Pair {
        secret: [u8; 16],
        name: String,
    },
    /// Pairing (or reconnecting) worked. The key phones use for Web Push subscriptions.
    Welcome {
        vapid_public: String,
    },
    /// The computer refuses this phone; the connection closes after it. With
    /// `keep`, the phone stays paired and tries again later (an update or a
    /// passing problem on the computer); without it, the phone forgets the pairing.
    Denied {
        reason: String,
        #[serde(default)]
        keep: bool,
    },
    Request {
        id: u32,
        cmd: String,
        args: Value,
    },
    Response {
        id: u32,
        ok: Option<Value>,
        err: Option<String>,
    },
    /// A UI event, exactly as the desktop window gets it.
    Event(Value),
}

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum FrameError {
    #[error("frame too large")]
    TooLarge,
    #[error("malformed frame")]
    Malformed,
    #[error("connection closed")]
    Closed,
}

/// A frame as bytes: a 4-byte big-endian length, then JSON.
pub fn encode(frame: &Frame) -> Result<Vec<u8>, FrameError> {
    let json = serde_json::to_vec(frame).map_err(|_| FrameError::Malformed)?;
    if json.len() > MAX_FRAME {
        return Err(FrameError::TooLarge);
    }
    let mut out = Vec::with_capacity(4 + json.len());
    out.extend_from_slice(&(json.len() as u32).to_be_bytes());
    out.extend_from_slice(&json);
    Ok(out)
}

pub fn decode(buf: &[u8]) -> Result<Frame, FrameError> {
    serde_json::from_slice(buf).map_err(|_| FrameError::Malformed)
}

pub async fn write_frame<W: AsyncWrite + Unpin>(
    w: &mut W,
    frame: &Frame,
) -> Result<(), FrameError> {
    let bytes = encode(frame)?;
    w.write_all(&bytes).await.map_err(|_| FrameError::Closed)?;
    w.flush().await.map_err(|_| FrameError::Closed)
}

pub async fn read_frame<R: AsyncRead + Unpin>(r: &mut R) -> Result<Frame, FrameError> {
    let mut len = [0u8; 4];
    r.read_exact(&mut len)
        .await
        .map_err(|_| FrameError::Closed)?;
    let len = u32::from_be_bytes(len) as usize;
    if len > MAX_FRAME {
        return Err(FrameError::TooLarge);
    }
    let mut buf = vec![0u8; len];
    r.read_exact(&mut buf)
        .await
        .map_err(|_| FrameError::Closed)?;
    decode(&buf)
}

/// The code a computer shows to pair a phone: its key and a one-time secret.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PairingCode {
    pub computer: [u8; 32],
    pub secret: [u8; 16],
}

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum PairingError {
    #[error("This isn't a YaKluu pairing code")]
    WrongPrefix,
    #[error("This pairing code is incomplete")]
    BadLength,
    #[error("This pairing code looks mistyped")]
    Mistyped,
}

const PAIR_PREFIX: &str = "yakluu-pair:";
const PAIR_VERSION: u8 = 0x01;
const PAIR_RAW_LEN: usize = 1 + 32 + 16 + 4;

fn crockford() -> &'static Encoding {
    static ENC: OnceLock<Encoding> = OnceLock::new();
    ENC.get_or_init(|| {
        let mut spec = Specification::new();
        spec.symbols.push_str("0123456789abcdefghjkmnpqrstvwxyz");
        spec.check_trailing_bits = false;
        spec.encoding().expect("valid Crockford spec")
    })
}

fn pair_checksum(body: &[u8]) -> u32 {
    let mut h = crc32fast::Hasher::new();
    h.update(body);
    h.finalize()
}

impl PairingCode {
    pub fn to_text(&self) -> String {
        let mut raw = Vec::with_capacity(PAIR_RAW_LEN);
        raw.push(PAIR_VERSION);
        raw.extend_from_slice(&self.computer);
        raw.extend_from_slice(&self.secret);
        let sum = pair_checksum(&raw);
        raw.extend_from_slice(&sum.to_be_bytes());
        format!("{PAIR_PREFIX}{}", crockford().encode(&raw))
    }

    pub fn parse(s: &str) -> Result<PairingCode, PairingError> {
        let lower = s.trim().to_lowercase();
        let body = lower
            .strip_prefix(PAIR_PREFIX)
            .ok_or(PairingError::WrongPrefix)?;
        let body: String = body
            .chars()
            .filter(|c| !c.is_whitespace() && *c != '-')
            .collect();
        let raw = crockford()
            .decode(body.as_bytes())
            .map_err(|_| PairingError::BadLength)?;
        if raw.len() != PAIR_RAW_LEN {
            return Err(PairingError::BadLength);
        }
        let (head, sum) = raw.split_at(PAIR_RAW_LEN - 4);
        if head[0] != PAIR_VERSION || pair_checksum(head).to_be_bytes() != sum {
            return Err(PairingError::Mistyped);
        }
        Ok(PairingCode {
            computer: head[1..33].try_into().expect("32 bytes"),
            secret: head[33..49].try_into().expect("16 bytes"),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frame_roundtrip() {
        let frames = [
            Frame::Hello { version: 1 },
            Frame::Pair {
                secret: [7; 16],
                name: "iPhone".into(),
            },
            Frame::Welcome {
                vapid_public: "BPk".into(),
            },
            Frame::Denied {
                reason: "Not paired".into(),
                keep: false,
            },
            Frame::Request {
                id: 3,
                cmd: "send".into(),
                args: serde_json::json!({"body": "hi"}),
            },
            Frame::Response {
                id: 3,
                ok: Some(serde_json::json!({"id": "ab"})),
                err: None,
            },
            Frame::Event(serde_json::json!({"type": "unread", "count": 2})),
        ];
        for f in frames {
            let bytes = encode(&f).unwrap();
            assert_eq!(
                u32::from_be_bytes(bytes[..4].try_into().unwrap()) as usize,
                bytes.len() - 4
            );
            assert_eq!(decode(&bytes[4..]).unwrap(), f);
        }
        assert_eq!(decode(b"{nope"), Err(FrameError::Malformed));
        let huge = Frame::Event(Value::String("x".repeat(MAX_FRAME)));
        assert_eq!(encode(&huge), Err(FrameError::TooLarge));
    }

    #[tokio::test]
    async fn frames_over_a_stream() {
        let (mut a, mut b) = tokio::io::duplex(64);
        let sent = Frame::Request {
            id: 1,
            cmd: "messages".into(),
            args: serde_json::json!({}),
        };
        let s2 = sent.clone();
        let w = async move { write_frame(&mut a, &s2).await.unwrap() };
        let (_, got) = tokio::join!(w, read_frame(&mut b));
        assert_eq!(got.unwrap(), sent);
        // The other side went away.
        assert_eq!(read_frame(&mut b).await, Err(FrameError::Closed));
    }

    #[tokio::test]
    async fn oversized_length_is_refused_before_reading() {
        let (mut a, mut b) = tokio::io::duplex(64);
        use tokio::io::AsyncWriteExt;
        a.write_all(&((MAX_FRAME as u32) + 1).to_be_bytes())
            .await
            .unwrap();
        assert_eq!(read_frame(&mut b).await, Err(FrameError::TooLarge));
    }

    #[test]
    fn pairing_code_roundtrip_and_rejects_garbage() {
        let c = PairingCode {
            computer: [0xab; 32],
            secret: [0x11; 16],
        };
        let text = c.to_text();
        assert!(text.starts_with("yakluu-pair:"), "{text}");
        assert_eq!(PairingCode::parse(&text), Ok(c));
        assert_eq!(
            PairingCode::parse(&format!("  {}  ", text.to_uppercase())),
            Ok(c)
        );
        assert_eq!(
            PairingCode::parse("yakluu:abcd"),
            Err(PairingError::WrongPrefix)
        );
        assert_eq!(
            PairingCode::parse("yakluu-pair:abcd"),
            Err(PairingError::BadLength)
        );
        // One wrong character.
        let mut chars: Vec<char> = text.chars().collect();
        let i = chars.len() - 10;
        chars[i] = if chars[i] == 'a' { 'b' } else { 'a' };
        let typo: String = chars.into_iter().collect();
        assert_eq!(PairingCode::parse(&typo), Err(PairingError::Mistyped));
    }
}
