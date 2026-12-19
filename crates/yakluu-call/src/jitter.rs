//! Smooths out late, reordered and lost audio packets before decoding.

use std::collections::BTreeMap;
use std::time::{Duration, Instant};

/// One Opus frame: 20 ms.
pub const FRAME: Duration = Duration::from_millis(20);
pub const MIN_TARGET: Duration = Duration::from_millis(40);
pub const MAX_TARGET: Duration = Duration::from_millis(200);
pub const START_TARGET: Duration = Duration::from_millis(60);
/// Above target + this, old frames are dropped to bring the delay back down.
const CATCH_UP: Duration = Duration::from_millis(60);
/// Guessed frames in a row before going quiet.
const MAX_CONCEAL: u32 = 3;
const SAMPLE_RATE: f64 = 48_000.0;
/// Opus packets this small carry no speech: the sender went silent (DTX).
const DTX_MAX: usize = 2;

/// What to play for the next 20 ms.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Pull {
    /// Decode this packet.
    Frame(Vec<u8>),
    /// The frame is lost but the next one is here: rebuild it from this
    /// (the next packet's) payload with in-band FEC.
    Fec(Vec<u8>),
    /// The frame is lost: let the decoder guess.
    Conceal,
    /// Nothing to play.
    Idle,
}

pub struct JitterBuffer {
    frames: BTreeMap<u64, Vec<u8>>,
    /// The next (unwrapped) sequence number to play.
    next: Option<u64>,
    /// Highest unwrapped sequence number seen, for unwrapping.
    highest: Option<u64>,
    playing: bool,
    conceals: u32,
    /// The last played packet was a DTX packet: silence, not loss, follows.
    silent: bool,
    /// Interarrival jitter estimate, in seconds (RFC 3550).
    jitter: f64,
    last_transit: Option<f64>,
    epoch: Option<Instant>,
}

impl Default for JitterBuffer {
    fn default() -> Self {
        Self::new()
    }
}

impl JitterBuffer {
    pub fn new() -> Self {
        JitterBuffer {
            frames: BTreeMap::new(),
            next: None,
            highest: None,
            playing: false,
            conceals: 0,
            silent: false,
            // 20 ms + 2 × 20 ms = the 60 ms start target.
            jitter: 0.020,
            last_transit: None,
            epoch: None,
        }
    }

    fn unwrap_seq(&self, seq: u16) -> u64 {
        let Some(r) = self.highest.or(self.next) else {
            return (1 << 32) + seq as u64;
        };
        let cand = (r & !0xFFFF) | seq as u64;
        [cand.wrapping_sub(1 << 16), cand, cand + (1 << 16)]
            .into_iter()
            .min_by_key(|c| c.abs_diff(r))
            .unwrap_or(cand)
    }

    pub fn push(&mut self, seq: u16, ts: u32, payload: Vec<u8>, arrival: Instant) {
        let s = self.unwrap_seq(seq);
        if self.next.is_some_and(|n| s < n) || self.frames.contains_key(&s) {
            return;
        }
        self.highest = Some(self.highest.map_or(s, |h| h.max(s)));
        let epoch = *self.epoch.get_or_insert(arrival);
        let transit =
            arrival.saturating_duration_since(epoch).as_secs_f64() - ts as f64 / SAMPLE_RATE;
        if let Some(prev) = self.last_transit {
            let d = (transit - prev).abs();
            self.jitter += (d - self.jitter) / 16.0;
        }
        self.last_transit = Some(transit);
        self.frames.insert(s, payload);
    }

    /// The delay the buffer aims for.
    pub fn target(&self) -> Duration {
        let t = FRAME.as_secs_f64() + 2.0 * self.jitter;
        Duration::from_secs_f64(t).clamp(MIN_TARGET, MAX_TARGET)
    }

    fn held(&self) -> Duration {
        FRAME * self.frames.len() as u32
    }

