//! A paired phone's side of `yakluu/remote/1`: pairs with its computer, keeps a
//! connection to it (reconnecting on its own), runs requests and passes on the
//! computer's UI events. Builds natively (tests) and for the browser (wasm).

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex};

#[cfg(not(target_arch = "wasm32"))]
use iroh::endpoint::RelayMode;
use iroh::endpoint::{presets, Connection, ConnectionError};
use iroh::{Endpoint, EndpointAddr, PublicKey, SecretKey};
use n0_future::time::{sleep, timeout, Duration, SystemTime};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use tokio::sync::{mpsc, oneshot, watch};
use yakluu_remote::{
    read_frame, write_frame, Frame, PairingCode, PairingError, PROTOCOL_VERSION, REMOTE_ALPN,
};

#[cfg(target_arch = "wasm32")]
mod wasm;

/// Waits between reconnect attempts: 1 s, doubling, at most 15 s.
pub const BACKOFF_MIN: Duration = Duration::from_secs(1);
pub const BACKOFF_MAX: Duration = Duration::from_secs(15);
const CONNECT_TIMEOUT: Duration = Duration::from_secs(20);
const REQUEST_TIMEOUT: Duration = Duration::from_secs(30);

pub const LOST: &str = "Lost the connection to your computer. Try again in a moment.";
pub const OFFLINE: &str = "Your computer is offline. Sending is paused until it's back.";
const TIMED_OUT: &str = "Your computer didn't answer. Try again.";
const UNREACHABLE: &str =
    "Couldn't reach your computer. Make sure YaKluu is open on it, then try again.";
const NOT_PAIRED: &str =
    "This phone isn't paired with your computer anymore. On your computer, open Settings → Phones → Pair a phone.";

/// What a phone keeps to reconnect: its own key and its computer's.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Creds {
    /// This phone's secret key, hex.
    pub secret: String,
    /// The computer's public key, hex.
    pub computer: String,
    /// The computer's Web Push key (base64url), for subscribing.
    pub vapid_public: String,
}

#[derive(Serialize, Clone, Debug, PartialEq)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum ConnState {
    /// First attempt since starting.
    Connecting,
    Online,
    /// Unreachable since then (Unix ms); retrying.
    Offline {
        since_ms: i64,
    },
    /// The computer answered but can't serve this phone yet (it needs an update,
    /// or had a passing problem). Still paired; retrying.
    Waiting {
        reason: String,
    },
    /// The computer said no (unpaired, removed). No more retries.
    Refused {
        reason: String,
    },
}

/// Which network the phone's endpoint uses.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Net {
    /// Relays and address lookup (the real thing; relay-only in browsers).
    Internet,
    /// Localhost only, no relays; tests pass the computer's address.
    LocalOnlyForTests,
    /// Only this relay server (a URL), no address lookup; the computer's
    /// address must name the same relay.
    Relay(String),
}

pub async fn bind(secret: [u8; 32], net: Net) -> Result<Endpoint, String> {
    let builder = match net {
        Net::Internet => Endpoint::builder(presets::N0),
        Net::Relay(url) => {
            let url: iroh::RelayUrl = url.parse().map_err(|_| format!("Not a relay URL: {url}"))?;
            Endpoint::builder(presets::Minimal)
                .relay_mode(iroh::endpoint::RelayMode::Custom(url.into()))
                .clear_address_lookup()
        }
        #[cfg(not(target_arch = "wasm32"))]
        Net::LocalOnlyForTests => Endpoint::builder(presets::Minimal)
            .relay_mode(RelayMode::Disabled)
            .clear_address_lookup()
            .bind_addr("127.0.0.1:0")
            .map_err(|e| e.to_string())?,
        #[cfg(target_arch = "wasm32")]
        Net::LocalOnlyForTests => return Err("Local-only mode needs sockets.".into()),
    };
    builder
        .secret_key(SecretKey::from_bytes(&secret))
        .bind()
        .await
        .map_err(|e| e.to_string())
}

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

pub(crate) fn key32(hex_str: &str) -> Result<[u8; 32], String> {
    hex::decode(hex_str)
        .ok()
        .and_then(|b| b.try_into().ok())
        .ok_or_else(|| "The saved pairing is damaged. Pair this phone again.".to_string())
}

type Pending = HashMap<u32, oneshot::Sender<Result<Value, String>>>;

struct Shared {
    creds: Mutex<Creds>,
    state: watch::Sender<ConnState>,
    outbox: Mutex<Option<mpsc::UnboundedSender<Frame>>>,
    pending: Mutex<Pending>,
    next_id: AtomicU32,
    events: mpsc::UnboundedSender<Value>,
    closed: AtomicBool,
}

impl Shared {
    fn fail_pending(&self) {
        let drained: Vec<_> = self.pending.lock().expect("pending").drain().collect();
        for (_, tx) in drained {
            let _ = tx.send(Err(LOST.to_string()));
        }
    }
}

