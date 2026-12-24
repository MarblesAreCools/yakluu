//! Paired phones talking to the desktop over `yakluu/remote/1`, end to end on localhost.

use std::sync::Arc;
use std::time::Duration;

use serde_json::{json, Value};
use yakluu_app::core::{AppCore, UiEventView};
use yakluu_app::remote;
use yakluu_net::{Connection, MemoryStore, NetMode, Node, RecvStream, SendStream};
use yakluu_remote::{read_frame, write_frame, Frame, PairingCode, PROTOCOL_VERSION, REMOTE_ALPN};

const T: Duration = Duration::from_secs(10);

async fn desktop(dir: &std::path::Path) -> Arc<AppCore> {
    let (core, _rx) = AppCore::start(
        dir,
        &MemoryStore::default(),
        &MemoryStore::default(),
        NetMode::LocalOnlyForTests,
    )
    .await;
    assert_eq!(core.startup_error, None);
    let core = Arc::new(core);
    tokio::spawn(remote::serve(core.clone()));
    core
}

struct Phone {
    node: Node,
}

struct Session {
    conn: Connection,
    send: SendStream,
    recv: RecvStream,
    next_id: u32,
}

impl Phone {
    async fn new() -> Phone {
        let node = Node::start_with(
            rand::random(),
            NetMode::LocalOnlyForTests,
            vec![REMOTE_ALPN.to_vec()],
        )
        .await
        .unwrap();
        Phone { node }
    }

    fn key(&self) -> String {
        hex::encode(self.node.public_key())
    }

    /// Says hello (and offers `pair` if given). Ok(session) on Welcome; Err(why) otherwise.
    async fn connect(&self, core: &AppCore, pair: Option<[u8; 16]>) -> Result<Session, String> {
        self.connect_v(core, pair, PROTOCOL_VERSION).await
    }

    async fn connect_v(
        &self,
        core: &AppCore,
        pair: Option<[u8; 16]>,
        version: u32,
    ) -> Result<Session, String> {
        let r = core.running().unwrap();
        let addr = r.node.local_addr_for_tests().await;
        let conn = self
            .node
            .connect_alpn(r.node.public_key(), Some(addr), REMOTE_ALPN)
            .await
            .map_err(|e| e.to_string())?;
        let (mut send, mut recv) = conn.open_bi().await.map_err(|e| e.to_string())?;
        let hello = Frame::Hello { version };
        write_frame(&mut send, &hello)
            .await
            .map_err(|e| e.to_string())?;
        if let Some(secret) = pair {
            let frame = Frame::Pair {
                secret,
                name: "Test phone".into(),
            };
            write_frame(&mut send, &frame)
                .await
                .map_err(|e| e.to_string())?;
        }
        match tokio::time::timeout(T, read_frame(&mut recv)).await {
            Ok(Ok(Frame::Welcome { .. })) => Ok(Session {
                conn,
                send,
                recv,
                next_id: 1,
            }),
            Ok(Ok(Frame::Denied { reason, keep })) => {
                Err(format!("denied (keep {keep}): {reason}"))
            }
            Ok(other) => Err(format!("{other:?} / {:?}", conn.close_reason())),
            Err(_) => Err("timed out".into()),
        }
    }
}

impl Session {
    async fn request(&mut self, cmd: &str, args: Value) -> Result<Value, String> {
        let id = self.next_id;
        self.next_id += 1;
        let frame = Frame::Request {
            id,
            cmd: cmd.into(),
            args,
        };
        write_frame(&mut self.send, &frame).await.unwrap();
        loop {
            match tokio::time::timeout(T, read_frame(&mut self.recv))
                .await
                .expect("no response")
                .expect("connection ended")
            {
                Frame::Response { id: got, ok, err } if got == id => {
                    return match (ok, err) {
                        (Some(v), None) => Ok(v),
                        (_, Some(e)) => Err(e),
                        (None, None) => Ok(Value::Null),
                    }
                }
                _ => continue,
            }
        }
    }

