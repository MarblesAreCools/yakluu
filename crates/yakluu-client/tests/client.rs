//! The phone client against a scripted fake computer on localhost.

use std::time::Duration;

use iroh::endpoint::{presets, Connection, RelayMode};
use iroh::{Endpoint, EndpointAddr, SecretKey, TransportAddr};
use serde_json::json;
use tokio::sync::watch;
use yakluu_client::{bind, Client, ConnState, Creds, Net, LOST, OFFLINE};
use yakluu_remote::{read_frame, write_frame, Frame, PairingCode, REMOTE_ALPN};

const T: Duration = Duration::from_secs(10);

async fn fake_computer() -> (Endpoint, EndpointAddr) {
    let ep = Endpoint::builder(presets::Minimal)
        .relay_mode(RelayMode::Disabled)
        .clear_address_lookup()
        .bind_addr("127.0.0.1:0")
        .unwrap()
        .secret_key(SecretKey::from_bytes(&[42; 32]))
        .alpns(vec![REMOTE_ALPN.to_vec()])
        .bind()
        .await
        .unwrap();
    let addr = EndpointAddr::from_parts(
        ep.id(),
        ep.bound_sockets().into_iter().map(TransportAddr::Ip),
    );
    (ep, addr)
}

async fn accept(ep: &Endpoint) -> Connection {
    let incoming = ep.accept().await.unwrap();
    incoming.accept().unwrap().await.unwrap()
}

async fn wait_for(state: &mut watch::Receiver<ConnState>, want: impl Fn(&ConnState) -> bool) {
    tokio::time::timeout(T, async {
        loop {
            if want(&state.borrow_and_update()) {
                return;
            }
            state.changed().await.unwrap();
        }
    })
    .await
    .expect("state never came");
}

#[tokio::test]
async fn client_reconnects_and_fails_pending() {
    let (computer, addr) = fake_computer().await;
    let server = tokio::spawn({
        let computer = computer.clone();
        async move {
            // First session: take a request, then hang up without answering.
            let conn = accept(&computer).await;
            let (mut send, mut recv) = conn.accept_bi().await.unwrap();
            assert!(matches!(
                read_frame(&mut recv).await,
                Ok(Frame::Hello { .. })
            ));
            let welcome = Frame::Welcome {
                vapid_public: "V".into(),
            };
            write_frame(&mut send, &welcome).await.unwrap();
            assert!(matches!(
                read_frame(&mut recv).await,
                Ok(Frame::Request { .. })
            ));
            conn.close(0u32.into(), b"bye");

            // Second session (the client came back): answer and send an event.
            let conn = accept(&computer).await;
            let (mut send, mut recv) = conn.accept_bi().await.unwrap();
            assert!(matches!(
                read_frame(&mut recv).await,
                Ok(Frame::Hello { .. })
            ));
            write_frame(&mut send, &welcome).await.unwrap();
            let Ok(Frame::Request { id, cmd, .. }) = read_frame(&mut recv).await else {
                panic!("expected a request");
            };
            assert_eq!(cmd, "ping");
            let answer = Frame::Response {
                id,
                ok: Some(json!("pong")),
                err: None,
            };
            write_frame(&mut send, &answer).await.unwrap();
            write_frame(&mut send, &Frame::Event(json!({ "type": "devices" })))
                .await
                .unwrap();
            conn.closed().await;
        }
    });

    let phone = bind([7; 32], Net::LocalOnlyForTests).await.unwrap();
    let creds = Creds {
        secret: hex::encode([7u8; 32]),
        computer: hex::encode(computer.id().as_bytes()),
        vapid_public: String::new(),
    };
    let client = Client::connect(phone, creds, Some(addr)).unwrap();
    let mut events = client.take_events().unwrap();
    let mut state = client.state();
    wait_for(&mut state, |s| *s == ConnState::Online).await;
    assert_eq!(client.creds().vapid_public, "V");

    // The computer drops the connection while this request waits.
    let res = client.request("ping", json!({})).await;
    assert_eq!(res, Err(LOST.to_string()));
    wait_for(&mut state, |s| matches!(s, ConnState::Offline { .. })).await;
    assert_eq!(
        client.request("ping", json!({})).await,
        Err(OFFLINE.to_string()),
        "requests while offline fail at once"
    );

    // It comes back on its own and works again.
    wait_for(&mut state, |s| *s == ConnState::Online).await;
    assert_eq!(client.request("ping", json!({})).await, Ok(json!("pong")));
    let ev = tokio::time::timeout(T, events.recv())
        .await
        .unwrap()
        .unwrap();
    assert_eq!(ev["type"], "devices");

    client.close().await;
    server.abort();
}

