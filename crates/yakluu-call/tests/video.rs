//! Screen and camera frames over a real call link.

mod common;

use std::time::Duration;

use common::*;
use tokio::sync::mpsc::{unbounded_channel, UnboundedReceiver};
use yakluu_call::video::{VideoKind, MAX_FRAME};
use yakluu_call::{CallError, CallEvent, CallView, Phase, Sent};

type Got = (VideoKind, bool, u64, Vec<u8>);

fn watch_video(p: &Peer) -> UnboundedReceiver<Got> {
    let (tx, rx) = unbounded_channel();
    p.calls.set_video_out(Box::new(move |kind, key, ts, data| {
        let _ = tx.send((kind, key, ts, data));
    }));
    rx
}

async fn next_frame(rx: &mut UnboundedReceiver<Got>) -> Got {
    tokio::time::timeout(Duration::from_secs(5), rx.recv())
        .await
        .expect("frame in time")
        .expect("open")
}

fn view_where(f: impl Fn(&CallView) -> bool) -> impl Fn(&CallEvent) -> bool {
    move |e| matches!(e, CallEvent::Changed(v) if f(v))
}

/// a shares its screen and b has seen the announcement.
async fn sharing() -> (Peer, Peer) {
    let (a, mut b) = connected().await;
    a.calls
        .set_video(VideoKind::Screen, Some("vp8".into()))
        .unwrap();
    next_event(&mut b.rx, view_where(|v| v.peer_screen.is_some())).await;
    (a, b)
}

