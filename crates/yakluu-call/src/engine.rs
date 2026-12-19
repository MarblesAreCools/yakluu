//! The call engine: one call at a time with one paired peer.
//!
//! Each call has its own connection on `yakluu/call/1`, opened by the caller,
//! with one bidirectional stream for control frames for the call's lifetime.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use iroh::endpoint::{Connection, SendStream};
use iroh::EndpointAddr;
use serde::Serialize;
use tokio::sync::{mpsc, oneshot};
use tokio::task::AbortHandle;
use yakluu_net::{path_of, NetError, Node, PathKind};

use crate::audio::{send_fitting, Faults, Rx, Tx};
use crate::jitter::{Pacer, FRAME};
use crate::proto::{
    decode_packet, encode_packet, read_control, write_control, CallId, Control, CALL_ALPN,
};
use crate::video::{
    decode_header, encode_header, window_for, FrameHeader, Reorder, SendWindow, VideoKind,
    HEADER_LEN, MAX_FRAME,
};

pub const RING_TIMEOUT: Duration = Duration::from_secs(30);
pub const RECONNECT_WINDOW: Duration = Duration::from_secs(15);
/// The callee gives up on a silent caller a little after the caller would.
const CALLEE_GRACE: Duration = Duration::from_secs(5);
/// How long the first frame of a new connection may take.
const FIRST_FRAME: Duration = Duration::from_secs(10);
/// How often the lower key redials while reconnecting.
const REDIAL: Duration = Duration::from_secs(1);
/// Longest wait for a last frame (End, Decline, Busy) to reach the peer.
const LAST_WORD: Duration = Duration::from_secs(1);
/// How often playout looks for a call to start while none is on.
const IDLE_POLL: Duration = Duration::from_millis(200);
const PATH_POLL: Duration = Duration::from_secs(2);
/// How often a gap in the peer's video is checked on.
const VIDEO_TICK: Duration = Duration::from_millis(50);
/// Longest codec string taken from the peer.
const MAX_CODEC: usize = 64;
const CLOSE_OK: u32 = 0;
const GLARE: &[u8] = b"glare";

pub type Key = [u8; 32];

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Phase {
    Idle,
    Outgoing,
    Incoming,
    Active,
    Reconnecting,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct CallView {
    pub phase: Phase,
    pub peer: Option<Key>,
    /// Unix ms when the call was answered.
    pub started_at: Option<i64>,
    pub muted: bool,
    pub deafened: bool,
    pub peer_muted: bool,
    pub peer_deafened: bool,
    pub peer_talking: bool,
    pub path: PathKind,
    /// We're sending this kind of video.
    pub screen: bool,
    pub camera: bool,
    /// The peer is sending this kind of video, in this codec.
    pub peer_screen: Option<String>,
    pub peer_camera: Option<String>,
}

/// What became of a video frame handed to `push_video`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Sent {
    Sent,
    /// The link is behind: make a keyframe soon.
    Dropped,
    /// Reconnecting: not sent, and not the link's fault; send a keyframe
    /// once frames go again.
    Paused,
    /// No call, or this kind isn't on: stop sending.
    Off,
}

/// How a call ended, from this side.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    Completed {
        secs: u64,
    },
    Lost {
        secs: u64,
    },
    /// Rang here and nobody answered.
    Missed,
    /// Rang here and we declined.
    Refused,
    /// We called; nobody answered in time.
    NoAnswer,
    /// We called; they declined.
    Declined,
    /// We called and hung up before they answered.
    Cancelled,
    /// We called; they're in a call with someone else.
    Busy,
}

#[derive(Clone, Debug, PartialEq)]
pub enum CallEvent {
    Changed(CallView),
    Ended {
        peer: Key,
        outcome: Outcome,
    },
    /// The peer lost frames: send a keyframe of this kind.
    KeyframeWanted {
        kind: VideoKind,
    },
}

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum CallError {
    #[error("You're already in a call.")]
    AlreadyInCall,
    #[error("They're offline.")]
    Offline,
    #[error("They need to update YaKluu.")]
    NeedsUpdate,
    #[error("There's no call.")]
    NoCall,
}

type Sender = Arc<tokio::sync::Mutex<SendStream>>;

#[derive(Clone)]
struct Link {
    conn: Connection,
    send: Sender,
}

struct St {
    phase: Phase,
    peer: Option<Key>,
    call: Option<CallId>,
    started_at: Option<i64>,
    started: Option<Instant>,
    muted: bool,
    deafened: bool,
    muted_before_deafen: bool,
    peer_muted: bool,
    peer_deafened: bool,
    peer_talking: bool,
    path: PathKind,
    /// Codecs of the video we send, and of what the peer sends.
    screen: Option<String>,
    camera: Option<String>,
    peer_screen: Option<String>,
    peer_camera: Option<String>,
    link: Option<Link>,
    /// A Ring the peer sent during glare, before taking our call instead.
    ignore_ring: Option<CallId>,
    /// Bumped whenever the call or its link changes, so stale tasks stand down.
    gen: u64,
}

impl St {
    fn new() -> Self {
        St {
            phase: Phase::Idle,
            peer: None,
            call: None,
            started_at: None,
            started: None,
            muted: false,
            deafened: false,
            muted_before_deafen: false,
            peer_muted: false,
            peer_deafened: false,
            peer_talking: false,
            path: PathKind::Unknown,
            screen: None,
            camera: None,
            peer_screen: None,
            peer_camera: None,
            link: None,
            ignore_ring: None,
            gen: 0,
        }
    }

