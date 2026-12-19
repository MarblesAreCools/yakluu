//! The `yakluu/call/1` wire format: control frames on one bidirectional
//! stream, and Opus audio in QUIC datagrams.

use serde::{Deserialize, Serialize};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};

pub const CALL_ALPN: &[u8] = b"yakluu/call/1";

/// Picked at random by the caller; tags every audio datagram of the call.
pub type CallId = u64;

/// Control frames are tiny; anything bigger is junk.
pub const MAX_CONTROL: usize = 1024;

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(tag = "t", rename_all = "snake_case")]
pub enum Control {
    Ring {
        call: CallId,
    },
    /// Back after the link dropped, same call.
    Resume {
        call: CallId,
    },
    /// `dropped`: in glare, the call we gave up for this one. Its late Ring is ignored.
    Accept {
        call: CallId,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        dropped: Option<CallId>,
    },
    Decline {
        call: CallId,
    },
    Busy {
        call: CallId,
    },
    End {
        call: CallId,
    },
    State {
        call: CallId,
        muted: bool,
        deafened: bool,
    },
    /// We started (`codec` set) or stopped (`None`) sending this kind of video.
    Video {
        call: CallId,
        kind: crate::video::VideoKind,
        codec: Option<String>,
    },
    /// Please send a keyframe of this kind: frames were lost.
    Keyframe {
        call: CallId,
        kind: crate::video::VideoKind,
    },
}

/// Writes one frame: a u16 big-endian length, then the JSON.
pub async fn write_control<W: AsyncWrite + Unpin>(w: &mut W, c: &Control) -> std::io::Result<()> {
    let body = serde_json::to_vec(c).map_err(std::io::Error::other)?;
    w.write_all(&(body.len() as u16).to_be_bytes()).await?;
    w.write_all(&body).await?;
    w.flush().await
}

/// Reads one frame; `None` when the stream ended cleanly between frames.
pub async fn read_control<R: AsyncRead + Unpin>(r: &mut R) -> std::io::Result<Option<Control>> {
    let mut len = [0u8; 2];
    match r.read_exact(&mut len).await {
        Ok(_) => {}
        Err(e) if e.kind() == std::io::ErrorKind::UnexpectedEof => return Ok(None),
        Err(e) => return Err(e),
    }
    let len = u16::from_be_bytes(len) as usize;
    if len > MAX_CONTROL {
        return Err(std::io::Error::other("control frame too large"));
    }
    let mut body = vec![0u8; len];
    r.read_exact(&mut body).await?;
    serde_json::from_slice(&body)
        .map(Some)
        .map_err(std::io::Error::other)
}

const VERSION: u8 = 1;
/// Version, call id, sequence number, timestamp.
pub const HEADER: usize = 1 + 8 + 2 + 4;

/// One Opus frame of a call, as sent in a datagram.
#[derive(Clone, Debug, PartialEq)]
pub struct Packet {
    pub call: CallId,
    /// Counts packets sent.
    pub seq: u16,
    /// Counts samples, including frames that DTX didn't send.
    pub ts: u32,
    pub payload: Vec<u8>,
}

pub fn encode_packet(p: &Packet) -> Vec<u8> {
    let mut b = Vec::with_capacity(HEADER + p.payload.len());
    b.push(VERSION);
    b.extend_from_slice(&p.call.to_le_bytes());
    b.extend_from_slice(&p.seq.to_le_bytes());
    b.extend_from_slice(&p.ts.to_le_bytes());
    b.extend_from_slice(&p.payload);
    b
}

pub fn decode_packet(b: &[u8]) -> Option<Packet> {
    if b.len() <= HEADER || b[0] != VERSION {
        return None;
    }
    Some(Packet {
        call: u64::from_le_bytes(b[1..9].try_into().ok()?),
        seq: u16::from_le_bytes(b[9..11].try_into().ok()?),
        ts: u32::from_le_bytes(b[11..15].try_into().ok()?),
        payload: b[HEADER..].to_vec(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn packet_round_trips() {
        let p = Packet {
            call: 0x0102_0304_0506_0708,
            seq: 65535,
            ts: u32::MAX,
            payload: (0..120).collect(),
        };
        let b = encode_packet(&p);
        assert_eq!(b.len(), HEADER + 120);
        assert_eq!(decode_packet(&b), Some(p));
    }

    #[test]
    fn packet_rejects_junk() {
        assert_eq!(decode_packet(&[]), None);
        let mut b = encode_packet(&Packet {
            call: 1,
            seq: 1,
            ts: 1,
            payload: vec![9],
        });
        b[0] = 2;
        assert_eq!(decode_packet(&b), None);
        b[0] = 1;
        assert_eq!(decode_packet(&b[..HEADER]), None);
    }

    fn all() -> Vec<Control> {
        vec![
            Control::Ring { call: 7 },
            Control::Resume { call: 7 },
            Control::Accept {
                call: 7,
                dropped: None,
            },
            Control::Accept {
                call: 7,
                dropped: Some(8),
            },
            Control::Decline { call: 7 },
            Control::Busy { call: 7 },
            Control::End { call: 7 },
            Control::State {
                call: 7,
                muted: true,
                deafened: false,
            },
        ]
    }

    #[tokio::test]
    async fn control_round_trips_over_a_stream() {
        let (mut w, mut r) = tokio::io::duplex(4096);
        for c in all() {
            write_control(&mut w, &c).await.unwrap();
        }
        drop(w);
        for c in all() {
            assert_eq!(read_control(&mut r).await.unwrap(), Some(c));
        }
        assert_eq!(read_control(&mut r).await.unwrap(), None);
    }

    #[tokio::test]
    async fn control_refuses_huge_frame() {
        use tokio::io::AsyncWriteExt;
        let (mut w, mut r) = tokio::io::duplex(8192);
        w.write_all(&5000u16.to_be_bytes()).await.unwrap();
        w.write_all(&[b'x'; 5000]).await.unwrap();
        assert!(read_control(&mut r).await.is_err());
    }

    #[tokio::test]
    async fn control_refuses_unknown_json() {
        use tokio::io::AsyncWriteExt;
        let (mut w, mut r) = tokio::io::duplex(8192);
        let body = br#"{"t":"dance"}"#;
        w.write_all(&(body.len() as u16).to_be_bytes())
            .await
            .unwrap();
        w.write_all(body).await.unwrap();
        assert!(read_control(&mut r).await.is_err());
    }
}