    async fn next_event(&mut self) -> Value {
        loop {
            let frame = tokio::time::timeout(T, read_frame(&mut self.recv))
                .await
                .expect("no event")
                .expect("connection ended");
            if let Frame::Event(v) = frame {
                return v;
            }
        }
    }
}

fn secret_of(offer: &remote::PairOffer) -> [u8; 16] {
    PairingCode::parse(&offer.code).unwrap().secret
}

#[tokio::test]
async fn pair_then_request_and_receive_event() {
    let dir = tempfile::tempdir().unwrap();
    let core = desktop(dir.path()).await;
    let offer = remote::pair_start_impl(&core).unwrap();
    let code = PairingCode::parse(&offer.code).unwrap();
    assert_eq!(code.computer, core.running().unwrap().node.public_key());
    // The desktop and the phone show the same ID for the computer.
    assert_eq!(
        offer.computer_id,
        yakluu_client::computer_id(&code.computer)
    );
    assert_eq!(offer.computer_id.len(), 9);
    assert!(offer.qr_svg.contains("<svg"), "{}", offer.qr_svg);
    let now = yakluu_app::remote::now_ms();
    let ttl = offer.expires_at - now;
    assert!((9 * 60_000..=10 * 60_000).contains(&ttl), "{ttl}");

    let phone = Phone::new().await;
    let mut s = phone.connect(&core, Some(code.secret)).await.unwrap();
    let devices = remote::devices_impl(&core).unwrap();
    assert_eq!(devices.len(), 1);
    assert_eq!(devices[0].key, phone.key());
    assert_eq!(devices[0].name, "Test phone");
    assert!(devices[0].online);

    let state = s.request("get_state", json!({})).await.unwrap();
    assert!(state["contacts"].is_array(), "{state}");
    // Arguments are named as the window names them (camelCase).
    s.request("set_viewing", json!({ "contact": null }))
        .await
        .unwrap();

    core.publish(UiEventView::Unread {
        contact: "ab".into(),
        count: 3,
    });
    loop {
        let ev = s.next_event().await;
        if ev["type"] == "unread" {
            assert_eq!(ev["count"], 3);
            break;
        }
    }

    // A paired phone comes back without a code.
    drop(s);
    let again = phone.connect(&core, None).await;
    assert!(again.is_ok(), "{:?}", again.err());
}

#[tokio::test]
async fn a_fast_game_doesnt_hang_up_a_slow_phone() {
    let dir = tempfile::tempdir().unwrap();
    let core = desktop(dir.path()).await;
    let offer = remote::pair_start_impl(&core).unwrap();
    let phone = Phone::new().await;
    let mut s = phone.connect(&core, Some(secret_of(&offer))).await.unwrap();
    s.request("get_state", json!({})).await.unwrap();
    // It reads nothing for a while.
    for _ in 0..6000 {
        core.publish(UiEventView::Play {
            game: "ab".into(),
            from: "cd".into(),
            data: "x".repeat(3500),
        });
        tokio::time::sleep(Duration::from_micros(200)).await;
    }
    core.publish(UiEventView::Unread {
        contact: "ab".into(),
        count: 3,
    });
    while s.next_event().await["type"] != "unread" {}
}

#[tokio::test]
async fn pairing_code_single_use_and_expires() {
    let dir = tempfile::tempdir().unwrap();
    let core = desktop(dir.path()).await;
    let offer = remote::pair_start_impl(&core).unwrap();

    // A wrong secret is refused and doesn't use up the offer.
    let guesser = Phone::new().await;
    let wrong = guesser.connect(&core, Some([7; 16])).await;
    assert!(wrong.is_err());

    let first = Phone::new().await;
    first.connect(&core, Some(secret_of(&offer))).await.unwrap();
    let second = Phone::new().await;
    assert!(second
        .connect(&core, Some(secret_of(&offer)))
        .await
        .is_err());

    let short = remote::pair_start_for(&core, Duration::from_millis(200)).unwrap();
    tokio::time::sleep(Duration::from_millis(400)).await;
    let late = Phone::new().await;
    assert!(late.connect(&core, Some(secret_of(&short))).await.is_err());

    // Cancelled offers are dead too.
    let cancelled = remote::pair_start_impl(&core).unwrap();
    remote::pair_cancel_impl(&core);
    let third = Phone::new().await;
    assert!(third
        .connect(&core, Some(secret_of(&cancelled)))
        .await
        .is_err());

    let devices = remote::devices_impl(&core).unwrap();
    assert_eq!(devices.len(), 1);
    assert_eq!(devices[0].key, first.key());
}