    /// Call once every 20 ms.
    pub fn pop(&mut self, _now: Instant) -> Pull {
        if !self.playing {
            if self.frames.is_empty() || self.held() < self.target() {
                return Pull::Idle;
            }
            self.playing = true;
            self.conceals = 0;
            let first = *self.frames.keys().next().expect("not empty");
            self.next = Some(self.next.map_or(first, |n| n.max(first)));
        }
        while self.held() > self.target() + CATCH_UP {
            self.frames.pop_first();
            if let Some(&first) = self.frames.keys().next() {
                self.next = Some(self.next.map_or(first, |n| n.max(first)));
            }
        }
        let next = self.next.expect("set when playing starts");
        if let Some(p) = self.frames.remove(&next) {
            self.next = Some(next + 1);
            self.conceals = 0;
            self.silent = p.len() <= DTX_MAX;
            return Pull::Frame(p);
        }
        if self.frames.is_empty() {
            if self.silent || self.conceals >= MAX_CONCEAL {
                self.playing = false;
                return Pull::Idle;
            }
            self.conceals += 1;
            return Pull::Conceal;
        }
        // A gap with later packets waiting: the frame is lost.
        self.next = Some(next + 1);
        if let Some(p) = self.frames.get(&(next + 1)) {
            return Pull::Fec(p.clone());
        }
        Pull::Conceal
    }
}

/// Whether the other person is talking, from what we play.
pub struct TalkDetector {
    talking: bool,
    last_loud: Option<Instant>,
}

/// RMS above this (of i16 full scale) is speech.
const TALK_RMS: f64 = 600.0;
const HANGOVER: Duration = Duration::from_millis(300);

impl Default for TalkDetector {
    fn default() -> Self {
        Self::new()
    }
}

impl TalkDetector {
    pub fn new() -> Self {
        TalkDetector {
            talking: false,
            last_loud: None,
        }
    }

    /// `Some` only when talking starts or stops.
    pub fn feed(&mut self, pcm: &[i16], now: Instant) -> Option<bool> {
        if rms(pcm) > TALK_RMS {
            self.last_loud = Some(now);
        }
        let talking = self
            .last_loud
            .is_some_and(|t| now.saturating_duration_since(t) < HANGOVER);
        (talking != self.talking).then(|| {
            self.talking = talking;
            talking
        })
    }
}

pub fn rms(pcm: &[i16]) -> f64 {
    if pcm.is_empty() {
        return 0.0;
    }
    (pcm.iter().map(|&v| (v as f64).powi(2)).sum::<f64>() / pcm.len() as f64).sqrt()
}

/// Most frames played on one wake-up; after a longer stall the rest are skipped.
pub const PACER_MAX_BURST: u32 = 5;

/// Counts playout frames against a fixed start time, so a timer that wakes late
/// (Windows' default timer is about 15.6 ms) still plays 50 frames a second.
pub struct Pacer {
    start: Instant,
    done: u64,
}

impl Pacer {
    pub fn new(start: Instant) -> Self {
        Pacer { start, done: 0 }
    }