#[tokio::test(flavor = "multi_thread")]
async fn set_video_needs_a_call() {
    let (a, _b) = pair().await;
    assert_eq!(
        a.calls.set_video(VideoKind::Screen, Some("vp8".into())),
        Err(CallError::NoCall)
    );
    assert_eq!(
        a.calls.push_video(VideoKind::Screen, true, 0, vec![1]),
        Sent::Off
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn screen_frames_reach_the_peer_in_order() {
    let (a, b) = sharing().await;
    let mut got = watch_video(&b);
    assert_eq!(
        a.calls
            .push_video(VideoKind::Screen, true, 10, vec![0; 50_000]),
        Sent::Sent
    );
    for i in 1..3u8 {
        assert_eq!(
            a.calls
                .push_video(VideoKind::Screen, false, 10 + i as u64, vec![i; 100]),
            Sent::Sent
        );
    }
    let (kind, key, ts, data) = next_frame(&mut got).await;
    assert_eq!(
        (kind, key, ts, data.len()),
        (VideoKind::Screen, true, 10, 50_000)
    );
    for i in 1..3u8 {
        let (_, key, ts, data) = next_frame(&mut got).await;
        assert_eq!((key, ts, data), (false, 10 + i as u64, vec![i; 100]));
    }
    // Camera is off: its frames don't go.
    assert_eq!(
        a.calls.push_video(VideoKind::Camera, true, 0, vec![1]),
        Sent::Off
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn peer_video_state_follows_announcements() {
    let (mut a, mut b) = connected().await;
    a.calls
        .set_video(VideoKind::Camera, Some("avc1.42002A".into()))
        .unwrap();
    next_event(&mut a.rx, view_where(|v| v.camera)).await;
    next_event(
        &mut b.rx,
        view_where(|v| v.peer_camera.as_deref() == Some("avc1.42002A")),
    )
    .await;
    assert!(b.calls.view().peer_screen.is_none());
    a.calls.set_video(VideoKind::Camera, None).unwrap();
    next_event(&mut a.rx, view_where(|v| !v.camera)).await;
    next_event(&mut b.rx, view_where(|v| v.peer_camera.is_none())).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn lost_frame_asks_for_keyframe() {
    let (mut a, b) = sharing().await;
    let mut got = watch_video(&b);
    // The frame with sequence 1 never leaves.
    a.calls.drop_video_seq_for_tests(Some(1));
    a.calls.push_video(VideoKind::Screen, true, 0, vec![0; 10]);
    a.calls.push_video(VideoKind::Screen, false, 1, vec![1; 10]);
    a.calls.push_video(VideoKind::Screen, false, 2, vec![2; 10]);
    assert_eq!(next_frame(&mut got).await.2, 0);
    let ev = next_event(&mut a.rx, |e| matches!(e, CallEvent::KeyframeWanted { .. })).await;
    assert_eq!(
        ev,
        CallEvent::KeyframeWanted {
            kind: VideoKind::Screen
        }
    );
    // The frame after the gap was never shown; the next keyframe is.
    a.calls.push_video(VideoKind::Screen, true, 3, vec![3; 10]);
    let (_, key, ts, _) = next_frame(&mut got).await;
    assert_eq!((key, ts), (true, 3));
}

#[tokio::test(flavor = "multi_thread")]
async fn oversize_frame_is_refused() {
    let (a, b) = sharing().await;
    let mut got = watch_video(&b);
    assert_eq!(
        a.calls
            .push_video(VideoKind::Screen, true, 0, vec![0; MAX_FRAME + 1]),
        Sent::Dropped
    );
    // A peer that sends one anyway is cut off at the limit.
    a.calls
        .send_raw_video_for_tests(Some(0), vec![0; MAX_FRAME + 1])
        .await;
    a.calls
        .send_raw_video_for_tests(None, b"junk".to_vec())
        .await;
    assert_eq!(
        a.calls.push_video(VideoKind::Screen, true, 7, vec![7; 10]),
        Sent::Sent
    );
    let (_, key, ts, data) = next_frame(&mut got).await;
    assert_eq!((key, ts, data), (true, 7, vec![7; 10]));
    assert_eq!(b.calls.view().phase, Phase::Active);
}

#[tokio::test(flavor = "multi_thread")]
async fn video_cleared_when_call_ends() {
    let (mut a, mut b) = sharing().await;
    a.calls.leave();
    next_event(&mut a.rx, is_ended).await;
    next_event(&mut b.rx, is_ended).await;
    let (va, vb) = (a.calls.view(), b.calls.view());
    assert!(!va.screen && va.peer_screen.is_none());
    assert!(!vb.screen && vb.peer_screen.is_none());
    assert_eq!(
        a.calls.push_video(VideoKind::Screen, true, 0, vec![1]),
        Sent::Off
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn video_announced_again_after_reconnect() {
    let (mut a, mut b) = sharing().await;
    a.calls.cut_for_tests();
    next_event(&mut a.rx, is_phase(Phase::Reconnecting)).await;
    // No link: frames wait, and the page shouldn't take it as a slow link.
    assert_eq!(
        a.calls.push_video(VideoKind::Screen, true, 0, vec![1]),
        Sent::Paused
    );
    // Stopped while the link was down: the peer hears once it's back.
    a.calls.set_video(VideoKind::Screen, None).unwrap();
    next_event(&mut b.rx, is_phase(Phase::Active)).await;
    next_event(&mut b.rx, view_where(|v| v.peer_screen.is_none())).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn slow_link_keeps_whole_keyframes() {
    let (a, b) = sharing().await;
    let mut got = watch_video(&b);
    // Each frame takes 300 ms to get onto the wire, as on a slow uplink,
    // while keyframes keep coming every 100 ms.
    a.calls.delay_video_for_tests(Duration::from_millis(300));
    let pusher = a.calls.clone();
    tokio::spawn(async move {
        for ts in 0..20 {
            pusher.push_video(VideoKind::Screen, true, ts, vec![7; 1000]);
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
    });
    // A keyframe doesn't cancel older ones still on their way, so one gets
    // through while they keep coming.
    let f = tokio::time::timeout(Duration::from_millis(800), got.recv())
        .await
        .expect("a keyframe got through")
        .unwrap();
    assert!(f.1 && f.2 < 5, "{:?}", (f.1, f.2));
}
