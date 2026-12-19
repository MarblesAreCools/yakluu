//! The audio half of a call: encoding what we say, smoothing and decoding
//! what we hear.

use std::time::Instant;

use yakluu_voice::{CodecError, VoiceDecoder, VoiceEncoder, FRAME_SAMPLES};

use crate::jitter::{JitterBuffer, Pull, TalkDetector};
use crate::proto::{CallId, Packet};

/// Opus packets this small carry no speech (DTX).
const DTX_MAX: usize = 2;

/// Sends `b` if it fits in a datagram (`max` is `None` when the link has
/// datagrams off). Returns whether it went out.
pub(crate) fn send_fitting(max: Option<usize>, b: Vec<u8>, send: &mut impl FnMut(Vec<u8>)) -> bool {
    match max {
        Some(m) if b.len() <= m => {
            send(b);
            true
        }
        _ => false,
    }
}

/// What we say.
pub(crate) struct Tx {
    call: CallId,
    enc: VoiceEncoder,
    seq: u16,
    ts: u32,
    /// The last packet sent carried sound; the next DTX packet marks silence.
    sounding: bool,
}

impl Tx {
    pub(crate) fn new(call: CallId) -> Result<Tx, CodecError> {
        Ok(Tx {
            call,
            enc: VoiceEncoder::new()?,
            seq: 0,
            ts: 0,
            sounding: false,
        })
    }

    pub(crate) fn call(&self) -> CallId {
        self.call
    }

    /// One 20 ms frame. `allowed` is false while muted or push-to-talk is up:
    /// nothing goes out, but time moves on.
    pub(crate) fn frame(&mut self, pcm: &[i16], allowed: bool) -> Option<Packet> {
        let ts = self.ts;
        self.ts = self.ts.wrapping_add(FRAME_SAMPLES as u32);
        if !allowed {
            self.sounding = false;
            return None;
        }
        let payload = self.enc.encode(pcm).ok()?;
        if payload.len() <= DTX_MAX {
            if !self.sounding {
                return None;
            }
            self.sounding = false;
        } else {
            self.sounding = true;
        }
        let seq = self.seq;
        self.seq = self.seq.wrapping_add(1);
        Some(Packet {
            call: self.call,
            seq,
            ts,
            payload,
        })
    }
}

/// What we hear.
pub(crate) struct Rx {
    call: CallId,
    jb: JitterBuffer,
    dec: VoiceDecoder,
    talk: TalkDetector,
    faults: Faults,
    seen: FaultState,
}

#[derive(Default, Clone, Copy)]
pub(crate) struct Faults {
    pub drop_every: Option<u32>,
    pub reorder_pairs: bool,
}

/// Test faults applied before the jitter buffer.
#[derive(Default)]
struct FaultState {
    count: u32,
    held: Option<Packet>,
}

impl Rx {
    pub(crate) fn new(call: CallId) -> Result<Rx, CodecError> {
        Ok(Rx {
            call,
            jb: JitterBuffer::new(),
            dec: VoiceDecoder::new()?,
            talk: TalkDetector::new(),
            faults: Faults::default(),
            seen: FaultState::default(),
        })
    }

    pub(crate) fn call(&self) -> CallId {
        self.call
    }

    pub(crate) fn set_faults(&mut self, f: Faults) {
        self.faults = f;
    }

    pub(crate) fn receive(&mut self, p: Packet, now: Instant) {
        if p.call != self.call {
            return;
        }
        let st = &mut self.seen;
        st.count += 1;
        if self
            .faults
            .drop_every
            .is_some_and(|n| st.count.is_multiple_of(n))
        {
            return;
        }
        if self.faults.reorder_pairs {
            match st.held.take() {
                None => {
                    st.held = Some(p);
                    return;
                }
                Some(first) => {
                    self.jb.push(p.seq, p.ts, p.payload, now);
                    self.jb.push(first.seq, first.ts, first.payload, now);
                    return;
                }
            }
        }
        self.jb.push(p.seq, p.ts, p.payload, now);
    }

    /// The next 20 ms to play, if any, and whether talking started or stopped.
    pub(crate) fn tick(&mut self, now: Instant) -> (Option<Vec<i16>>, Option<bool>) {
        let pcm = match self.jb.pop(now) {
            Pull::Frame(p) => self.dec.decode(Some(&p)).ok(),
            Pull::Fec(next) => self.dec.decode_fec(&next).ok(),
            Pull::Conceal => self.dec.decode(None).ok(),
            Pull::Idle => None,
        };
        let talk = self.talk.feed(pcm.as_deref().unwrap_or(&[]), now);
        (pcm, talk)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn oversize_datagram_is_dropped() {
        let mut sent = Vec::new();
        let mut send = |b: Vec<u8>| sent.push(b.len());
        assert!(!send_fitting(Some(100), vec![0; 120], &mut send));
        assert!(send_fitting(Some(100), vec![0; 80], &mut send));
        assert!(!send_fitting(None, vec![0; 80], &mut send), "datagrams off");
        assert_eq!(sent, vec![80]);
    }

    #[test]
    fn dtx_marker_sent_once_per_pause() {
        let mut tx = Tx::new(1).unwrap();
        let loud: Vec<i16> = (0..960)
            .map(|i| ((i as f64 * 0.06).sin() * 8000.0) as i16)
            .collect();
        let silent = vec![0i16; 960];
        let mut sent = Vec::new();
        for _ in 0..10 {
            sent.extend(tx.frame(&loud, true));
        }
        let speech = sent.len();
        assert_eq!(speech, 10);
        for _ in 0..30 {
            sent.extend(tx.frame(&silent, true));
        }
        let tiny = sent[speech..]
            .iter()
            .filter(|p| p.payload.len() <= 2)
            .count();
        assert_eq!(tiny, 1, "one silence marker");
        // ts counts every frame, sent or not; seq only what was sent.
        let last = sent.last().unwrap();
        assert_eq!(last.seq as usize, sent.len() - 1);
        assert!(last.ts >= 10 * 960);
        sent.extend(tx.frame(&loud, true));
        assert_eq!(sent.last().unwrap().ts, 40 * 960);
        // Not allowed to talk: nothing goes out, but time moves on.
        assert!(tx.frame(&loud, false).is_none());
        assert_eq!(tx.frame(&loud, true).unwrap().ts, 42 * 960);
    }
}