    fn view(&self) -> CallView {
        CallView {
            phase: self.phase,
            peer: self.peer,
            started_at: self.started_at,
            muted: self.muted,
            deafened: self.deafened,
            peer_muted: self.peer_muted,
            peer_deafened: self.peer_deafened,
            peer_talking: self.peer_talking,
            path: self.path,
            screen: self.screen.is_some(),
            camera: self.camera.is_some(),
            peer_screen: self.peer_screen.clone(),
            peer_camera: self.peer_camera.clone(),
        }
    }

    fn ours(&mut self, kind: VideoKind) -> &mut Option<String> {
        match kind {
            VideoKind::Screen => &mut self.screen,
            VideoKind::Camera => &mut self.camera,
        }
    }

    fn theirs(&mut self, kind: VideoKind) -> &mut Option<String> {
        match kind {
            VideoKind::Screen => &mut self.peer_screen,
            VideoKind::Camera => &mut self.peer_camera,
        }
    }

    /// Our video, as announcements for the peer.
    fn video_announcements(&self, call: CallId) -> Vec<Control> {
        [
            (VideoKind::Screen, &self.screen),
            (VideoKind::Camera, &self.camera),
        ]
        .into_iter()
        .map(|(kind, codec)| Control::Video {
            call,
            kind,
            codec: codec.clone(),
        })
        .collect()
    }

    fn secs(&self) -> u64 {
        self.started.map_or(0, |t| t.elapsed().as_secs())
    }

    /// A fresh call with `peer`; everything from an older call is forgotten.
    fn begin(&mut self, phase: Phase, peer: Key, call: CallId) {
        let gen = self.gen + 1;
        *self = St::new();
        self.gen = gen;
        self.phase = phase;
        self.peer = Some(peer);
        self.call = Some(call);
    }

    fn answered(&mut self) {
        self.phase = Phase::Active;
        self.started = Some(Instant::now());
        self.started_at = Some(unix_ms());
    }
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

fn unix_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as i64)
}

pub(crate) struct Shared {
    node: Node,
    me: Key,
    events: mpsc::UnboundedSender<CallEvent>,
    st: Mutex<St>,
    hints: Mutex<HashMap<Key, EndpointAddr>>,
    /// Ring timeout and reconnect window.
    timeouts: Mutex<(Duration, Duration)>,
    tasks: Mutex<Vec<AbortHandle>>,
    rt: tokio::runtime::Handle,
    tx: Mutex<Option<Tx>>,
    rx: Mutex<Option<Rx>>,
    playback: Mutex<Option<Playback>>,
    /// `None`: open mic. `Some(down)`: push-to-talk, key held or not.
    ptt: Mutex<Option<bool>>,
    faults: Mutex<Faults>,
    vtx: Mutex<VideoTx>,
    vrx: Mutex<VideoRx>,
    video_out: Mutex<Option<VideoOut>>,
    /// Test hook: the frame with this sequence number is never sent.
    drop_video_seq: Mutex<Option<u32>>,
    /// Test hook: each frame waits this long before going on the wire.
    video_delay: Mutex<Duration>,
}

type Playback = Arc<dyn Fn(Vec<i16>) + Send + Sync>;
type VideoOut = Arc<dyn Fn(VideoKind, bool, u64, Vec<u8>) + Send + Sync>;

/// The round trip on the connection's chosen path (zero if not known yet).
fn rtt_of(conn: &Connection) -> Duration {
    conn.paths()
        .iter()
        .find(|p| p.is_selected())
        .map_or(Duration::ZERO, |p| p.rtt())
}

fn ix(kind: VideoKind) -> usize {
    kind.to_u8() as usize
}

/// Our video frames on their way, for one call.
#[derive(Default)]
struct VideoTx {
    call: Option<CallId>,
    win: [SendWindow; 2],
    /// Frames in flight, by kind and token: send to cancel one.
    cancel: HashMap<(usize, u64), oneshot::Sender<()>>,
}

/// The peer's video frames being put in order, for one call.
#[derive(Default)]
struct VideoRx {
    call: Option<CallId>,
    re: [Reorder; 2],
}

fn deliver(out: &Option<VideoOut>, frames: Vec<crate::video::Frame>) {
    if let Some(out) = out {
        for (h, data) in frames {
            out(h.kind, h.key, h.ts_us, data);
        }
    }
}

/// Sends one frame on its own stream. In flight until the peer has it all,
/// or until it's cancelled (then reset, so no half frame reaches the peer).
async fn send_frame(
    conn: Connection,
    h: FrameHeader,
    data: Vec<u8>,
    delay: Duration,
    mut cancel: oneshot::Receiver<()>,
) {
    let opened = async {
        if !delay.is_zero() {
            tokio::time::sleep(delay).await;
        }
        conn.open_uni().await.ok()
    };
    let mut send = tokio::select! {
        s = opened => match s { Some(s) => s, None => return },
        _ = &mut cancel => return,
    };
    let cancelled = {
        let write = async {
            send.write_all(&encode_header(&h)).await.ok()?;
            send.write_all(&data).await.ok()?;
            send.finish().ok()?;
            send.stopped().await.ok()?;
            Some(())
        };
        tokio::pin!(write);
        tokio::select! {
            _ = &mut write => false,
            _ = &mut cancel => true,
        }
    };
    if cancelled {
        let _ = send.reset(0u32.into());
    }
}

/// Runs calls in the background. Cheap to clone.
#[derive(Clone)]
pub struct Calls {
    pub(crate) s: Arc<Shared>,
}

