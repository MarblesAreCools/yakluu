//! Video frames on the call link: one QUIC uni stream per encoded frame, a
//! small send window, and in-order delivery on the far side.

use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

use crate::proto::CallId;

/// Bytes before each frame's payload.
pub const HEADER_LEN: usize = 23;
/// Largest payload accepted for one frame.
pub const MAX_FRAME: usize = 4 << 20;
const VERSION: u8 = 1;
/// Frames of one kind allowed on the wire at once, on a link with no delay.
pub const WINDOW: usize = 3;
/// The most frames in flight, however slow the round trip.
pub const MAX_WINDOW: usize = 16;
/// The quickest frames come (60 fps), and the longest a peer may delay an ACK.
const FRAME_GAP: Duration = Duration::from_micros(16_667);
const ACK_DELAY: Duration = Duration::from_millis(25);

/// Frames in flight for a round trip of `rtt`: a frame stays in flight until
/// the peer acknowledges it, so a slow round trip needs room for more.
pub fn window_for(rtt: Duration) -> usize {
    let per = (rtt + ACK_DELAY)
        .as_micros()
        .div_ceil(FRAME_GAP.as_micros()) as usize;
    if rtt.is_zero() {
        return WINDOW;
    }
    (per + 1).clamp(WINDOW, MAX_WINDOW)
}
/// How long a gap may wait for the missing frame.
pub const GAP_WAIT: Duration = Duration::from_millis(100);
/// Keyframe requests at most this often.
pub const ASK_EVERY: Duration = Duration::from_millis(500);

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[serde(rename_all = "snake_case")]
pub enum VideoKind {
    Screen,
    Camera,
}

impl VideoKind {
    pub fn to_u8(self) -> u8 {
        match self {
            VideoKind::Screen => 0,
            VideoKind::Camera => 1,
        }
    }