#[tokio::test]
async fn removed_device_is_cut_off() {
    let dir = tempfile::tempdir().unwrap();
    let core = desktop(dir.path()).await;
    let offer = remote::pair_start_impl(&core).unwrap();
    let phone = Phone::new().await;
    let s = phone.connect(&core, Some(secret_of(&offer))).await.unwrap();

    remote::remove_device_impl(&core, &phone.key()).unwrap();
    tokio::time::timeout(T, s.conn.closed())
        .await
        .expect("removed phone still connected");
    assert!(remote::devices_impl(&core).unwrap().is_empty());
    assert!(phone.connect(&core, None).await.is_err());
}

#[tokio::test]
async fn remote_refuses_unlisted_commands() {
    let dir = tempfile::tempdir().unwrap();
    let core = desktop(dir.path()).await;
    let offer = remote::pair_start_impl(&core).unwrap();
    let phone = Phone::new().await;
    let mut s = phone.connect(&core, Some(secret_of(&offer))).await.unwrap();

    let other = Node::start(rand::random(), NetMode::LocalOnlyForTests)
        .await
        .unwrap();
    let code = other.my_code().encode();
    for (cmd, args) in [
        ("add_contact", json!({ "code": code })),
        ("pair_start", json!({})),
        ("remove_device", json!({ "key": phone.key() })),
        ("set_autostart", json!({ "on": false })),
        ("dismiss_first_run", json!({})),
    ] {
        let res = s.request(cmd, args).await;
        assert!(res.is_err(), "{cmd} ran: {res:?}");
    }
    let state = s.request("get_state", json!({})).await.unwrap();
    assert_eq!(state["contacts"], json!([]));
    assert_eq!(remote::devices_impl(&core).unwrap().len(), 1);
    assert!(core.first_run());
}

#[tokio::test]
async fn unknown_key_cannot_connect_without_offer() {
    let dir = tempfile::tempdir().unwrap();
    let core = desktop(dir.path()).await;
    let stranger = Phone::new().await;
    let res = stranger.connect(&core, Some([1; 16])).await;
    assert!(res.is_err());

    // Even during an offer, a phone has to show the code before anything else.
    remote::pair_start_impl(&core).unwrap();
    let pushy = Phone::new().await;
    let res = pushy.connect(&core, None).await;
    assert!(res.is_err(), "connected without a code");
    assert!(remote::devices_impl(&core).unwrap().is_empty());
}

#[tokio::test]
async fn phone_client_pairs_and_follows_the_computer() {
    use yakluu_client::{bind, Client, ConnState, Net};
    let dir = tempfile::tempdir().unwrap();
    let core = desktop(dir.path()).await;
    let offer = remote::pair_start_impl(&core).unwrap();
    let r = core.running().unwrap();
    let addr = r.node.local_addr_for_tests().await;

    let ep = bind(rand::random(), Net::LocalOnlyForTests).await.unwrap();
    let client = Client::pair(ep, &offer.code, "Test iPhone", Some(addr.clone()))
        .await
        .unwrap();
    let creds = client.creds();
    assert_eq!(creds.vapid_public.len(), 87, "computer's Web Push key");
    let mut events = client.take_events().unwrap();
    let state = client.request("get_state", json!({})).await.unwrap();
    assert!(state["contacts"].is_array());
    core.publish(UiEventView::Devices);
    let ev = tokio::time::timeout(T, events.recv())
        .await
        .unwrap()
        .unwrap();
    assert_eq!(ev["type"], "devices");
    client.close().await;

    // Saved credentials reconnect; removal ends it for good.
    let ep = bind(yakluu_hex32(&creds.secret), Net::LocalOnlyForTests)
        .await
        .unwrap();
    let again = Client::connect(ep, creds.clone(), Some(addr)).unwrap();
    let mut st = again.state();
    tokio::time::timeout(T, st.wait_for(|s| *s == ConnState::Online))
        .await
        .unwrap()
        .unwrap();
    let key = remote::devices_impl(&core).unwrap()[0].key.clone();
    remote::remove_device_impl(&core, &key).unwrap();
    tokio::time::timeout(T, st.wait_for(|s| matches!(s, ConnState::Refused { .. })))
        .await
        .unwrap()
        .unwrap();
}