impl Calls {
    /// Answers `yakluu/call/1` for peers `allow` accepts. The node must speak
    /// `CALL_ALPN` and have a main accept loop running.
    pub fn start(
        node: Node,
        allow: impl Fn(&Key) -> bool + Send + Sync + 'static,
    ) -> (Calls, mpsc::UnboundedReceiver<CallEvent>) {
        let (events, rx) = mpsc::unbounded_channel();
        let incoming = node.route(CALL_ALPN, allow);
        let s = Arc::new(Shared {
            me: node.public_key(),
            node,
            events,
            st: Mutex::new(St::new()),
            hints: Mutex::new(HashMap::new()),
            timeouts: Mutex::new((RING_TIMEOUT, RECONNECT_WINDOW)),
            tasks: Mutex::new(Vec::new()),
            rt: tokio::runtime::Handle::current(),
            tx: Mutex::new(None),
            rx: Mutex::new(None),
            playback: Mutex::new(None),
            ptt: Mutex::new(None),
            faults: Mutex::new(Faults::default()),
            vtx: Mutex::new(VideoTx::default()),
            vrx: Mutex::new(VideoRx::default()),
            video_out: Mutex::new(None),
            drop_video_seq: Mutex::new(None),
            video_delay: Mutex::new(Duration::ZERO),
        });
        s.spawn(s.clone().incoming_loop(incoming));
        s.spawn(s.clone().path_loop());
        s.spawn(s.clone().playout_loop());
        (Calls { s }, rx)
    }

    /// Sends what the mic heard: whole 20 ms frames (a partial one at the end
    /// is dropped). Nothing goes out unless a call is on and we may talk.
    pub fn push_mic(&self, pcm: &[i16]) {
        let s = &self.s;
        let (call, allowed, conn) = {
            let st = s.lock();
            let (Phase::Active, Some(call), Some(link)) = (st.phase, st.call, st.link.as_ref())
            else {
                return;
            };
            let ptt = *lock(&s.ptt);
            let allowed = !st.muted && !st.deafened && ptt != Some(false);
            (call, allowed, link.conn.clone())
        };
        let mut tx = lock(&s.tx);
        if tx.as_ref().is_none_or(|t| t.call() != call) {
            *tx = Tx::new(call).ok();
        }
        let Some(tx) = tx.as_mut() else { return };
        for frame in pcm.chunks_exact(yakluu_voice::FRAME_SAMPLES) {
            if let Some(p) = tx.frame(frame, allowed) {
                send_fitting(conn.max_datagram_size(), encode_packet(&p), &mut |b| {
                    let _ = conn.send_datagram(b.into());
                });
            }
        }
    }

    /// `None` for open mic; `Some(down)` for push-to-talk.
    pub fn set_ptt(&self, ptt: Option<bool>) {
        *lock(&self.s.ptt) = ptt;
    }

    /// Where what we hear goes, one 20 ms frame at a time.
    pub fn set_playback(&self, out: Box<dyn Fn(Vec<i16>) + Send + Sync>) {
        *lock(&self.s.playback) = Some(Arc::from(out));
    }

    /// Starts (`codec` set) or stops (`None`) sending one kind of video.
    pub fn set_video(&self, kind: VideoKind, codec: Option<String>) -> Result<(), CallError> {
        let s = &self.s;
        let mut st = s.lock();
        let (Phase::Active | Phase::Reconnecting, Some(call)) = (st.phase, st.call) else {
            return Err(CallError::NoCall);
        };
        *st.ours(kind) = codec.clone();
        s.emit(&st);
        if let (Phase::Active, Some(link)) = (st.phase, st.link.clone()) {
            s.send_all(link, vec![Control::Video { call, kind, codec }]);
        }
        Ok(())
    }

    /// Sends one encoded frame of a kind that's on. `ts_us` is the frame's
    /// capture time; the peer gets it back with the frame.
    pub fn push_video(&self, kind: VideoKind, key: bool, ts_us: u64, data: Vec<u8>) -> Sent {
        let s = &self.s;
        let (call, conn) = {
            let st = s.lock();
            let on = match kind {
                VideoKind::Screen => st.screen.is_some(),
                VideoKind::Camera => st.camera.is_some(),
            };
            match (st.phase, st.call, on) {
                (Phase::Active | Phase::Reconnecting, Some(call), true) => {
                    let conn = st
                        .link
                        .as_ref()
                        .filter(|_| st.phase == Phase::Active)
                        .map(|l| l.conn.clone());
                    (call, conn)
                }
                _ => return Sent::Off,
            }
        };
        let mut vtx = lock(&s.vtx);
        if vtx.call != Some(call) {
            *vtx = VideoTx {
                call: Some(call),
                ..VideoTx::default()
            };
        }
        let i = ix(kind);
        let Some(conn) = conn else {
            vtx.win[i].break_chain();
            return Sent::Paused;
        };
        if data.len() > MAX_FRAME {
            vtx.win[i].break_chain();
            return Sent::Dropped;
        }
        let window = window_for(rtt_of(&conn));
        let Some(admit) = vtx.win[i].admit_within(key, window) else {
            return Sent::Dropped;
        };
        for t in admit.reset {
            if let Some(c) = vtx.cancel.remove(&(i, t)) {
                let _ = c.send(());
            }
        }
        let token = admit.token;
        if *lock(&s.drop_video_seq) == Some(admit.seq) {
            vtx.win[i].done(token);
            return Sent::Sent;
        }
        let (cancel, cancelled) = oneshot::channel();
        vtx.cancel.insert((i, token), cancel);
        drop(vtx);
        let h = FrameHeader {
            call,
            kind,
            key,
            seq: admit.seq,
            ts_us,
        };
        let s2 = s.clone();
        let delay = *lock(&s.video_delay);
        s.spawn(async move {
            send_frame(conn, h, data, delay, cancelled).await;
            let mut vtx = lock(&s2.vtx);
            if vtx.call == Some(call) {
                vtx.win[i].done(token);
                vtx.cancel.remove(&(i, token));
            }
        });
        Sent::Sent
    }

