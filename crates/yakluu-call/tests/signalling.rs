//! Ringing, answering, glare, busy, reconnect and ending, between real nodes.

mod common;

use std::time::Duration;

use common::*;
use yakluu_call::{CallError, CallEvent, Outcome, Phase, CALL_ALPN};

#[tokio::test(flavor = "multi_thread")]
async fn ring_accept_end() {
    let (mut a, mut b) = pair().await;
    a.calls.call(b.key).await.unwrap();
    assert_eq!(a.calls.view().phase, Phase::Outgoing);
    let ev = next_event(&mut b.rx, is_phase(Phase::Incoming)).await;
    let CallEvent::Changed(v) = ev else {
        unreachable!()
    };
    assert_eq!(v.peer, Some(a.key));
    b.calls.accept().unwrap();
    let CallEvent::Changed(va) = next_event(&mut a.rx, is_phase(Phase::Active)).await else {
        unreachable!()
    };
    let CallEvent::Changed(vb) = next_event(&mut b.rx, is_phase(Phase::Active)).await else {
        unreachable!()
    };
    let (sa, sb) = (va.started_at.unwrap(), vb.started_at.unwrap());
    assert!((sa - sb).abs() < 1000, "{sa} vs {sb}");
    a.calls.leave();
    assert!(matches!(
        outcome(next_event(&mut a.rx, is_ended).await),
        Outcome::Completed { .. }
    ));
    assert!(matches!(
        outcome(next_event(&mut b.rx, is_ended).await),
        Outcome::Completed { .. }
    ));
    assert_eq!(a.calls.view().phase, Phase::Idle);
    assert_eq!(b.calls.view().phase, Phase::Idle);
}