pub struct Client {
    shared: Arc<Shared>,
    endpoint: Endpoint,
    events: Mutex<Option<mpsc::UnboundedReceiver<Value>>>,
}

enum Ended {
    /// Never got in (unreachable) or dropped after being online.
    Lost {
        was_online: bool,
    },
    Refused(String),
    /// Turned away for now, still paired.
    Held(String),
}

impl Client {
    /// Pairs with the computer in `code` and stays connected. Err is the
    /// reason to show the person.
    pub async fn pair(
        endpoint: Endpoint,
        code: &str,
        device_name: &str,
        addr_hint: Option<EndpointAddr>,
    ) -> Result<Client, String> {
        let code = PairingCode::parse(code).map_err(|e| match e {
            PairingError::Mistyped => {
                "That code has a typo. Copy it again from your computer.".to_string()
            }
            _ => "That isn't a YaKluu pairing code. On your computer, open Settings → Phones → Pair a phone.".to_string(),
        })?;
        let creds = Creds {
            secret: hex::encode(endpoint.secret_key().to_bytes()),
            computer: hex::encode(code.computer),
            vapid_public: String::new(),
        };
        let pair = Some((code.secret, device_name.to_string()));
        let client = Client::start(endpoint, creds, pair, addr_hint)?;
        let mut state = client.state();
        loop {
            let now = state.borrow_and_update().clone();
            match now {
                ConnState::Online => return Ok(client),
                // Pairing doesn't wait: the person sees why and can try again.
                ConnState::Refused { reason } | ConnState::Waiting { reason } => {
                    client.close().await;
                    return Err(reason);
                }
                ConnState::Offline { .. } => {
                    client.close().await;
                    return Err(UNREACHABLE.into());
                }
                ConnState::Connecting => {}
            }
            if state.changed().await.is_err() {
                return Err(UNREACHABLE.into());
            }
        }
    }

    /// Connects (and keeps reconnecting) as an already-paired phone.
    pub fn connect(
        endpoint: Endpoint,
        creds: Creds,
        addr_hint: Option<EndpointAddr>,
    ) -> Result<Client, String> {
        Client::start(endpoint, creds, None, addr_hint)
    }

    fn start(
        endpoint: Endpoint,
        creds: Creds,
        pair: Option<([u8; 16], String)>,
        addr_hint: Option<EndpointAddr>,
    ) -> Result<Client, String> {
        let computer =
            PublicKey::from_bytes(&key32(&creds.computer)?).map_err(|e| e.to_string())?;
        let (events_tx, events_rx) = mpsc::unbounded_channel();
        let shared = Arc::new(Shared {
            creds: Mutex::new(creds),
            state: watch::channel(ConnState::Connecting).0,
            outbox: Mutex::new(None),
            pending: Mutex::new(HashMap::new()),
            next_id: AtomicU32::new(1),
            events: events_tx,
            closed: AtomicBool::new(false),
        });
        n0_future::task::spawn(run(
            shared.clone(),
            endpoint.clone(),
            computer,
            addr_hint,
            pair,
        ));
        Ok(Client {
            shared,
            endpoint,
            events: Mutex::new(Some(events_rx)),
        })
    }

    /// What to save for reconnecting (the Web Push key arrives on connecting).
    pub fn creds(&self) -> Creds {
        self.shared.creds.lock().expect("creds").clone()
    }

    pub fn state(&self) -> watch::Receiver<ConnState> {
        self.shared.state.subscribe()
    }

    /// The computer's UI events, in order. Can be taken once.
    pub fn take_events(&self) -> Option<mpsc::UnboundedReceiver<Value>> {
        self.events.lock().expect("events").take()
    }

    /// Runs `cmd` on the computer. Fails at once while offline, and with
    /// [`LOST`] if the connection drops before the answer.
    pub async fn request(&self, cmd: &str, args: Value) -> Result<Value, String> {
        let id = self.shared.next_id.fetch_add(1, Ordering::Relaxed);
        let (tx, rx) = oneshot::channel();
        {
            let outbox = self.shared.outbox.lock().expect("outbox");
            let Some(out) = outbox.as_ref() else {
                return Err(OFFLINE.into());
            };
            self.shared.pending.lock().expect("pending").insert(id, tx);
            let frame = Frame::Request {
                id,
                cmd: cmd.into(),
                args,
            };
            if out.send(frame).is_err() {
                self.shared.pending.lock().expect("pending").remove(&id);
                return Err(OFFLINE.into());
            }
        }
        match timeout(REQUEST_TIMEOUT, rx).await {
            Ok(Ok(result)) => result,
            Ok(Err(_)) => Err(LOST.into()),
            Err(_) => {
                self.shared.pending.lock().expect("pending").remove(&id);
                Err(TIMED_OUT.into())
            }
        }
    }

    /// Hangs up for good.
    pub async fn close(&self) {
        self.shared.closed.store(true, Ordering::Relaxed);
        self.endpoint.close().await;
    }
}