    /// Where the peer's video goes, one whole frame at a time, in order.
    pub fn set_video_out(&self, out: Box<dyn Fn(VideoKind, bool, u64, Vec<u8>) + Send + Sync>) {
        *lock(&self.s.video_out) = Some(Arc::from(out));
    }

    /// The frame with sequence number `seq` is never sent.
    #[cfg(feature = "test-hooks")]
    pub fn drop_video_seq_for_tests(&self, seq: Option<u32>) {
        *lock(&self.s.drop_video_seq) = seq;
    }

    /// Every frame waits `d` before it goes on the wire, as on a slow uplink.
    #[cfg(feature = "test-hooks")]
    pub fn delay_video_for_tests(&self, d: Duration) {
        *lock(&self.s.video_delay) = d;
    }

    /// Sends a stream as a broken peer might: with a screen keyframe header
    /// numbered `seq` if given, then `payload`.
    #[cfg(feature = "test-hooks")]
    pub async fn send_raw_video_for_tests(&self, seq: Option<u32>, payload: Vec<u8>) {
        let (call, conn) = {
            let st = self.s.lock();
            match (st.call, st.link.as_ref()) {
                (Some(c), Some(l)) => (c, l.conn.clone()),
                _ => return,
            }
        };
        let _ = tokio::time::timeout(Duration::from_secs(5), async {
            let mut send = conn.open_uni().await.ok()?;
            if let Some(seq) = seq {
                let h = FrameHeader {
                    call,
                    kind: VideoKind::Screen,
                    key: true,
                    seq,
                    ts_us: 0,
                };
                send.write_all(&encode_header(&h)).await.ok()?;
            }
            send.write_all(&payload).await.ok()?;
            send.finish().ok()?;
            send.stopped().await.ok()
        })
        .await;
    }

    /// Drops every `drop_every`th packet and swaps pairs, before the jitter buffer.
    #[cfg(feature = "test-hooks")]
    pub fn set_faults_for_tests(&self, drop_every: Option<u32>, reorder_pairs: bool) {
        let f = Faults {
            drop_every,
            reorder_pairs,
        };
        *lock(&self.s.faults) = f;
        if let Some(rx) = lock(&self.s.rx).as_mut() {
            rx.set_faults(f);
        }
    }

    pub fn view(&self) -> CallView {
        self.s.lock().view()
    }

    /// Rings `peer`. Returns once it rings there, or why it can't.
    pub async fn call(&self, peer: Key) -> Result<(), CallError> {
        let s = &self.s;
        let call: CallId = rand::random();
        let gen = {
            let mut st = s.lock();
            if st.phase != Phase::Idle {
                return Err(CallError::AlreadyInCall);
            }
            st.begin(Phase::Outgoing, peer, call);
            s.emit(&st);
            st.gen
        };
        let hint = s.hints.lock().expect("hints").get(&peer).cloned();
        let opened = async {
            let conn = s
                .node
                .connect_alpn(peer, hint, CALL_ALPN)
                .await
                .map_err(|e| match e {
                    NetError::NoProtocol => CallError::NeedsUpdate,
                    _ => CallError::Offline,
                })?;
            let (mut send, recv) = conn.open_bi().await.map_err(|_| CallError::Offline)?;
            write_control(&mut send, &Control::Ring { call })
                .await
                .map_err(|_| CallError::Offline)?;
            Ok::<_, CallError>((conn, send, recv))
        }
        .await;
        let (conn, send, recv) = match opened {
            Ok(o) => o,
            Err(e) => {
                let mut st = s.lock();
                if st.gen == gen {
                    st.begin(Phase::Idle, peer, call);
                    st.peer = None;
                    st.call = None;
                    s.emit(&st);
                    return Err(e);
                }
                // Glare: their call took over while ours was connecting.
                return Ok(());
            }
        };
        let link = Link {
            conn,
            send: Arc::new(tokio::sync::Mutex::new(send)),
        };
        {
            let mut st = s.lock();
            if st.gen != gen {
                link.conn.close(CLOSE_OK.into(), GLARE);
                return Ok(());
            }
            st.link = Some(link.clone());
            st.path = path_of(&link.conn);
        }
        s.start_link(gen, link, recv);
        let ring = s.timeouts.lock().expect("timeouts").0;
        let s2 = s.clone();
        s.spawn(async move {
            tokio::time::sleep(ring).await;
            s2.end_with(gen, Some(Control::End { call }), Outcome::NoAnswer);
        });
        Ok(())
    }

    pub fn accept(&self) -> Result<(), CallError> {
        let s = &self.s;
        let mut st = s.lock();
        if st.phase != Phase::Incoming {
            return Err(CallError::NoCall);
        }
        let call = st.call.expect("a ringing call has an id");
        st.answered();
        // Stops the ring timer.
        st.gen += 1;
        s.emit(&st);
        if let Some(link) = st.link.clone() {
            let (muted, deafened) = (st.muted, st.deafened);
            s.send_all(
                link,
                vec![
                    Control::Accept {
                        call,
                        dropped: None,
                    },
                    Control::State {
                        call,
                        muted,
                        deafened,
                    },
                ],
            );
        }
        Ok(())
    }

