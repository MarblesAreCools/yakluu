//! Two (or three) call engines on localhost, no relays or discovery.
#![allow(dead_code)]

use std::time::Duration;

use tokio::sync::mpsc::UnboundedReceiver;
use yakluu_call::{CallEvent, Calls, Phase, CALL_ALPN};
use yakluu_net::{NetMode, Node};

pub struct Peer {
    pub node: Node,
    pub calls: Calls,
    pub rx: UnboundedReceiver<CallEvent>,
    pub key: [u8; 32],
}

pub async fn node(secret: u8, alpns: Vec<Vec<u8>>) -> Node {
    let node = Node::start_with([secret; 32], NetMode::LocalOnlyForTests, alpns)
        .await
        .unwrap();
    // Routes only work while a main accept loop runs.
    let n = node.clone();
    tokio::spawn(async move {
        let _ = n.accept_known(|_| false).await;
    });
    node
}

pub async fn peer(secret: u8) -> Peer {
    let node = node(secret, vec![CALL_ALPN.to_vec()]).await;
    engine(node)
}

/// A call engine on `node` that lets anyone call.
pub fn engine(node: Node) -> Peer {
    let (calls, rx) = Calls::start(node.clone(), |_| true);
    let key = node.public_key();
    Peer {
        node,
        calls,
        rx,
        key,
    }
}

pub async fn introduce(a: &Peer, b: &Peer) {
    a.calls
        .set_addr_hint_for_tests(b.key, b.node.local_addr_for_tests().await);
    b.calls
        .set_addr_hint_for_tests(a.key, a.node.local_addr_for_tests().await);
}

pub async fn pair() -> (Peer, Peer) {
    let a = peer(1).await;
    let b = peer(2).await;
    introduce(&a, &b).await;
    (a, b)
}

/// Waits up to 5 s for an event matching `pred`, skipping others.
pub async fn next_event(
    rx: &mut UnboundedReceiver<CallEvent>,
    pred: impl Fn(&CallEvent) -> bool,
) -> CallEvent {
    tokio::time::timeout(Duration::from_secs(5), async {
        loop {
            let ev = rx.recv().await.expect("engine alive");
            if pred(&ev) {
                return ev;
            }
        }
    })
    .await
    .expect("event in time")
}

pub fn is_phase(p: Phase) -> impl Fn(&CallEvent) -> bool {
    move |e| matches!(e, CallEvent::Changed(v) if v.phase == p)
}

pub fn is_ended(e: &CallEvent) -> bool {
    matches!(e, CallEvent::Ended { .. })
}

pub fn outcome(e: CallEvent) -> yakluu_call::Outcome {
    match e {
        CallEvent::Ended { outcome, .. } => outcome,
        other => panic!("not an end: {other:?}"),
    }
}

/// Starts a call from a to b and answers it.
pub async fn connected() -> (Peer, Peer) {
    let (mut a, mut b) = pair().await;
    a.calls.call(b.key).await.unwrap();
    next_event(&mut b.rx, is_phase(Phase::Incoming)).await;
    b.calls.accept().unwrap();
    next_event(&mut a.rx, is_phase(Phase::Active)).await;
    next_event(&mut b.rx, is_phase(Phase::Active)).await;
    (a, b)
}

/// No event matching `pred` arrives within `ms`.
pub async fn quiet(
    rx: &mut UnboundedReceiver<CallEvent>,
    ms: u64,
    pred: impl Fn(&CallEvent) -> bool,
) {
    let r = tokio::time::timeout(Duration::from_millis(ms), async {
        loop {
            match rx.recv().await {
                Some(ev) if pred(&ev) => return ev,
                Some(_) => {}
                None => std::future::pending::<()>().await,
            }
        }
    })
    .await;
    assert!(r.is_err(), "unexpected event: {r:?}");
}