#[tokio::test(flavor = "multi_thread")]
async fn decline() {
    let (mut a, mut b) = pair().await;
    a.calls.call(b.key).await.unwrap();
    next_event(&mut b.rx, is_phase(Phase::Incoming)).await;
    b.calls.decline();
    assert_eq!(
        outcome(next_event(&mut a.rx, is_ended).await),
        Outcome::Declined
    );
    assert_eq!(
        outcome(next_event(&mut b.rx, is_ended).await),
        Outcome::Refused
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn caller_cancel_is_missed() {
    let (mut a, mut b) = pair().await;
    a.calls.call(b.key).await.unwrap();
    next_event(&mut b.rx, is_phase(Phase::Incoming)).await;
    a.calls.leave();
    assert_eq!(
        outcome(next_event(&mut a.rx, is_ended).await),
        Outcome::Cancelled
    );
    assert_eq!(
        outcome(next_event(&mut b.rx, is_ended).await),
        Outcome::Missed
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn ring_timeout() {
    let (mut a, mut b) = pair().await;
    a.calls
        .set_timeouts_for_tests(Duration::from_secs(1), Duration::from_secs(3));
    b.calls
        .set_timeouts_for_tests(Duration::from_secs(1), Duration::from_secs(3));
    a.calls.call(b.key).await.unwrap();
    next_event(&mut b.rx, is_phase(Phase::Incoming)).await;
    assert_eq!(
        outcome(next_event(&mut a.rx, is_ended).await),
        Outcome::NoAnswer
    );
    assert_eq!(
        outcome(next_event(&mut b.rx, is_ended).await),
        Outcome::Missed
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn glare_merges() {
    let (mut a, mut b) = pair().await;
    let (ra, rb) = tokio::join!(a.calls.call(b.key), b.calls.call(a.key));
    ra.unwrap();
    rb.unwrap();
    next_event(&mut a.rx, is_phase(Phase::Active)).await;
    next_event(&mut b.rx, is_phase(Phase::Active)).await;
    quiet(&mut a.rx, 500, is_ended).await;
    quiet(&mut b.rx, 1, is_ended).await;
    assert_eq!(a.calls.view().phase, Phase::Active);
    assert_eq!(b.calls.view().phase, Phase::Active);
}

#[tokio::test(flavor = "multi_thread")]
async fn answered_call_outlives_the_ring_timeout() {
    let (mut a, mut b) = pair().await;
    let ring = std::time::Duration::from_millis(800);
    a.calls
        .set_timeouts_for_tests(ring, std::time::Duration::from_secs(15));
    b.calls
        .set_timeouts_for_tests(ring, std::time::Duration::from_secs(15));
    a.calls.call(b.key).await.unwrap();
    next_event(&mut b.rx, is_phase(Phase::Incoming)).await;
    b.calls.accept().unwrap();
    next_event(&mut a.rx, is_phase(Phase::Active)).await;
    quiet(&mut a.rx, 1500, is_ended).await;
    quiet(&mut b.rx, 1, is_ended).await;
    assert_eq!(a.calls.view().phase, Phase::Active);
    assert_eq!(b.calls.view().phase, Phase::Active);
}

#[tokio::test(flavor = "multi_thread")]
async fn glare_call_outlives_the_ring_timeout() {
    let (mut a, mut b) = pair().await;
    let ring = std::time::Duration::from_millis(800);
    a.calls
        .set_timeouts_for_tests(ring, std::time::Duration::from_secs(15));
    b.calls
        .set_timeouts_for_tests(ring, std::time::Duration::from_secs(15));
    let (ra, rb) = tokio::join!(a.calls.call(b.key), b.calls.call(a.key));
    ra.unwrap();
    rb.unwrap();
    next_event(&mut a.rx, is_phase(Phase::Active)).await;
    next_event(&mut b.rx, is_phase(Phase::Active)).await;
    quiet(&mut a.rx, 1500, is_ended).await;
    quiet(&mut b.rx, 1, is_ended).await;
    assert_eq!(a.calls.view().phase, Phase::Active);
    assert_eq!(b.calls.view().phase, Phase::Active);
}

#[tokio::test(flavor = "multi_thread")]
async fn busy_with_someone_else() {
    let (mut a, _b) = connected().await;
    let mut c = peer(3).await;
    introduce(&a, &c).await;
    c.calls.call(a.key).await.unwrap();
    assert_eq!(
        outcome(next_event(&mut c.rx, is_ended).await),
        Outcome::Busy
    );
    quiet(&mut a.rx, 300, is_ended).await;
    assert_eq!(a.calls.view().phase, Phase::Active);
}

#[tokio::test(flavor = "multi_thread")]
async fn stale_call_rings_again() {
    let (mut a, b) = connected().await;
    // b's app loses the call without saying so, then calls again.
    b.calls.abandon_for_tests();
    let mut b2 = engine(b.node.clone());
    introduce(&a, &b2).await;
    b2.calls.call(a.key).await.unwrap();
    // The old call still gets its line: it ended as lost.
    let ev = next_event(&mut a.rx, |e| is_ended(e) || is_phase(Phase::Incoming)(e)).await;
    assert!(matches!(outcome(ev), Outcome::Lost { .. }));
    let ev = next_event(&mut a.rx, |e| is_ended(e) || is_phase(Phase::Incoming)(e)).await;
    assert!(
        matches!(ev, CallEvent::Changed(ref v) if v.phase == Phase::Incoming && v.peer == Some(b2.key)),
        "{ev:?}"
    );
    let _ = &mut b2.rx;
}

#[tokio::test(flavor = "multi_thread")]
async fn reconnect_within_window() {
    let (mut a, mut b) = connected().await;
    let started = a.calls.view().started_at;
    a.calls.cut_for_tests();
    next_event(&mut a.rx, is_phase(Phase::Reconnecting)).await;
    next_event(&mut b.rx, is_phase(Phase::Reconnecting)).await;
    next_event(&mut a.rx, is_phase(Phase::Active)).await;
    next_event(&mut b.rx, is_phase(Phase::Active)).await;
    assert_eq!(a.calls.view().started_at, started);
    quiet(&mut a.rx, 300, is_ended).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn reconnect_gives_up() {
    let (mut a, b) = connected().await;
    a.calls
        .set_timeouts_for_tests(Duration::from_secs(1), Duration::from_secs(2));
    b.calls.abandon_for_tests();
    b.node.close().await;
    next_event(&mut a.rx, is_phase(Phase::Reconnecting)).await;
    let ended = tokio::time::timeout(Duration::from_secs(5), async {
        loop {
            if let Some(e @ CallEvent::Ended { .. }) = a.rx.recv().await {
                return e;
            }
        }
    })
    .await
    .unwrap();
    assert!(matches!(outcome(ended), Outcome::Lost { .. }));
}

#[tokio::test(flavor = "multi_thread")]
async fn mute_and_deafen_reach_peer() {
    let (a, mut b) = connected().await;
    let seen = |f: fn(&yakluu_call::CallView) -> bool| move |e: &CallEvent| matches!(e, CallEvent::Changed(v) if f(v));
    a.calls.set_muted(true);
    next_event(&mut b.rx, seen(|v| v.peer_muted)).await;
    a.calls.set_deafened(true);
    next_event(&mut b.rx, seen(|v| v.peer_deafened)).await;
    assert!(a.calls.view().muted);
    a.calls.set_deafened(false);
    assert!(a.calls.view().muted, "was muted before deafening");
    next_event(&mut b.rx, seen(|v| !v.peer_deafened && v.peer_muted)).await;

    a.calls.set_muted(false);
    a.calls.set_deafened(true);
    assert!(a.calls.view().muted);
    a.calls.set_deafened(false);
    assert!(!a.calls.view().muted, "wasn't muted before deafening");
    next_event(&mut b.rx, seen(|v| !v.peer_deafened && !v.peer_muted)).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn old_app_needs_update() {
    let a = peer(1).await;
    let old = node(2, vec![yakluu_net::CHAT_ALPN.to_vec()]).await;
    a.calls
        .set_addr_hint_for_tests(old.public_key(), old.local_addr_for_tests().await);
    assert_eq!(
        a.calls.call(old.public_key()).await,
        Err(CallError::NeedsUpdate)
    );
    assert_eq!(a.calls.view().phase, Phase::Idle);
}

#[tokio::test(flavor = "multi_thread")]
async fn offline_peer() {
    let a = peer(1).await;
    let r = tokio::time::timeout(Duration::from_secs(25), a.calls.call([77; 32])).await;
    assert_eq!(r.unwrap(), Err(CallError::Offline));
    assert_eq!(a.calls.view().phase, Phase::Idle);
}

#[tokio::test(flavor = "multi_thread")]
async fn stranger_cannot_ring() {
    let mut a = peer(1).await;
    let bnode = node(2, vec![CALL_ALPN.to_vec()]).await;
    let (bcalls, mut brx) = yakluu_call::Calls::start(bnode.clone(), |_| false);
    a.calls
        .set_addr_hint_for_tests(bnode.public_key(), bnode.local_addr_for_tests().await);
    let r = a.calls.call(bnode.public_key()).await;
    if r.is_ok() {
        next_event(&mut a.rx, is_ended).await;
    }
    quiet(&mut brx, 500, |_| true).await;
    assert_eq!(bcalls.view().phase, Phase::Idle);
}

#[tokio::test(flavor = "multi_thread")]
async fn shutdown_sends_end() {
    let (a, mut b) = connected().await;
    a.calls.shutdown().await;
    let ended = tokio::time::timeout(Duration::from_secs(2), async {
        loop {
            if let Some(e @ CallEvent::Ended { .. }) = b.rx.recv().await {
                return e;
            }
        }
    })
    .await
    .expect("ended within 2 s");
    assert!(matches!(outcome(ended), Outcome::Completed { .. }));
}

#[tokio::test(flavor = "multi_thread")]
async fn shutdown_says_how_the_call_ended_here() {
    let (a, b) = connected().await;
    assert!(matches!(
        a.calls.shutdown().await,
        Some((k, Outcome::Completed { .. })) if k == b.key
    ));
    let (mut a, b) = pair().await;
    a.calls.call(b.key).await.unwrap();
    let _ = &mut a.rx;
    assert_eq!(a.calls.shutdown().await, Some((b.key, Outcome::Cancelled)));
    let (a, mut b) = pair().await;
    a.calls.call(b.key).await.unwrap();
    next_event(&mut b.rx, is_phase(Phase::Incoming)).await;
    assert_eq!(b.calls.shutdown().await, Some((a.key, Outcome::Refused)));
    let (a, _b) = pair().await;
    assert_eq!(a.calls.shutdown().await, None);
}

#[tokio::test(flavor = "multi_thread")]
async fn already_in_call() {
    let (a, b) = connected().await;
    assert_eq!(a.calls.call(b.key).await, Err(CallError::AlreadyInCall));
}