    pub fn decline(&self) {
        let (gen, call) = {
            let st = self.s.lock();
            if st.phase != Phase::Incoming {
                return;
            }
            (st.gen, st.call.unwrap_or_default())
        };
        self.s
            .end_with(gen, Some(Control::Decline { call }), Outcome::Refused);
    }

    /// Hangs up: cancels a call we're making, declines one ringing here, or
    /// ends the one we're in.
    pub fn leave(&self) {
        let (phase, gen, call, secs) = {
            let st = self.s.lock();
            (st.phase, st.gen, st.call.unwrap_or_default(), st.secs())
        };
        let end = Some(Control::End { call });
        match phase {
            Phase::Idle => {}
            Phase::Incoming => self.decline(),
            Phase::Outgoing => self.s.end_with(gen, end, Outcome::Cancelled),
            Phase::Active | Phase::Reconnecting => {
                self.s.end_with(gen, end, Outcome::Completed { secs })
            }
        }
    }

    pub fn set_muted(&self, on: bool) {
        let mut st = self.s.lock();
        if st.phase == Phase::Idle || st.muted == on {
            return;
        }
        st.muted = on;
        self.s.state_changed(&st);
    }

    /// Deafening also mutes; un-deafening puts mute back as it was.
    pub fn set_deafened(&self, on: bool) {
        let mut st = self.s.lock();
        if st.phase == Phase::Idle || st.deafened == on {
            return;
        }
        if on {
            st.muted_before_deafen = st.muted;
            st.muted = true;
        } else {
            st.muted = st.muted_before_deafen;
        }
        st.deafened = on;
        if on {
            st.peer_talking = false;
        }
        self.s.state_changed(&st);
    }

    /// Ends any call (telling the peer, for at most a second) and stops.
    /// Returns who the call was with and how it ended here, so the caller can
    /// keep its line (the event loop may not run again before the app exits).
    pub async fn shutdown(&self) -> Option<(Key, Outcome)> {
        let s = &self.s;
        let (last, ended) = {
            let st = s.lock();
            let call = st.call.unwrap_or_default();
            let ended = st.peer.and_then(|peer| {
                let outcome = match st.phase {
                    Phase::Idle => return None,
                    Phase::Incoming => Outcome::Refused,
                    Phase::Outgoing => Outcome::Cancelled,
                    Phase::Active | Phase::Reconnecting => Outcome::Completed { secs: st.secs() },
                };
                Some((peer, outcome))
            });
            let last = match (st.phase, st.link.clone()) {
                (Phase::Incoming, Some(l)) => Some((l, Control::Decline { call })),
                (Phase::Idle, _) | (_, None) => None,
                (_, Some(l)) => Some((l, Control::End { call })),
            };
            (last, ended)
        };
        if let Some((link, msg)) = last {
            last_word(link, msg).await;
        }
        s.abort_all();
        ended
    }

    pub fn set_timeouts_for_tests(&self, ring: Duration, reconnect: Duration) {
        *self.s.timeouts.lock().expect("timeouts") = (ring, reconnect);
    }

    pub fn set_addr_hint_for_tests(&self, peer: Key, addr: EndpointAddr) {
        self.s.hints.lock().expect("hints").insert(peer, addr);
    }

    /// Drops the call's link without a word, as if the network broke.
    #[cfg(feature = "test-hooks")]
    pub fn cut_for_tests(&self) {
        if let Some(l) = self.s.lock().link.clone() {
            l.conn.close(9u32.into(), b"cut");
        }
    }

    /// Forgets everything as if the app crashed; the link stays open.
    #[cfg(feature = "test-hooks")]
    pub fn abandon_for_tests(&self) {
        self.s.abort_all();
        let mut st = self.s.lock();
        if let Some(l) = st.link.take() {
            std::mem::forget(l);
        }
        *st = St::new();
    }
}

/// Sends a last frame and waits (briefly) for the peer to close.
async fn last_word(link: Link, msg: Control) {
    let _ = tokio::time::timeout(LAST_WORD, async {
        {
            let mut send = link.send.lock().await;
            let _ = write_control(&mut *send, &msg).await;
            let _ = send.finish();
        }
        link.conn.closed().await;
    })
    .await;
    link.conn.close(CLOSE_OK.into(), b"ended");
}

impl Shared {
    fn lock(&self) -> std::sync::MutexGuard<'_, St> {
        self.st.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn spawn<F>(&self, fut: F)
    where
        F: std::future::Future<Output = ()> + Send + 'static,
    {
        let h = self.rt.spawn(fut);
        let mut tasks = self.tasks.lock().expect("tasks");
        tasks.retain(|t| !t.is_finished());
        tasks.push(h.abort_handle());
    }

    fn abort_all(&self) {
        for t in self.tasks.lock().expect("tasks").drain(..) {
            t.abort();
        }
    }

    fn emit(&self, st: &St) {
        let _ = self.events.send(CallEvent::Changed(st.view()));
    }

    /// Our mute/deafen changed: show it, and tell the peer during a call.
    fn state_changed(&self, st: &St) {
        self.emit(st);
        if let (Phase::Active, Some(link), Some(call)) = (st.phase, st.link.clone(), st.call) {
            let msg = Control::State {
                call,
                muted: st.muted,
                deafened: st.deafened,
            };
            self.send_all(link, vec![msg]);
        }
    }

    fn send_all(&self, link: Link, msgs: Vec<Control>) {
        self.spawn(async move {
            let mut send = link.send.lock().await;
            for m in msgs {
                if write_control(&mut *send, &m).await.is_err() {
                    break;
                }
            }
        });
    }

