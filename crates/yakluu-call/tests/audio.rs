//! Voice over a real call between two engines on localhost.

mod common;

use std::sync::{Arc, Mutex};
use std::time::Duration;

use common::*;
use yakluu_call::{CallEvent, Calls};

const FRAME: usize = 960;

fn tone(frame_no: usize) -> Vec<i16> {
    (0..FRAME)
        .map(|i| {
            let t = (frame_no * FRAME + i) as f64 / 48_000.0;
            (8000.0 * (2.0 * std::f64::consts::PI * 440.0 * t).sin()) as i16
        })
        .collect()
}

/// Everything `calls` plays, in order.
fn collect(calls: &Calls) -> Arc<Mutex<Vec<i16>>> {
    let out = Arc::new(Mutex::new(Vec::new()));
    let o = out.clone();
    calls.set_playback(Box::new(move |pcm| o.lock().unwrap().extend(pcm)));
    out
}

/// Talks for `ms` in real time, one frame every 20 ms.
async fn talk(calls: &Calls, ms: u64) {
    let mut tick = tokio::time::interval(Duration::from_millis(20));
    for n in 0..(ms / 20) as usize {
        tick.tick().await;
        calls.push_mic(&tone(n));
    }
}

fn rms(x: &[i16]) -> f64 {
    (x.iter().map(|&v| (v as f64).powi(2)).sum::<f64>() / x.len().max(1) as f64).sqrt()
}

fn frequency(x: &[i16]) -> f64 {
    let ups = x.windows(2).filter(|w| w[0] < 0 && w[1] >= 0).count();
    ups as f64 / (x.len() as f64 / 48_000.0)
}

/// The middle second of what was heard.
fn middle(heard: &[i16]) -> &[i16] {
    assert!(
        heard.len() >= 48_000 * 12 / 10,
        "heard only {} samples",
        heard.len()
    );
    &heard[12_000..60_000]
}

fn sounds_like_the_tone(heard: &[i16]) {
    let m = middle(heard);
    let f = frequency(m);
    assert!((430.0..=450.0).contains(&f), "frequency {f}");
    let r = rms(m);
    assert!(r >= 0.4 * 8000.0 / 2f64.sqrt(), "rms {r}");
}

#[tokio::test(flavor = "multi_thread")]
async fn tone_arrives() {
    let (a, b) = connected().await;
    let heard = collect(&b.calls);
    talk(&a.calls, 1500).await;
    tokio::time::sleep(Duration::from_millis(300)).await;
    sounds_like_the_tone(&heard.lock().unwrap());
}

#[tokio::test(flavor = "multi_thread")]
async fn survives_loss_and_reordering() {
    let (a, b) = connected().await;
    b.calls.set_faults_for_tests(Some(7), true);
    let heard = collect(&b.calls);
    talk(&a.calls, 1500).await;
    tokio::time::sleep(Duration::from_millis(300)).await;
    let heard = heard.lock().unwrap();
    sounds_like_the_tone(&heard);
    let quiet_run = middle(&heard)
        .chunks(FRAME)
        .map(|f| rms(f) < 200.0)
        .fold((0, 0), |(run, max), q| {
            let run = if q { run + 1 } else { 0 };
            (run, max.max(run))
        })
        .1;
    assert!(quiet_run <= 3, "{quiet_run} silent frames in a row");
}

#[tokio::test(flavor = "multi_thread")]
async fn muted_sends_nothing() {
    let (a, b) = connected().await;
    let heard = collect(&b.calls);
    a.calls.set_muted(true);
    talk(&a.calls, 500).await;
    assert!(heard.lock().unwrap().is_empty(), "muted");
    a.calls.set_muted(false);
    a.calls.set_ptt(Some(false));
    talk(&a.calls, 500).await;
    assert!(heard.lock().unwrap().is_empty(), "push-to-talk released");
    a.calls.set_ptt(Some(true));
    talk(&a.calls, 500).await;
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert!(
        heard.lock().unwrap().len() > 48_000 / 4,
        "push-to-talk held"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn deafened_hears_nothing() {
    let (a, b) = connected().await;
    let heard = collect(&b.calls);
    b.calls.set_deafened(true);
    talk(&a.calls, 600).await;
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert!(heard.lock().unwrap().is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn peer_talking_lights_and_clears() {
    let (a, mut b) = connected().await;
    let _heard = collect(&b.calls);
    let talker = tokio::spawn({
        let a = a.calls.clone();
        async move { talk(&a, 800).await }
    });
    next_event(
        &mut b.rx,
        |e| matches!(e, CallEvent::Changed(v) if v.peer_talking),
    )
    .await;
    talker.await.unwrap();
    tokio::time::timeout(Duration::from_millis(700), async {
        loop {
            if let Some(CallEvent::Changed(v)) = b.rx.recv().await {
                if !v.peer_talking {
                    return;
                }
            }
        }
    })
    .await
    .expect("stops talking within 500 ms or so");
}