#[tokio::test]
async fn refused_pairing_reports_the_reason_and_stops() {
    let (computer, addr) = fake_computer().await;
    let code = PairingCode {
        computer: *computer.id().as_bytes(),
        secret: [5; 16],
    }
    .to_text();
    let server = tokio::spawn({
        let computer = computer.clone();
        async move {
            let conn = accept(&computer).await;
            let (mut send, mut recv) = conn.accept_bi().await.unwrap();
            assert!(matches!(
                read_frame(&mut recv).await,
                Ok(Frame::Hello { .. })
            ));
            let Ok(Frame::Pair { secret, name }) = read_frame(&mut recv).await else {
                panic!("expected the pairing code");
            };
            assert_eq!(secret, [5; 16]);
            assert_eq!(name, "Test iPhone");
            let denied = Frame::Denied {
                reason: "That pairing code has expired.".into(),
                keep: false,
            };
            write_frame(&mut send, &denied).await.unwrap();
            send.finish().unwrap();
            conn.closed().await;
        }
    });
    let phone = bind([8; 32], Net::LocalOnlyForTests).await.unwrap();
    let res = Client::pair(phone, &code, "Test iPhone", Some(addr)).await;
    assert_eq!(
        res.err(),
        Some("That pairing code has expired.".to_string())
    );
    assert!(Client::pair(
        bind([9; 32], Net::LocalOnlyForTests).await.unwrap(),
        "hello",
        "x",
        None
    )
    .await
    .is_err());
    server.abort();
}

#[tokio::test]
async fn kept_denial_waits_and_retries() {
    let (computer, addr) = fake_computer().await;
    let server = tokio::spawn({
        let computer = computer.clone();
        async move {
            // First: the computer can't serve this phone yet (say, it needs an update).
            let conn = accept(&computer).await;
            let (mut send, mut recv) = conn.accept_bi().await.unwrap();
            assert!(matches!(
                read_frame(&mut recv).await,
                Ok(Frame::Hello { .. })
            ));
            let denied = Frame::Denied {
                reason: "Update YaKluu on your computer.".into(),
                keep: true,
            };
            write_frame(&mut send, &denied).await.unwrap();
            send.finish().unwrap();
            conn.closed().await;

            // Then it can: the phone is still paired and gets in.
            let conn = accept(&computer).await;
            let (mut send, mut recv) = conn.accept_bi().await.unwrap();
            assert!(matches!(
                read_frame(&mut recv).await,
                Ok(Frame::Hello { .. })
            ));
            let welcome = Frame::Welcome {
                vapid_public: "V".into(),
            };
            write_frame(&mut send, &welcome).await.unwrap();
            conn.closed().await;
        }
    });
    let phone = bind([6; 32], Net::LocalOnlyForTests).await.unwrap();
    let creds = Creds {
        secret: hex::encode([6u8; 32]),
        computer: hex::encode(computer.id().as_bytes()),
        vapid_public: String::new(),
    };
    let client = Client::connect(phone, creds, Some(addr)).unwrap();
    let mut state = client.state();
    wait_for(&mut state, |s| {
        *s == ConnState::Waiting {
            reason: "Update YaKluu on your computer.".into(),
        }
    })
    .await;
    wait_for(&mut state, |s| *s == ConnState::Online).await;
    client.close().await;
    server.abort();
}