    /// Ends call generation `gen` (if it's still current) with `outcome`,
    /// after telling the peer `last` if there's a link.
    fn end_with(self: &Arc<Self>, gen: u64, last: Option<Control>, outcome: Outcome) {
        let mut st = self.lock();
        if st.gen != gen || st.phase == Phase::Idle {
            return;
        }
        let peer = st.peer.expect("a call has a peer");
        let link = st.link.take();
        let next = st.gen + 1;
        *st = St::new();
        st.gen = next;
        self.emit(&st);
        let _ = self.events.send(CallEvent::Ended { peer, outcome });
        drop(st);
        if let Some(link) = link {
            match last {
                Some(msg) => self.spawn(last_word(link, msg)),
                None => link.conn.close(CLOSE_OK.into(), b"ended"),
            }
        }
    }

    async fn incoming_loop(self: Arc<Self>, mut rx: mpsc::UnboundedReceiver<(Key, Connection)>) {
        while let Some((peer, conn)) = rx.recv().await {
            self.spawn(self.clone().answer(peer, conn));
        }
    }

    /// A peer opened a call connection: read its first frame and act on it.
    async fn answer(self: Arc<Self>, peer: Key, conn: Connection) {
        let first = tokio::time::timeout(FIRST_FRAME, async {
            let (send, mut recv) = conn.accept_bi().await.ok()?;
            let first = read_control(&mut recv).await.ok()??;
            Some((send, recv, first))
        })
        .await;
        let Ok(Some((send, recv, first))) = first else {
            conn.close(CLOSE_OK.into(), b"no ring");
            return;
        };
        let link = Link {
            conn,
            send: Arc::new(tokio::sync::Mutex::new(send)),
        };
        match first {
            Control::Ring { call } => self.on_ring(peer, call, link, recv),
            Control::Resume { call } => self.on_resume(peer, call, link, recv),
            _ => link.conn.close(CLOSE_OK.into(), b"unexpected"),
        }
    }

    fn on_ring(
        self: &Arc<Self>,
        peer: Key,
        call: CallId,
        link: Link,
        recv: iroh::endpoint::RecvStream,
    ) {
        let mut st = self.lock();
        let same_peer = st.peer == Some(peer);
        if same_peer && st.ignore_ring == Some(call) {
            // Their side of a glare, arriving after they took our call.
            link.conn.close(CLOSE_OK.into(), GLARE);
            return;
        }
        match st.phase {
            Phase::Outgoing if same_peer => {
                // Glare: we're calling each other. The lower key's call wins.
                if self.me < peer {
                    link.conn.close(CLOSE_OK.into(), GLARE);
                    return;
                }
                if let Some(ours) = st.link.take() {
                    ours.conn.close(CLOSE_OK.into(), GLARE);
                }
                let dropped = st.call;
                st.begin(Phase::Incoming, peer, call);
                st.answered();
                st.link = Some(link.clone());
                st.path = path_of(&link.conn);
                let gen = st.gen;
                self.emit(&st);
                self.send_all(
                    link.clone(),
                    vec![
                        Control::Accept { call, dropped },
                        Control::State {
                            call,
                            muted: false,
                            deafened: false,
                        },
                    ],
                );
                drop(st);
                self.start_link(gen, link, recv);
            }
            Phase::Idle => self.ring_here(st, peer, call, link, recv),
            // The same peer rings again: their old call is gone. Ring afresh.
            _ if same_peer => {
                if let Some(old) = st.link.take() {
                    old.conn.close(CLOSE_OK.into(), b"replaced");
                }
                // A call that was on still gets its line.
                if matches!(st.phase, Phase::Active | Phase::Reconnecting) {
                    let secs = st.secs();
                    let _ = self.events.send(CallEvent::Ended {
                        peer,
                        outcome: Outcome::Lost { secs },
                    });
                }
                self.ring_here(st, peer, call, link, recv)
            }
            _ => {
                drop(st);
                self.spawn(last_word(link, Control::Busy { call }));
            }
        }
    }

    fn ring_here(
        self: &Arc<Self>,
        mut st: std::sync::MutexGuard<'_, St>,
        peer: Key,
        call: CallId,
        link: Link,
        recv: iroh::endpoint::RecvStream,
    ) {
        st.begin(Phase::Incoming, peer, call);
        st.link = Some(link.clone());
        st.path = path_of(&link.conn);
        let gen = st.gen;
        self.emit(&st);
        drop(st);
        self.start_link(gen, link, recv);
        let wait = self.timeouts.lock().expect("timeouts").0 + CALLEE_GRACE;
        let s = self.clone();
        self.spawn(async move {
            tokio::time::sleep(wait).await;
            s.end_with(gen, None, Outcome::Missed);
        });
    }

    fn on_resume(
        self: &Arc<Self>,
        peer: Key,
        call: CallId,
        link: Link,
        recv: iroh::endpoint::RecvStream,
    ) {
        let mut st = self.lock();
        let ours = st.peer == Some(peer)
            && st.call == Some(call)
            && matches!(st.phase, Phase::Active | Phase::Reconnecting);
        if !ours {
            drop(st);
            self.spawn(last_word(link, Control::End { call }));
            return;
        }
        self.relink(&mut st, call, link, recv);
    }