    /// How many frames to play now.
    pub fn due(&mut self, now: Instant) -> u32 {
        let want =
            (now.saturating_duration_since(self.start).as_micros() / FRAME.as_micros()) as u64;
        let n = want.saturating_sub(self.done);
        self.done = want.max(self.done);
        n.min(u64::from(PACER_MAX_BURST)) as u32
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const F: u32 = 960;

    fn pay(seq: u16) -> Vec<u8> {
        vec![(seq % 251) as u8 + 3; 10]
    }

    fn at(t0: Instant, ms: u64) -> Instant {
        t0 + Duration::from_millis(ms)
    }

    /// Pushes `seqs` (ts = seq * 960) all arriving at t0 + 20 ms × seq.
    fn feed(jb: &mut JitterBuffer, t0: Instant, seqs: &[u16]) {
        for &s in seqs {
            jb.push(s, s as u32 * F, pay(s), at(t0, s as u64 * 20));
        }
    }

    fn drain(jb: &mut JitterBuffer, t0: Instant, n: usize) -> Vec<Pull> {
        (0..n)
            .map(|i| jb.pop(at(t0, 1000 + i as u64 * 20)))
            .collect()
    }

    #[test]
    fn in_order_plays_after_prebuffer() {
        let t0 = Instant::now();
        let mut jb = JitterBuffer::new();
        jb.push(0, 0, pay(0), t0);
        assert_eq!(jb.pop(t0), Pull::Idle, "waits for 60 ms of audio");
        jb.push(1, F, pay(1), at(t0, 20));
        jb.push(2, 2 * F, pay(2), at(t0, 40));
        assert_eq!(jb.pop(at(t0, 40)), Pull::Frame(pay(0)));
        assert_eq!(jb.pop(at(t0, 60)), Pull::Frame(pay(1)));
        assert_eq!(jb.pop(at(t0, 80)), Pull::Frame(pay(2)));
    }

    #[test]
    fn reordered_packets_play_in_order() {
        let t0 = Instant::now();
        let mut jb = JitterBuffer::new();
        // Packets arrive in real time, a few swapped; playback pulls every 20 ms.
        feed(&mut jb, t0, &[0, 2, 1]);
        let mut got = vec![jb.pop(at(t0, 60))];
        feed(&mut jb, t0, &[3]);
        got.push(jb.pop(at(t0, 80)));
        feed(&mut jb, t0, &[5, 4]);
        got.extend((0..4).map(|i| jb.pop(at(t0, 100 + i * 20))));
        let want: Vec<Pull> = (0..6).map(|s| Pull::Frame(pay(s))).collect();
        assert_eq!(got, want);
    }

    #[test]
    fn single_loss_uses_fec_from_next() {
        let t0 = Instant::now();
        let mut jb = JitterBuffer::new();
        feed(&mut jb, t0, &[0, 1, 2, 4, 5]);
        assert_eq!(
            drain(&mut jb, t0, 6),
            vec![
                Pull::Frame(pay(0)),
                Pull::Frame(pay(1)),
                Pull::Frame(pay(2)),
                Pull::Fec(pay(4)),
                Pull::Frame(pay(4)),
                Pull::Frame(pay(5)),
            ]
        );
    }

    #[test]
    fn burst_loss_conceals_three_then_idles() {
        let t0 = Instant::now();
        let mut jb = JitterBuffer::new();
        feed(&mut jb, t0, &[0, 1, 2]);
        let got = drain(&mut jb, t0, 8);
        assert_eq!(
            &got[..3],
            &[
                Pull::Frame(pay(0)),
                Pull::Frame(pay(1)),
                Pull::Frame(pay(2))
            ]
        );
        assert_eq!(&got[3..6], &[Pull::Conceal, Pull::Conceal, Pull::Conceal]);
        assert_eq!(&got[6..], &[Pull::Idle, Pull::Idle]);
    }

    #[test]
    fn dtx_gap_is_not_loss() {
        let t0 = Instant::now();
        let mut jb = JitterBuffer::new();
        feed(&mut jb, t0, &[0, 1, 2]);
        // Silence starts: a tiny DTX packet, then nothing for a second.
        jb.push(3, 3 * F, vec![0xF8], at(t0, 60));
        let mut got = drain(&mut jb, t0, 50);
        // Speech again, consecutive seq, ts one second later.
        for (i, s) in (4u16..7).enumerate() {
            let ts = (3 + 50 + i as u32) * F;
            jb.push(s, ts, pay(s), at(t0, 1060 + i as u64 * 20));
        }
        got.extend((0..3).map(|i| jb.pop(at(t0, 1120 + i * 20))));
        assert!(!got.contains(&Pull::Conceal), "{got:?}");
        assert!(got.contains(&Pull::Frame(pay(6))), "{got:?}");
    }

    #[test]
    fn late_packet_is_dropped() {
        let t0 = Instant::now();
        let mut jb = JitterBuffer::new();
        feed(&mut jb, t0, &[0, 1, 2]);
        drain(&mut jb, t0, 3);
        jb.push(1, F, pay(1), at(t0, 200));
        assert_ne!(jb.pop(at(t0, 220)), Pull::Frame(pay(1)));
    }

    #[test]
    fn seq_wraps() {
        let t0 = Instant::now();
        let mut jb = JitterBuffer::new();
        let seqs = [65533u16, 65534, 65535, 0, 1, 2];
        let mut got = Vec::new();
        for (i, &s) in seqs.iter().enumerate() {
            jb.push(s, i as u32 * F, pay(s), at(t0, i as u64 * 20));
            if i >= 2 {
                got.push(jb.pop(at(t0, i as u64 * 20)));
            }
        }
        got.extend((0..2).map(|i| jb.pop(at(t0, 120 + i * 20))));
        let want: Vec<Pull> = seqs.iter().map(|&s| Pull::Frame(pay(s))).collect();
        assert_eq!(got, want);
    }

    #[test]
    fn target_grows_with_jitter_and_clamps() {
        let t0 = Instant::now();
        let mut jb = JitterBuffer::new();
        for s in 0..200u16 {
            let base = 100 + s as u64 * 20;
            let ms = if s % 2 == 0 { base + 80 } else { base - 80 };
            jb.push(s, s as u32 * F, pay(s), at(t0, ms));
            let _ = jb.pop(at(t0, ms));
        }
        assert!(jb.target() <= MAX_TARGET);
        assert!(jb.target() > START_TARGET, "{:?}", jb.target());

        let mut jb = JitterBuffer::new();
        for s in 0..200u16 {
            jb.push(s, s as u32 * F, pay(s), at(t0, s as u64 * 20));
            let _ = jb.pop(at(t0, s as u64 * 20));
        }
        assert_eq!(jb.target(), MIN_TARGET);
    }

    #[test]
    fn overfull_buffer_catches_up() {
        let t0 = Instant::now();
        let mut jb = JitterBuffer::new();
        // A second of audio arrives at once (the link stalled, then flushed).
        for s in 0..50u16 {
            jb.push(s, s as u32 * F, pay(s), at(t0, 20));
        }
        let first = jb.pop(at(t0, 40));
        let Pull::Frame(p) = first else {
            panic!("{first:?}")
        };
        assert!(p[0] as u16 >= 40, "should skip ahead, played {}", p[0] - 3);
        let left = (0..60)
            .filter(|i| matches!(jb.pop(at(t0, 60 + i * 20)), Pull::Frame(_)))
            .count();
        assert!(left <= 10, "{left}");
    }

    #[test]
    fn talk_detector_hangover() {
        let t0 = Instant::now();
        let loud = vec![3000i16; 960];
        let quiet = vec![10i16; 960];
        let mut td = TalkDetector::new();
        assert_eq!(td.feed(&quiet, t0), None);
        assert_eq!(td.feed(&loud, t0), Some(true));
        assert_eq!(td.feed(&loud, at(t0, 20)), None);
        assert_eq!(td.feed(&quiet, at(t0, 300)), None);
        assert_eq!(td.feed(&quiet, at(t0, 340)), Some(false));
    }

    #[test]
    fn pacer_keeps_50_frames_a_second_when_woken_late() {
        // Windows' default timer wakes a 20 ms sleep after about 31 ms.
        let t0 = Instant::now();
        let mut p = Pacer::new(t0);
        let mut played = 0;
        let mut t = t0;
        while t < t0 + Duration::from_secs(1) {
            t += Duration::from_millis(31);
            played += p.due(t);
        }
        assert!((49..=52).contains(&played), "{played}");
    }

    #[test]
    fn pacer_skips_a_long_stall_instead_of_bursting() {
        let t0 = Instant::now();
        let mut p = Pacer::new(t0);
        assert_eq!(p.due(t0 + Duration::from_secs(2)), PACER_MAX_BURST);
        assert_eq!(p.due(t0 + Duration::from_millis(2020)), 1);
    }
}