/// The computer hung up on purpose: not paired, or this phone was removed.
fn refusal(err: &ConnectionError) -> Option<String> {
    match err {
        ConnectionError::ApplicationClosed(close) => {
            let reason = String::from_utf8_lossy(&close.reason);
            (reason == "not paired" || reason == "removed").then(|| NOT_PAIRED.to_string())
        }
        _ => None,
    }
}

async fn run(
    shared: Arc<Shared>,
    endpoint: Endpoint,
    computer: PublicKey,
    addr_hint: Option<EndpointAddr>,
    mut pair: Option<([u8; 16], String)>,
) {
    let mut backoff = BACKOFF_MIN;
    while !shared.closed.load(Ordering::Relaxed) {
        let ended = session(
            &shared,
            &endpoint,
            computer,
            addr_hint.clone(),
            pair.as_ref(),
        )
        .await;
        *shared.outbox.lock().expect("outbox") = None;
        shared.fail_pending();
        match ended {
            Ended::Refused(reason) => {
                shared.state.send_replace(ConnState::Refused { reason });
                return;
            }
            Ended::Held(reason) => {
                shared.state.send_replace(ConnState::Waiting { reason });
            }
            Ended::Lost { was_online } => {
                if was_online {
                    backoff = BACKOFF_MIN;
                    pair = None;
                }
                let offline = matches!(*shared.state.borrow(), ConnState::Offline { .. });
                if !offline {
                    shared
                        .state
                        .send_replace(ConnState::Offline { since_ms: now_ms() });
                }
            }
        }
        if shared.closed.load(Ordering::Relaxed) {
            return;
        }
        sleep(backoff).await;
        backoff = (backoff * 2).min(BACKOFF_MAX);
    }
}

async fn session(
    shared: &Shared,
    endpoint: &Endpoint,
    computer: PublicKey,
    addr_hint: Option<EndpointAddr>,
    pair: Option<&([u8; 16], String)>,
) -> Ended {
    let lost = Ended::Lost { was_online: false };
    let addr = addr_hint.unwrap_or_else(|| EndpointAddr::new(computer));
    let conn: Connection = match timeout(CONNECT_TIMEOUT, endpoint.connect(addr, REMOTE_ALPN)).await
    {
        Ok(Ok(c)) => c,
        _ => return lost,
    };
    let Ok((mut send, mut recv)) = conn.open_bi().await else {
        return conn
            .close_reason()
            .and_then(|e| refusal(&e))
            .map_or(lost, Ended::Refused);
    };
    let hello = Frame::Hello {
        version: PROTOCOL_VERSION,
    };
    if write_frame(&mut send, &hello).await.is_err() {
        return lost;
    }
    if let Some((secret, name)) = pair {
        let frame = Frame::Pair {
            secret: *secret,
            name: name.clone(),
        };
        if write_frame(&mut send, &frame).await.is_err() {
            return lost;
        }
    }
    match timeout(CONNECT_TIMEOUT, read_frame(&mut recv)).await {
        Ok(Ok(Frame::Welcome { vapid_public })) => {
            shared.creds.lock().expect("creds").vapid_public = vapid_public;
        }
        Ok(Ok(Frame::Denied {
            reason,
            keep: false,
        })) => return Ended::Refused(reason),
        Ok(Ok(Frame::Denied { reason, keep: true })) => return Ended::Held(reason),
        _ => {
            // Refused at the door closes the connection with a reason.
            let closed = timeout(Duration::from_secs(2), conn.closed()).await;
            return closed
                .ok()
                .and_then(|e| refusal(&e))
                .map_or(lost, Ended::Refused);
        }
    }

    let (tx, mut outbox) = mpsc::unbounded_channel::<Frame>();
    *shared.outbox.lock().expect("outbox") = Some(tx);
    shared.state.send_replace(ConnState::Online);

    let writer = async {
        while let Some(frame) = outbox.recv().await {
            if write_frame(&mut send, &frame).await.is_err() {
                break;
            }
        }
    };
    let reader = async {
        loop {
            match read_frame(&mut recv).await {
                Ok(Frame::Response { id, ok, err }) => {
                    let waiting = shared.pending.lock().expect("pending").remove(&id);
                    if let Some(tx) = waiting {
                        let result = match err {
                            Some(e) => Err(e),
                            None => Ok(ok.unwrap_or(Value::Null)),
                        };
                        let _ = tx.send(result);
                    }
                }
                Ok(Frame::Event(v)) => {
                    let _ = shared.events.send(v);
                }
                Ok(_) => {}
                Err(_) => break,
            }
        }
    };
    tokio::select! {
        _ = writer => {}
        _ = reader => {}
    }
    match conn.close_reason().as_ref().and_then(refusal) {
        Some(reason) => Ended::Refused(reason),
        None => Ended::Lost { was_online: true },
    }
}

/// A short name for a computer's key that people can compare by eye ("ABCD 1234").
pub fn computer_id(key: &[u8; 32]) -> String {
    let h = hex::encode_upper(&key[..4]);
    format!("{} {}", &h[..4], &h[4..])
}