    /// The call is back on `link`.
    fn relink(
        self: &Arc<Self>,
        st: &mut St,
        call: CallId,
        link: Link,
        recv: iroh::endpoint::RecvStream,
    ) {
        if let Some(old) = st.link.take() {
            old.conn.close(CLOSE_OK.into(), b"replaced");
        }
        st.gen += 1;
        st.phase = Phase::Active;
        st.link = Some(link.clone());
        st.path = path_of(&link.conn);
        let gen = st.gen;
        self.emit(st);
        let mut msgs = vec![Control::State {
            call,
            muted: st.muted,
            deafened: st.deafened,
        }];
        msgs.extend(st.video_announcements(call));
        self.send_all(link.clone(), msgs);
        self.start_link(gen, link, recv);
    }

    fn start_link(self: &Arc<Self>, gen: u64, link: Link, recv: iroh::endpoint::RecvStream) {
        self.spawn(self.clone().datagram_loop(link.conn.clone()));
        self.spawn(self.clone().video_loop(link.conn.clone()));
        self.spawn(self.clone().video_tick(link.clone()));
        self.spawn(self.clone().read_loop(gen, link, recv));
    }

    /// Video from the peer: one frame per stream, read concurrently.
    async fn video_loop(self: Arc<Self>, conn: Connection) {
        while let Ok(mut recv) = conn.accept_uni().await {
            let s = self.clone();
            self.spawn(async move {
                // Reading stops at the limit; dropping the stream stops the peer.
                let Ok(mut b) = recv.read_to_end(HEADER_LEN + MAX_FRAME).await else {
                    return;
                };
                let Some(h) = decode_header(&b) else { return };
                let data = b.split_off(HEADER_LEN);
                s.on_frame(h, data);
            });
        }
    }

    fn on_frame(&self, h: FrameHeader, data: Vec<u8>) {
        {
            let st = self.lock();
            let on = matches!(st.phase, Phase::Active | Phase::Reconnecting);
            if !on || st.call != Some(h.call) {
                return;
            }
        }
        let out = lock(&self.video_out).clone();
        // Delivered under the lock, so frames read at once still go in order.
        let mut vrx = lock(&self.vrx);
        if vrx.call != Some(h.call) {
            *vrx = VideoRx {
                call: Some(h.call),
                ..VideoRx::default()
            };
        }
        let frames = vrx.re[ix(h.kind)].push(h, data, Instant::now());
        deliver(&out, frames);
    }

    /// While `link` is the call's: gives up on old gaps in the peer's video
    /// and asks for keyframes.
    async fn video_tick(self: Arc<Self>, link: Link) {
        loop {
            tokio::time::sleep(VIDEO_TICK).await;
            let call = {
                let st = self.lock();
                let current = st
                    .link
                    .as_ref()
                    .is_some_and(|l| l.conn.stable_id() == link.conn.stable_id());
                if !current {
                    return;
                }
                match (st.phase, st.call) {
                    (Phase::Active, Some(call)) => call,
                    _ => continue,
                }
            };
            let out = lock(&self.video_out).clone();
            let mut asks = Vec::new();
            {
                let mut vrx = lock(&self.vrx);
                if vrx.call != Some(call) {
                    continue;
                }
                for kind in [VideoKind::Screen, VideoKind::Camera] {
                    let (frames, ask) = vrx.re[ix(kind)].tick(Instant::now());
                    deliver(&out, frames);
                    if ask {
                        asks.push(Control::Keyframe { call, kind });
                    }
                }
            }
            if !asks.is_empty() {
                self.send_all(link.clone(), asks);
            }
        }
    }

    /// Audio from the peer into the jitter buffer.
    async fn datagram_loop(self: Arc<Self>, conn: Connection) {
        while let Ok(b) = conn.read_datagram().await {
            let Some(p) = decode_packet(&b) else { continue };
            if self.lock().call != Some(p.call) {
                continue;
            }
            let mut rx = lock(&self.rx);
            if rx.as_ref().is_none_or(|r| r.call() != p.call) {
                *rx = Rx::new(p.call).ok();
                if let Some(r) = rx.as_mut() {
                    r.set_faults(*lock(&self.faults));
                }
            }
            if let Some(r) = rx.as_mut() {
                r.receive(p, Instant::now());
            }
        }
    }

    /// Every 20 ms during a call: the next frame to play. Paced from a fixed
    /// start, so late wake-ups play the frames they missed.
    async fn playout_loop(self: Arc<Self>) {
        let mut tick = tokio::time::interval(FRAME);
        tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        let mut pacer = Pacer::new(Instant::now());
        loop {
            // No call on: look again in a moment instead of every 20 ms.
            if self.lock().phase != Phase::Active {
                tokio::time::sleep(IDLE_POLL).await;
                pacer = Pacer::new(Instant::now());
                continue;
            }
            tick.tick().await;
            for _ in 0..pacer.due(Instant::now()) {
                self.play_one();
            }
        }
    }

    fn play_one(&self) {
        let (call, deafened) = {
            let st = self.lock();
            match (st.phase, st.call) {
                (Phase::Active, Some(call)) => (call, st.deafened),
                _ => return,
            }
        };
        let (pcm, talk) = {
            let mut rx = lock(&self.rx);
            match rx.as_mut() {
                Some(r) if r.call() == call => r.tick(Instant::now()),
                _ => return,
            }
        };
        if let Some(t) = talk {
            let mut st = self.lock();
            if st.call == Some(call) && st.peer_talking != (t && !deafened) {
                st.peer_talking = t && !deafened;
                self.emit(&st);
            }
        }
        let out = lock(&self.playback).clone();
        if let (Some(pcm), Some(out), false) = (pcm, out, deafened) {
            out(pcm);
        }
    }