    pub fn from_u8(b: u8) -> Option<Self> {
        match b {
            0 => Some(VideoKind::Screen),
            1 => Some(VideoKind::Camera),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FrameHeader {
    pub call: CallId,
    pub kind: VideoKind,
    pub key: bool,
    pub seq: u32,
    pub ts_us: u64,
}

pub fn encode_header(h: &FrameHeader) -> [u8; HEADER_LEN] {
    let mut b = [0u8; HEADER_LEN];
    b[0] = VERSION;
    b[1..9].copy_from_slice(&h.call.to_le_bytes());
    b[9] = h.kind.to_u8();
    b[10] = u8::from(h.key);
    b[11..15].copy_from_slice(&h.seq.to_le_bytes());
    b[15..23].copy_from_slice(&h.ts_us.to_le_bytes());
    b
}

pub fn decode_header(b: &[u8]) -> Option<FrameHeader> {
    if b.len() < HEADER_LEN || b[0] != VERSION || b[10] > 1 {
        return None;
    }
    Some(FrameHeader {
        call: u64::from_le_bytes(b[1..9].try_into().ok()?),
        kind: VideoKind::from_u8(b[9])?,
        key: b[10] == 1,
        seq: u32::from_le_bytes(b[11..15].try_into().ok()?),
        ts_us: u64::from_le_bytes(b[15..23].try_into().ok()?),
    })
}

/// A frame let onto the wire.
#[derive(Debug, PartialEq, Eq)]
pub struct Admit {
    pub token: u64,
    pub seq: u32,
    /// Older frames still in flight to cancel (a keyframe replaces them).
    pub reset: Vec<u64>,
}

/// One kind's frames in flight. A delta frame over the window is dropped, and
/// so is every delta after it until a keyframe: the far side couldn't decode them.
#[derive(Default)]
pub struct SendWindow {
    /// Token, and whether it's a keyframe.
    inflight: Vec<(u64, bool)>,
    next_token: u64,
    seq: u32,
    broken: bool,
}

impl SendWindow {
    /// `None`: drop this frame (the encoder should make a keyframe soon).
    pub fn admit(&mut self, key: bool) -> Option<Admit> {
        self.admit_within(key, WINDOW)
    }

    /// As `admit`, with room for `window` frames. A keyframe cancels older
    /// deltas but not older keyframes, which may be the only whole ones yet.
    pub fn admit_within(&mut self, key: bool, window: usize) -> Option<Admit> {
        let reset = if key {
            self.broken = false;
            let (keys, deltas) = std::mem::take(&mut self.inflight)
                .into_iter()
                .partition(|(_, k)| *k);
            self.inflight = keys;
            deltas.into_iter().map(|(t, _)| t).collect()
        } else {
            if self.broken || self.inflight.len() >= window {
                self.broken = true;
                return None;
            }
            Vec::new()
        };
        let token = self.next_token;
        self.next_token += 1;
        let seq = self.seq;
        self.seq = self.seq.wrapping_add(1);
        self.inflight.push((token, key));
        Some(Admit { token, seq, reset })
    }

    /// The frame `token` is fully sent (or was cancelled).
    pub fn done(&mut self, token: u64) {
        self.inflight.retain(|(t, _)| *t != token);
    }

    /// A frame was lost before the window saw it: deltas wait for a keyframe.
    pub fn break_chain(&mut self) {
        self.broken = true;
    }

    pub fn in_flight(&self) -> usize {
        self.inflight.len()
    }
}

pub type Frame = (FrameHeader, Vec<u8>);

/// Frames kept for a keyframe that may still come.
const KEEP_WAITING: usize = 240;

/// One kind's frames from the peer, handed on strictly in order.
#[derive(Default)]
pub struct Reorder {
    next: Option<u32>,
    waiting: BTreeMap<u32, Frame>,
    gap_since: Option<Instant>,
    need_key: bool,
    last_ask: Option<Instant>,
}

impl Reorder {
    pub fn push(&mut self, h: FrameHeader, data: Vec<u8>, now: Instant) -> Vec<Frame> {
        if self.next.is_some_and(|n| h.seq < n) {
            return Vec::new();
        }
        if h.key {
            self.waiting.retain(|s, _| *s > h.seq);
            self.need_key = false;
            self.next = Some(h.seq.wrapping_add(1));
            let mut out = vec![(h, data)];
            out.extend(self.drain());
            self.gap_since = (!self.waiting.is_empty()).then_some(now);
            return out;
        }
        match self.next {
            _ if self.need_key => {
                // The keyframe before it may still be on its way: they're big.
                self.waiting.insert(h.seq, (h, data));
                if self.waiting.len() > KEEP_WAITING {
                    self.waiting.pop_first();
                }
                Vec::new()
            }
            None => {
                // Nothing decodes before a keyframe, which may still be on
                // its way (frames race on their own streams).
                self.waiting.insert(h.seq, (h, data));
                self.gap_since.get_or_insert(now);
                Vec::new()
            }
            Some(n) if h.seq == n => {
                self.next = Some(n.wrapping_add(1));
                let mut out = vec![(h, data)];
                out.extend(self.drain());
                if self.waiting.is_empty() {
                    self.gap_since = None;
                }
                out
            }
            Some(_) => {
                self.waiting.insert(h.seq, (h, data));
                self.gap_since.get_or_insert(now);
                Vec::new()
            }
        }
    }

    fn drain(&mut self) -> Vec<Frame> {
        let mut out = Vec::new();
        while let Some(n) = self.next {
            let Some(f) = self.waiting.remove(&n) else {
                break;
            };
            self.next = Some(n.wrapping_add(1));
            out.push(f);
        }
        out
    }

    /// Called often: gives up on a gap that waited too long (skipping to a
    /// waiting keyframe if there is one), and says when to ask for a keyframe.
    pub fn tick(&mut self, now: Instant) -> (Vec<Frame>, bool) {
        let mut out = Vec::new();
        if self
            .gap_since
            .is_some_and(|t| now.duration_since(t) >= GAP_WAIT)
        {
            self.gap_since = None;
            let key = self
                .waiting
                .iter()
                .find(|(_, (h, _))| h.key)
                .map(|(s, _)| *s);
            match key {
                Some(s) => {
                    let (h, data) = self.waiting.remove(&s).expect("found above");
                    out = self.push(h, data, now);
                }
                None => self.need_key = true,
            }
        }
        let ask = self.need_key
            && self
                .last_ask
                .is_none_or(|t| now.duration_since(t) >= ASK_EVERY);
        if ask {
            self.last_ask = Some(now);
        }
        (out, ask)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::proto::Control;

    fn h(seq: u32, key: bool) -> FrameHeader {
        FrameHeader {
            call: 7,
            kind: VideoKind::Screen,
            key,
            seq,
            ts_us: u64::from(seq) * 16_667,
        }
    }

    fn seqs(v: &[Frame]) -> Vec<u32> {
        v.iter().map(|(h, _)| h.seq).collect()
    }

    #[test]
    fn header_round_trip() {
        let x = FrameHeader {
            call: u64::MAX - 3,
            kind: VideoKind::Camera,
            key: true,
            seq: 99,
            ts_us: 1 << 40,
        };
        let b = encode_header(&x);
        assert_eq!(b.len(), HEADER_LEN);
        assert_eq!(decode_header(&b), Some(x));
    }

    #[test]
    fn header_rejects_junk() {
        let good = encode_header(&h(1, false));
        assert_eq!(decode_header(&good[..HEADER_LEN - 1]), None);
        let mut bad = good;
        bad[0] = 9;
        assert_eq!(decode_header(&bad), None);
        let mut bad = good;
        bad[9] = 5;
        assert_eq!(decode_header(&bad), None);
        let mut bad = good;
        bad[10] = 2;
        assert_eq!(decode_header(&bad), None);
    }

    #[test]
    fn broken_chain_waits_for_a_key() {
        let mut w = SendWindow::default();
        assert!(w.admit(true).is_some());
        w.break_chain();
        assert!(w.admit(false).is_none());
        let a = w.admit(true).expect("keys always go");
        assert_eq!(a.seq, 1);
        assert!(w.admit(false).is_some());
    }

    #[test]
    fn window_drops_deltas_not_keys() {
        let mut w = SendWindow::default();
        let a = w.admit(true).unwrap();
        assert_eq!(a.seq, 0);
        assert!(w.admit(false).is_some());
        assert!(w.admit(false).is_some());
        assert_eq!(w.in_flight(), 3);
        assert_eq!(w.admit(false), None);
        // The chain is broken: later deltas wait for a keyframe even with room.
        w.done(a.token);
        assert_eq!(w.admit(false), None);
        let k = w.admit(true).unwrap();
        assert_eq!(k.seq, 3, "dropped frames take no sequence number");
        assert!(w.admit(false).is_some());
    }

    #[test]
    fn key_resets_older_deltas_not_keys() {
        let mut w = SendWindow::default();
        let a = w.admit(true).unwrap();
        let b = w.admit(false).unwrap();
        let k = w.admit(true).unwrap();
        // An older keyframe still on its way may be the only whole one yet.
        assert_eq!(k.reset, vec![b.token]);
        assert_eq!(w.in_flight(), 2);
        w.done(a.token);
        assert_eq!(w.in_flight(), 1);
    }

    #[test]
    fn window_grows_with_round_trip() {
        assert_eq!(window_for(Duration::ZERO), WINDOW);
        assert_eq!(window_for(Duration::from_millis(50)), 6);
        assert_eq!(window_for(Duration::from_millis(400)), MAX_WINDOW);
        let mut w = SendWindow::default();
        assert!(w.admit_within(true, 6).is_some());
        for _ in 0..5 {
            assert!(w.admit_within(false, 6).is_some());
        }
        assert_eq!(w.admit_within(false, 6), None);
    }

    #[test]
    fn in_order_delivery() {
        let t = Instant::now();
        let mut r = Reorder::default();
        assert_eq!(seqs(&r.push(h(0, true), vec![], t)), [0]);
        assert!(r.push(h(2, false), vec![], t).is_empty());
        assert_eq!(seqs(&r.push(h(1, false), vec![], t)), [1, 2]);
        // Old or repeated frames are ignored.
        assert!(r.push(h(1, false), vec![], t).is_empty());
        assert_eq!(r.tick(t + GAP_WAIT * 2), (vec![], false));
    }

    #[test]
    fn gap_waits_then_skips_to_key() {
        let t = Instant::now();
        let mut r = Reorder::default();
        r.push(h(0, true), vec![], t);
        assert!(r.push(h(2, false), vec![], t).is_empty());
        assert!(
            !r.push(h(3, true), vec![], t).is_empty(),
            "a keyframe skips the gap at once"
        );
        let mut r = Reorder::default();
        r.push(h(0, true), vec![], t);
        r.push(h(2, false), vec![], t);
        r.push(h(4, false), vec![], t);
        assert_eq!(r.tick(t + Duration::from_millis(50)), (vec![], false));
        // Gave up on 1: 2 and 4 can't be decoded, so ask for a keyframe.
        assert_eq!(r.tick(t + GAP_WAIT), (vec![], true));
        assert_eq!(
            r.tick(t + GAP_WAIT + Duration::from_millis(100)),
            (vec![], false)
        );
        assert_eq!(r.tick(t + GAP_WAIT + ASK_EVERY), (vec![], true));
    }

    #[test]
    fn a_late_key_still_counts() {
        let t = Instant::now();
        let mut r = Reorder::default();
        r.push(h(0, true), vec![], t);
        r.push(h(2, false), vec![], t);
        assert!(r.tick(t + GAP_WAIT).1);
        // Keyframes are big: on a slow line, frames after one overtake it.
        assert!(r.push(h(3, false), vec![], t + GAP_WAIT).is_empty());
        let t = t + GAP_WAIT * 2;
        assert_eq!(seqs(&r.push(h(1, true), vec![], t)), [1, 2, 3]);
        assert_eq!(seqs(&r.push(h(4, false), vec![], t)), [4]);
        assert_eq!(r.tick(t + ASK_EVERY * 3), (vec![], false));
    }

    #[test]
    fn waiting_for_a_key_takes_little_memory() {
        let t = Instant::now();
        let mut r = Reorder::default();
        for i in 1..5000 {
            r.push(h(i, false), vec![], t);
            r.tick(t + GAP_WAIT);
        }
        assert!(r.waiting.len() <= KEEP_WAITING, "{}", r.waiting.len());
        assert_eq!(seqs(&r.push(h(5000, true), vec![], t)), [5000]);
    }

    #[test]
    fn deltas_after_skip_wait_for_key() {
        let t = Instant::now();
        let mut r = Reorder::default();
        // Joining mid-stream: the keyframe may still be on its way.
        assert!(r.push(h(5, false), vec![], t).is_empty());
        assert!(!r.tick(t).1);
        assert!(r.tick(t + GAP_WAIT).1);
        assert!(r.push(h(6, false), vec![], t + GAP_WAIT).is_empty());
        assert_eq!(seqs(&r.push(h(7, true), vec![], t + GAP_WAIT)), [7]);
        assert_eq!(seqs(&r.push(h(8, false), vec![], t + GAP_WAIT)), [8]);
        assert!(!r.tick(t + ASK_EVERY * 3).1);
    }

    #[test]
    fn first_frames_may_beat_the_key() {
        let t = Instant::now();
        let mut r = Reorder::default();
        assert!(r.push(h(1, false), vec![], t).is_empty());
        assert!(r.push(h(2, false), vec![], t).is_empty());
        assert_eq!(seqs(&r.push(h(0, true), vec![], t)), [0, 1, 2]);
        assert_eq!(r.tick(t + GAP_WAIT * 2), (vec![], false));
    }

    #[test]
    fn control_video_round_trip() {
        for c in [
            Control::Video {
                call: 1,
                kind: VideoKind::Screen,
                codec: Some("avc1.64002A".into()),
            },
            Control::Video {
                call: 1,
                kind: VideoKind::Camera,
                codec: None,
            },
            Control::Keyframe {
                call: 2,
                kind: VideoKind::Camera,
            },
        ] {
            let j = serde_json::to_string(&c).unwrap();
            assert_eq!(serde_json::from_str::<Control>(&j).unwrap(), c);
        }
        let j = serde_json::to_string(&Control::Keyframe {
            call: 2,
            kind: VideoKind::Screen,
        })
        .unwrap();
        assert_eq!(j, r#"{"t":"keyframe","call":2,"kind":"screen"}"#);
    }
}
