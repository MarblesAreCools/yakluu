//! The YaKluu node: an iroh endpoint that only talks to paired peers.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use iroh::endpoint::{presets, Connection};
use iroh::{Endpoint, EndpointAddr, PublicKey, RelayMode, SecretKey, TransportAddr};
use serde::Serialize;
use tokio::task::JoinSet;

use crate::contact::ContactCode;

pub const CONNTEST_ALPN: &[u8] = b"yakluu/conntest/1";
pub const CHAT_ALPN: &[u8] = b"yakluu/chat/1";

const CONNECT_TIMEOUT: Duration = Duration::from_secs(20);
const HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(15);
const ACCEPT_TIMEOUT: Duration = Duration::from_secs(120);
const NOT_PAIRED_CODE: u32 = 1;
const NOT_PAIRED_REASON: &[u8] = b"not paired";

/// How the node reaches the outside world.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NetMode {
    /// n0 DNS discovery + mainline DHT discovery + n0 relays as fallback.
    Internet,
    /// Localhost only: no discovery, no relays. For tests.
    LocalOnlyForTests,
    /// Only this relay server (a URL), no address lookup: peers must be told
    /// the relay. For a self-hosted relay and end-to-end tests.
    Relay(String),
}

/// How a connection to a peer is currently carried.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum PathKind {
    Direct,
    Relay,
    Mixed,
    Unknown,
}

#[derive(Debug, thiserror::Error, Clone, PartialEq, Eq)]
pub enum NetError {
    #[error("Couldn't reach your partner. Make sure their app is open.")]
    Timeout,
    #[error("Couldn't reach your partner. Make sure their app is open.")]
    Unreachable,
    #[error("Your connection is too slow to finish the speed test.")]
    TooSlow,
    #[error("The connection was refused.")]
    Rejected,
    #[error("The other app doesn't support this yet.")]
    NoProtocol,
    #[error("{0}")]
    Io(String),
}

/// Where connections for one extra protocol go, and who may open them.
/// Decides whether a peer may open a side-route connection.
type AllowFn = Box<dyn Fn(&[u8; 32]) -> bool + Send + Sync>;

struct SideRoute {
    allow: AllowFn,
    tx: tokio::sync::mpsc::UnboundedSender<([u8; 32], Connection)>,
}

struct Inner {
    endpoint: Endpoint,
    conns: Mutex<HashMap<[u8; 32], Connection>>,
    routes: Mutex<HashMap<Vec<u8>, SideRoute>>,
    /// Handshakes with whoever is connecting. Each waits for its own peer only.
    shaking: tokio::sync::Mutex<JoinSet<Option<Connection>>>,
}

/// A running YaKluu node. Cheap to clone.
#[derive(Clone)]
pub struct Node {
    inner: Arc<Inner>,
}

impl Node {
    pub async fn start(secret: [u8; 32], mode: NetMode) -> Result<Node, NetError> {
        Self::start_with(secret, mode, vec![CONNTEST_ALPN.to_vec()]).await
    }

    /// Starts a node that speaks the given application protocols.
    pub async fn start_with(
        secret: [u8; 32],
        mode: NetMode,
        alpns: Vec<Vec<u8>>,
    ) -> Result<Node, NetError> {
        let secret = SecretKey::from_bytes(&secret);
        let builder = match mode {
            NetMode::Internet => Endpoint::builder(presets::N0)
                .address_lookup(iroh_mainline_address_lookup::DhtAddressLookup::builder()),
            NetMode::LocalOnlyForTests => Endpoint::builder(presets::Minimal)
                .relay_mode(RelayMode::Disabled)
                .clear_address_lookup()
                .bind_addr("127.0.0.1:0")
                .map_err(|e| NetError::Io(e.to_string()))?,
            NetMode::Relay(url) => {
                let url: iroh::RelayUrl = url
                    .parse()
                    .map_err(|_| NetError::Io(format!("Not a relay URL: {url}")))?;
                Endpoint::builder(presets::Minimal)
                    .relay_mode(RelayMode::Custom(url.into()))
                    .clear_address_lookup()
            }
        };
        let endpoint = builder
            .secret_key(secret)
            .alpns(alpns)
            .bind()
            .await
            .map_err(|e| NetError::Io(e.to_string()))?;
        Ok(Node {
            inner: Arc::new(Inner {
                endpoint,
                conns: Mutex::new(HashMap::new()),
                routes: Mutex::new(HashMap::new()),
                shaking: Default::default(),
            }),
        })
    }

    pub fn public_key(&self) -> [u8; 32] {
        *self.inner.endpoint.id().as_bytes()
    }

    pub fn my_code(&self) -> ContactCode {
        ContactCode {
            key: self.public_key(),
        }
    }

    /// This node's address with its bound localhost sockets, for tests that skip discovery.
    pub async fn local_addr_for_tests(&self) -> EndpointAddr {
        let ep = &self.inner.endpoint;
        EndpointAddr::from_parts(
            ep.id(),
            ep.bound_sockets().into_iter().map(TransportAddr::Ip),
        )
    }

    /// Connects to a paired peer. Never uses 0-RTT.
    pub async fn connect(
        &self,
        peer: [u8; 32],
        addr_hint: Option<EndpointAddr>,
    ) -> Result<Connection, NetError> {
        self.connect_alpn(peer, addr_hint, CONNTEST_ALPN).await
    }