    /// Reads the peer's control frames until the link ends.
    async fn read_loop(
        self: Arc<Self>,
        gen: u64,
        link: Link,
        mut recv: iroh::endpoint::RecvStream,
    ) {
        while let Ok(Some(msg)) = read_control(&mut recv).await {
            self.on_control(&link, msg);
        }
        // Let a close frame that raced the stream end arrive first.
        let reason = tokio::time::timeout(Duration::from_millis(200), link.conn.closed())
            .await
            .ok();
        self.link_lost(&link, gen, reason);
    }

    fn on_control(self: &Arc<Self>, link: &Link, msg: Control) {
        let mut st = self.lock();
        if !st
            .link
            .as_ref()
            .is_some_and(|l| l.conn.stable_id() == link.conn.stable_id())
        {
            return;
        }
        let gen = st.gen;
        let secs = st.secs();
        match (st.phase, msg) {
            (Phase::Outgoing, Control::Accept { dropped, .. }) => {
                st.ignore_ring = dropped;
                st.answered();
                // Stops the ring timer, as accept() does on the other side.
                st.gen += 1;
                self.state_changed(&st);
            }
            (Phase::Outgoing, Control::Decline { .. }) => {
                drop(st);
                self.end_with(gen, None, Outcome::Declined);
            }
            (Phase::Outgoing, Control::Busy { .. }) => {
                drop(st);
                self.end_with(gen, None, Outcome::Busy);
            }
            (Phase::Incoming, Control::End { .. }) => {
                drop(st);
                self.end_with(gen, None, Outcome::Missed);
            }
            (Phase::Active | Phase::Reconnecting, Control::End { .. }) => {
                drop(st);
                self.end_with(gen, None, Outcome::Completed { secs });
            }
            (
                Phase::Active,
                Control::State {
                    muted, deafened, ..
                },
            ) => {
                st.peer_muted = muted;
                st.peer_deafened = deafened;
                self.emit(&st);
            }
            (Phase::Active, Control::Video { kind, codec, .. }) => {
                *st.theirs(kind) = codec.filter(|c| c.len() <= MAX_CODEC);
                self.emit(&st);
            }
            (Phase::Active, Control::Keyframe { kind, .. }) => {
                let _ = self.events.send(CallEvent::KeyframeWanted { kind });
            }
            _ => {}
        }
    }

    /// The control stream of `link` ended without a goodbye.
    fn link_lost(
        self: &Arc<Self>,
        link: &Link,
        gen: u64,
        reason: Option<iroh::endpoint::ConnectionError>,
    ) {
        let mut st = self.lock();
        let current = st
            .link
            .as_ref()
            .is_some_and(|l| l.conn.stable_id() == link.conn.stable_id());
        if !current {
            return;
        }
        let gen = st.gen.max(gen);
        let glare = reason
            .as_ref()
            .is_some_and(|r| format!("{r:?}").contains("glare"));
        match st.phase {
            // They're about to ring us instead (glare): keep waiting.
            Phase::Outgoing if glare => {
                st.link = None;
            }
            Phase::Outgoing => {
                drop(st);
                self.end_with(gen, None, Outcome::NoAnswer);
            }
            Phase::Incoming => {
                drop(st);
                self.end_with(gen, None, Outcome::Missed);
            }
            Phase::Active => {
                st.link = None;
                st.phase = Phase::Reconnecting;
                st.peer_talking = false;
                st.gen += 1;
                let gen = st.gen;
                self.emit(&st);
                let peer = st.peer.expect("a call has a peer");
                let call = st.call.expect("a call has an id");
                let secs = st.secs();
                drop(st);
                let window = self.timeouts.lock().expect("timeouts").1;
                let s = self.clone();
                self.spawn(async move {
                    tokio::time::sleep(window).await;
                    let secs = s.lock().secs().max(secs);
                    s.end_with(gen, None, Outcome::Lost { secs });
                });
                if self.me < peer {
                    self.spawn(self.clone().redial(gen, peer, call));
                }
            }
            Phase::Reconnecting | Phase::Idle => {}
        }
    }

    /// While reconnecting, the lower key calls back every second.
    async fn redial(self: Arc<Self>, gen: u64, peer: Key, call: CallId) {
        loop {
            {
                let st = self.lock();
                if st.gen != gen || st.phase != Phase::Reconnecting {
                    return;
                }
            }
            let hint = self.hints.lock().expect("hints").get(&peer).cloned();
            let tried = async {
                let conn = self.node.connect_alpn(peer, hint, CALL_ALPN).await.ok()?;
                let (mut send, recv) = conn.open_bi().await.ok()?;
                write_control(&mut send, &Control::Resume { call })
                    .await
                    .ok()?;
                Some((conn, send, recv))
            };
            if let Ok(Some((conn, send, recv))) = tokio::time::timeout(REDIAL * 3, tried).await {
                let link = Link {
                    conn,
                    send: Arc::new(tokio::sync::Mutex::new(send)),
                };
                let mut st = self.lock();
                if st.gen != gen || st.phase != Phase::Reconnecting {
                    link.conn.close(CLOSE_OK.into(), b"late");
                    return;
                }
                self.relink(&mut st, call, link, recv);
                return;
            }
            tokio::time::sleep(REDIAL).await;
        }
    }

    /// Keeps the Direct/Relay badge current during a call.
    async fn path_loop(self: Arc<Self>) {
        loop {
            tokio::time::sleep(PATH_POLL).await;
            let mut st = self.lock();
            if let Some(link) = &st.link {
                let path = path_of(&link.conn);
                if path != st.path {
                    st.path = path;
                    self.emit(&st);
                }
            }
        }
    }
}