fn yakluu_hex32(s: &str) -> [u8; 32] {
    hex::decode(s).unwrap().try_into().unwrap()
}

#[tokio::test]
async fn wrong_version_keeps_the_pairing() {
    let dir = tempfile::tempdir().unwrap();
    let core = desktop(dir.path()).await;
    let offer = remote::pair_start_impl(&core).unwrap();
    let phone = Phone::new().await;
    let s = phone.connect(&core, Some(secret_of(&offer))).await.unwrap();
    s.conn.close(0u32.into(), b"bye");

    // A newer phone app than this computer: told to wait for an update, not unpaired.
    let err = phone
        .connect_v(&core, None, PROTOCOL_VERSION + 1)
        .await
        .err()
        .unwrap();
    assert!(err.starts_with("denied (keep true): "), "{err}");
    assert_eq!(remote::devices_impl(&core).unwrap().len(), 1);
}

#[tokio::test]
async fn phone_that_stops_reading_is_hung_up() {
    let dir = tempfile::tempdir().unwrap();
    let core = desktop(dir.path()).await;
    let offer = remote::pair_start_impl(&core).unwrap();
    let phone = Phone::new().await;
    let s = phone.connect(&core, Some(secret_of(&offer))).await.unwrap();

    // The phone reads nothing more while events keep coming (paced, so the
    // computer's own event feed never falls behind): it must be cut loose,
    // not buffered without end.
    let flood = tokio::spawn({
        let core = core.clone();
        async move {
            for _ in 0..2_000 {
                for _ in 0..100 {
                    core.publish(UiEventView::Devices);
                }
                tokio::time::sleep(Duration::from_millis(1)).await;
            }
        }
    });
    tokio::time::timeout(Duration::from_secs(30), s.conn.closed())
        .await
        .expect("a phone that stopped reading was never hung up");
    flood.abort();
}