    /// Connects to a paired peer over `alpn`. Never uses 0-RTT.
    pub async fn connect_alpn(
        &self,
        peer: [u8; 32],
        addr_hint: Option<EndpointAddr>,
        alpn: &[u8],
    ) -> Result<Connection, NetError> {
        let id = PublicKey::from_bytes(&peer).map_err(|_| NetError::Unreachable)?;
        let addr = addr_hint.unwrap_or_else(|| EndpointAddr::new(id));
        let conn = tokio::time::timeout(CONNECT_TIMEOUT, self.inner.endpoint.connect(addr, alpn))
            .await
            .map_err(|_| NetError::Timeout)?
            .map_err(|e| {
                if refused_protocol(&e) {
                    NetError::NoProtocol
                } else {
                    NetError::Unreachable
                }
            })?;
        self.remember(peer, &conn);
        Ok(conn)
    }

    /// Waits up to 120 s for `peer` to connect. Connections from anyone else are
    /// closed right after the handshake with reason "not paired".
    pub async fn accept_from(&self, peer: [u8; 32]) -> Result<Connection, NetError> {
        tokio::time::timeout(ACCEPT_TIMEOUT, self.accept_paired(peer))
            .await
            .map_err(|_| NetError::Timeout)?
    }

    /// Like `accept_from`, but waits indefinitely. For long-running accept loops.
    pub async fn accept_paired(&self, peer: [u8; 32]) -> Result<Connection, NetError> {
        self.accept_known(move |k| *k == peer)
            .await
            .map(|(_, conn)| conn)
    }

    /// Waits for any peer that `is_known` accepts. Others are closed right after
    /// the handshake with reason "not paired".
    pub async fn accept_known(
        &self,
        is_known: impl Fn(&[u8; 32]) -> bool,
    ) -> Result<([u8; 32], Connection), NetError> {
        let mut shaking = self.inner.shaking.lock().await;
        loop {
            let conn = tokio::select! {
                incoming = self.inner.endpoint.accept() => {
                    let incoming =
                        incoming.ok_or_else(|| NetError::Io("Node is shutting down.".into()))?;
                    if let Ok(accepting) = incoming.accept() {
                        shaking.spawn(async move {
                            let done = tokio::time::timeout(HANDSHAKE_TIMEOUT, accepting).await;
                            done.ok()?.ok()
                        });
                    }
                    continue;
                }
                Some(done) = shaking.join_next() => match done {
                    Ok(Some(conn)) => conn,
                    _ => continue,
                },
            };
            let peer = *conn.remote_id().as_bytes();
            // Another protocol (paired phones): hand it over, never mix it with chat.
            if let Some(route) = self
                .inner
                .routes
                .lock()
                .expect("routes lock")
                .get(conn.alpn())
            {
                if (route.allow)(&peer) {
                    let _ = route.tx.send((peer, conn));
                } else {
                    conn.close(NOT_PAIRED_CODE.into(), NOT_PAIRED_REASON);
                }
                continue;
            }
            if !is_known(&peer) {
                conn.close(NOT_PAIRED_CODE.into(), NOT_PAIRED_REASON);
                continue;
            }
            self.remember(peer, &conn);
            return Ok((peer, conn));
        }
    }

    /// Closes every connection and the endpoint, so peers learn right away.
    pub async fn close(&self) {
        self.inner.endpoint.close().await;
    }

    /// The current path of the most recent connection with `peer`.
    pub fn path(&self, peer: [u8; 32]) -> PathKind {
        let conns = self.inner.conns.lock().expect("conns lock");
        conns.get(&peer).map_or(PathKind::Unknown, path_of)
    }

    /// Sends incoming connections for `alpn` to the returned channel instead of the
    /// main accept loop, if `allow` accepts the peer; others are closed as "not paired".
    /// The node must have been started with `alpn`, and a main accept loop must be running.
    pub fn route(
        &self,
        alpn: &[u8],
        allow: impl Fn(&[u8; 32]) -> bool + Send + Sync + 'static,
    ) -> tokio::sync::mpsc::UnboundedReceiver<([u8; 32], Connection)> {
        let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
        self.inner.routes.lock().expect("routes lock").insert(
            alpn.to_vec(),
            SideRoute {
                allow: Box::new(allow),
                tx,
            },
        );
        rx
    }

    /// The remembered chat connection to `peer`, if any.
    pub fn connection_for_tests(&self, peer: [u8; 32]) -> Option<Connection> {
        self.inner
            .conns
            .lock()
            .expect("conns lock")
            .get(&peer)
            .cloned()
    }

    fn remember(&self, peer: [u8; 32], conn: &Connection) {
        self.inner
            .conns
            .lock()
            .expect("conns lock")
            .insert(peer, conn.clone());
    }
}

/// TLS alert 120 (`no_application_protocol`): the peer's app doesn't speak the ALPN.
const NO_APPLICATION_PROTOCOL: u8 = 120;

/// Whether `e` means the peer refused the protocol, not that it couldn't be reached.
fn refused_protocol(e: &iroh::endpoint::ConnectError) -> bool {
    use iroh::endpoint::{ConnectError, ConnectingError, ConnectionError, TransportErrorCode};
    let conn_err = match e {
        ConnectError::Connecting {
            source: ConnectingError::ConnectionError { source, .. },
            ..
        } => source,
        ConnectError::Connection { source, .. } => source,
        _ => return false,
    };
    matches!(conn_err, ConnectionError::ConnectionClosed(c)
        if c.error_code == TransportErrorCode::crypto(NO_APPLICATION_PROTOCOL))
}

/// How `conn` is currently carried, from its selected path.
pub fn path_of(conn: &Connection) -> PathKind {
    if conn.close_reason().is_some() {
        return PathKind::Unknown;
    }
    let paths = conn.paths();
    match paths.iter().find(|p| p.is_selected()) {
        Some(p) if p.is_ip() => PathKind::Direct,
        Some(p) if p.is_relay() => PathKind::Relay,
        _ if !paths.is_empty() => PathKind::Mixed,
        _ => PathKind::Unknown,
    }
}