#[tokio::test]
async fn phone_uploads_and_reads_media() {
    use base64::{engine::general_purpose::STANDARD as B64, Engine};
    let dir = tempfile::tempdir().unwrap();
    let core = desktop(dir.path()).await;
    let code = PairingCode::parse(&remote::pair_start_impl(&core).unwrap().code).unwrap();
    let phone = Phone::new().await;
    let mut s = phone.connect(&core, Some(code.secret)).await.unwrap();
    let other = Node::start(rand::random(), NetMode::LocalOnlyForTests)
        .await
        .unwrap();
    let their_code = yakluu_net::ContactCode {
        key: other.public_key(),
    }
    .encode();
    let contact = yakluu_app::commands::add_contact_impl(&core, &their_code, None)
        .unwrap()
        .contact
        .key;

    // 1.2 MB in three pieces of at most 512 KiB.
    let data: Vec<u8> = (0..1_200_000u32).map(|i| (i % 241) as u8).collect();
    let id = s
        .request(
            "upload_begin",
            json!({ "name": "clip.bin", "size": data.len() }),
        )
        .await
        .unwrap();
    let id = id.as_str().unwrap().to_string();
    let piece = 512 * 1024;
    let chunk = |at: usize| json!({ "id": id, "offset": at, "dataB64": B64.encode(&data[at..(at + piece).min(data.len())]) });
    // Out of order: refused.
    assert!(s.request("upload_chunk", chunk(piece)).await.is_err());
    for at in (0..data.len()).step_by(piece) {
        s.request("upload_chunk", chunk(at)).await.unwrap();
    }
    let staged = s
        .request("upload_finish", json!({ "id": id }))
        .await
        .unwrap();
    assert_eq!(staged["size"], data.len());
    assert_eq!(staged["kind"], "file");

    let m = s
        .request(
            "send",
            json!({ "contact": contact, "body": "", "replyTo": null, "attachments": [id] }),
        )
        .await
        .unwrap();
    assert_eq!(m["attachments"][0]["id"], id.as_str());
    assert_eq!(m["attachments"][0]["state"], "local");
    let msg = m["id"].as_str().unwrap().to_string();

    // Read back in pieces, as the phone shows it.
    let mut got = Vec::new();
    loop {
        let part = s
            .request(
                "media_read",
                json!({ "msg": msg, "att": id, "offset": got.len(), "len": piece, "thumb": false }),
            )
            .await
            .unwrap();
        let bytes = B64.decode(part.as_str().unwrap()).unwrap();
        if bytes.is_empty() {
            break;
        }
        assert!(bytes.len() <= piece);
        got.extend_from_slice(&bytes);
    }
    assert_eq!(got, data);
    // Only attachments of messages on this computer.
    let elsewhere =
        json!({ "msg": "00".repeat(16), "att": id, "offset": 0, "len": 10, "thumb": false });
    assert!(s.request("media_read", elsewhere).await.is_err());
    // The other attachment commands are open to phones too.
    s.request("retry_attachment", json!({ "msg": msg, "att": id }))
        .await
        .unwrap();
    s.request("discard_staged", json!({ "id": "11".repeat(16) }))
        .await
        .unwrap();
    let poster = json!({ "id": "11".repeat(16), "thumbB64": "", "width": 1, "height": 1, "durationMs": null });
    let err = s.request("set_poster", poster).await.unwrap_err();
    assert!(!err.contains("can't do that"), "{err}");
}

#[tokio::test]
async fn phone_uses_custom_emoji() {
    use yakluu_core::emoji::{hash_of, MAX_EMOJI_IMAGE};
    let dir = tempfile::tempdir().unwrap();
    let core = desktop(dir.path()).await;
    let offer = remote::pair_start_impl(&core).unwrap();
    let phone = Phone::new().await;
    let mut s = phone.connect(&core, Some(secret_of(&offer))).await.unwrap();
    let other = Node::start(rand::random(), NetMode::LocalOnlyForTests)
        .await
        .unwrap();
    let contact = yakluu_app::commands::add_contact_impl(&core, &other.my_code().encode(), None)
        .unwrap()
        .contact
        .key;
    // The biggest picture allowed still fits in one answer.
    let mut pic = std::io::Cursor::new(Vec::new());
    image::RgbImage::new(128, 128)
        .write_to(&mut pic, image::ImageFormat::Png)
        .unwrap();
    let mut pic = pic.into_inner();
    pic.resize(MAX_EMOJI_IMAGE, 7);
    let store = &core.running().unwrap().store;
    store.add_my_emoji("cat", &pic, 1).unwrap();

    let list = s
        .request("custom_emojis", json!({ "contact": contact }))
        .await
        .unwrap();
    let hash = hex::encode(hash_of(&pic));
    assert_eq!(list, json!([{ "name": "cat", "hash": hash, "mine": true }]));
    let url = s
        .request("emoji_image", json!({ "hash": hash }))
        .await
        .unwrap();
    assert!(url.as_str().unwrap().len() > MAX_EMOJI_IMAGE);

    let sent = s
        .request("send", json!({ "contact": contact, "body": "hi :cat:" }))
        .await
        .unwrap();
    assert_eq!(sent["emojis"], json!([{ "name": "cat", "hash": hash }]));
    let args = json!({ "id": sent["id"], "emoji": ":cat:", "on": true });
    let m = s.request("react", args).await.unwrap();
    let mine = json!([{ "emoji": ":cat:", "mine": true, "who": null }]);
    assert_eq!(m["reactions"], mine);
    // Adding and deleting is for the computer.
    for cmd in ["emoji_add", "emoji_remove", "emoji_rename", "my_emojis"] {
        assert!(s.request(cmd, json!({ "name": "cat" })).await.is_err());
    }
}
