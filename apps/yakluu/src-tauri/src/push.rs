//! Web Push to paired phones, sent by this computer itself (no server of ours).
//! A push only ever says "New message from {name}", never the message.

use std::collections::HashMap;
use std::future::Future;
use std::pin::Pin;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use base64::{engine::general_purpose::URL_SAFE_NO_PAD as B64URL, Engine};
use serde::Serialize;
use web_push_native::jwt_simple::algorithms::ES256KeyPair;
use web_push_native::jwt_simple::prelude::ECDSAP256PublicKeyLike;
use web_push_native::WebPushBuilder;
use yakluu_core::{Key, Store};

use crate::notify::{notification_body, QUIET};

/// Where the VAPID private key is kept (inside the encrypted database).
const VAPID_SETTING: &str = "vapid_private";
/// Push services want a way to reach whoever sends pushes; the project page.
const VAPID_CONTACT: &str = "https://github.com/MarblesAreCools/yakluu";
/// How long a push service keeps an undelivered push (phone off).
const PUSH_TTL: Duration = Duration::from_secs(24 * 60 * 60);
const SEND_TIMEOUT: Duration = Duration::from_secs(20);

/// What the phone's service worker gets. No message text, ever.
#[derive(Serialize, Debug, PartialEq)]
pub struct PushPayload {
    pub title: String,
    pub body: String,
    /// Which chat to open when the notification is tapped.
    pub contact: String,
    /// For the home-screen badge.
    pub total_unread: u32,
}

pub fn payload(name: &str, contact: &Key, total_unread: u32) -> Vec<u8> {
    payload_with(&notification_body(name), contact, total_unread)
}

pub fn payload_with(body: &str, contact: &Key, total_unread: u32) -> Vec<u8> {
    let p = PushPayload {
        title: "YaKluu".into(),
        body: body.into(),
        contact: hex::encode(contact),
        total_unread,
    };
    serde_json::to_vec(&p).expect("payload serializes")
}

pub type SendFuture = Pin<Box<dyn Future<Output = Result<u16, String>> + Send>>;

/// Delivers a push request; returns the push service's HTTP status.
pub trait PushSender: Send + Sync {
    fn send(&self, req: http::Request<Vec<u8>>) -> SendFuture;
}

/// The real sender, over HTTPS.
pub struct HttpSender(reqwest::Client);

impl HttpSender {
    pub fn new() -> Result<HttpSender, String> {
        let roots =
            rustls::RootCertStore::from_iter(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
        // The same TLS stack iroh uses (ring); push payloads are end-to-end
        // encrypted to the phone anyway.
        #[allow(deprecated)]
        let provider = rustls::crypto::ring::default_provider();
        let tls = rustls::ClientConfig::builder_with_provider(Arc::new(provider))
            .with_safe_default_protocol_versions()
            .map_err(|e| e.to_string())?
            .with_root_certificates(roots)
            .with_no_client_auth();
        let client = reqwest::Client::builder()
            .use_preconfigured_tls(tls)
            .timeout(SEND_TIMEOUT)
            .build()
            .map_err(|e| e.to_string())?;
        Ok(HttpSender(client))
    }
}

impl PushSender for HttpSender {
    fn send(&self, req: http::Request<Vec<u8>>) -> SendFuture {
        let client = self.0.clone();
        Box::pin(async move {
            let req = reqwest::Request::try_from(req).map_err(|e| e.to_string())?;
            let res = client.execute(req).await.map_err(|e| e.to_string())?;
            Ok(res.status().as_u16())
        })
    }
}

pub struct Pusher {
    vapid: ES256KeyPair,
    sender: Arc<dyn PushSender>,
    /// When each (phone, contact) last got a push.
    last: Mutex<HashMap<(Key, Key), Instant>>,
}

impl Pusher {
    /// Loads this computer's VAPID key, creating and saving it the first time.
    pub fn load(store: &Store, sender: Arc<dyn PushSender>) -> Result<Pusher, String> {
        let saved = store.setting(VAPID_SETTING).map_err(|e| e.to_string())?;
        let vapid = match saved.and_then(|s| B64URL.decode(s).ok()) {
            Some(bytes) => ES256KeyPair::from_bytes(&bytes).map_err(|e| e.to_string())?,
            None => {
                let kp = ES256KeyPair::generate();
                store
                    .set_setting(VAPID_SETTING, &B64URL.encode(kp.to_bytes()))
                    .map_err(|e| e.to_string())?;
                kp
            }
        };
        Ok(Pusher {
            vapid,
            sender,
            last: Mutex::default(),
        })
    }

    /// The key phones subscribe with (`applicationServerKey`), base64url.
    pub fn vapid_public(&self) -> String {
        B64URL.encode(self.vapid.public_key().public_key().to_bytes_uncompressed())
    }

    /// The phones to push to now about `contact`, marking them as pushed.
    fn due(&self, store: &Store, contact: &Key, now: Instant) -> Vec<(Key, String)> {
        let devices = store.devices().unwrap_or_default();
        let mut last = self.last.lock().expect("push lock");
        devices
            .into_iter()
            .filter_map(|d| Some((d.key, d.push?)))
            .filter(|(device, _)| {
                let k = (*device, *contact);
                if last.get(&k).is_some_and(|t| now.duration_since(*t) < QUIET) {
                    return false;
                }
                last.insert(k, now);
                true
            })
            .collect()
    }

    /// Pushes "New message from {name}" to each phone with notifications on.
    /// Call it only for arrivals that count as unread (nobody is looking at
    /// that chat). A phone whose subscription is gone stops getting pushes.
    pub async fn notify(&self, store: &Store, contact: &Key, name: &str, total: u32, now: Instant) {
        let body = payload(name, contact, total);
        let due = self.due(store, contact, now);
        self.deliver(store, due, body).await;
    }

    /// Pushes a call notification (`body` is the whole text) to each phone
    /// with notifications on, never held back by the quiet window.
    pub async fn notify_call(&self, store: &Store, contact: &Key, body: &str, total: u32) {
        let body = payload_with(body, contact, total);
        let devices = store
            .devices()
            .unwrap_or_default()
            .into_iter()
            .filter_map(|d| Some((d.key, d.push?)))
            .collect();
        self.deliver(store, devices, body).await;
    }

    async fn deliver(&self, store: &Store, devices: Vec<(Key, String)>, body: Vec<u8>) {
        for (device, sub) in devices {
            let Ok(builder) = serde_json::from_str::<WebPushBuilder>(&sub) else {
                let _ = store.set_push(&device, None);
                continue;
            };
            let Ok(req) = builder
                .with_valid_duration(PUSH_TTL)
                .with_vapid(&self.vapid, VAPID_CONTACT)
                .build(body.clone())
            else {
                continue;
            };
            if let Ok(404 | 410) = self.sender.send(req).await {
                let _ = store.set_push(&device, None);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A subscription as a browser hands it over (sample keys from web-push-native).
    const SUB: &str = r#"{"endpoint":"https://push.example.com/abc","expirationTime":null,"keys":{"p256dh":"BLn9b-VR0ca83knDNZ32dCHGyjJp-1riX9ZTN40MqV8K_LpQmLqxC_DoHvqvFXO_nGdAB4W9dogZb_sM-uV4JbY","auth":"_ordMnz7uTCmrpBTeUV4Bw"}}"#;
    const PHONE: Key = [1; 32];
    const SOFIA: Key = [2; 32];
    const PABLO: Key = [3; 32];

    #[derive(Default)]
    struct Fake {
        sent: Mutex<Vec<http::Request<Vec<u8>>>>,
        status: Mutex<u16>,
    }

    impl PushSender for Arc<Fake> {
        fn send(&self, req: http::Request<Vec<u8>>) -> SendFuture {
            self.sent.lock().unwrap().push(req);
            let status = *self.status.lock().unwrap();
            Box::pin(async move { Ok(status) })
        }
    }

    fn setup() -> (Store, Arc<Fake>, Pusher) {
        let store = Store::open_in_memory(&[9; 32]).unwrap();
        store.add_device(&PHONE, "Phone", 1).unwrap();
        store.set_push(&PHONE, Some(SUB)).unwrap();
        let fake = Arc::new(Fake::default());
        *fake.status.lock().unwrap() = 201;
        let pusher = Pusher::load(&store, Arc::new(fake.clone())).unwrap();
        (store, fake, pusher)
    }

    fn sent(fake: &Fake) -> usize {
        fake.sent.lock().unwrap().len()
    }

    #[test]
    fn push_payload_has_no_message_text() {
        let v: serde_json::Value = serde_json::from_slice(&payload("Sofia", &SOFIA, 3)).unwrap();
        assert_eq!(
            v,
            serde_json::json!({
                "title": "YaKluu",
                "body": "New message from Sofia",
                "contact": hex::encode(SOFIA),
                "total_unread": 3,
            })
        );
    }

    #[tokio::test]
    async fn push_throttled_per_contact() {
        let (store, fake, pusher) = setup();
        let t0 = Instant::now();
        pusher.notify(&store, &SOFIA, "Sofia", 1, t0).await;
        assert_eq!(sent(&fake), 1);
        {
            let sent = fake.sent.lock().unwrap();
            let req = &sent[0];
            assert_eq!(req.uri(), "https://push.example.com/abc");
            assert!(req.headers().contains_key("authorization"));
            assert_eq!(req.headers()["content-encoding"], "aes128gcm");
        }

        pusher
            .notify(&store, &SOFIA, "Sofia", 2, t0 + Duration::from_secs(2))
            .await;
        assert_eq!(sent(&fake), 1, "same chat within 8 s stays quiet");
        pusher
            .notify(&store, &PABLO, "Pablo", 3, t0 + Duration::from_secs(2))
            .await;
        assert_eq!(sent(&fake), 2, "another chat still pushes");
        pusher
            .notify(&store, &SOFIA, "Sofia", 4, t0 + Duration::from_secs(9))
            .await;
        assert_eq!(sent(&fake), 3);

        // Phones without notifications turned on get nothing.
        store.set_push(&PHONE, None).unwrap();
        pusher
            .notify(&store, &PABLO, "Pablo", 5, t0 + Duration::from_secs(60))
            .await;
        assert_eq!(sent(&fake), 3);
    }

    #[tokio::test]
    async fn notify_call_ignores_quiet_window() {
        let (store, fake, pusher) = setup();
        pusher
            .notify(&store, &SOFIA, "Sofia", 1, Instant::now())
            .await;
        pusher
            .notify_call(&store, &SOFIA, "Incoming call from Sofia", 1)
            .await;
        pusher
            .notify_call(&store, &SOFIA, "Missed call from Sofia", 2)
            .await;
        assert_eq!(sent(&fake), 3, "calls are never held back");
    }

    #[test]
    fn call_payload_carries_the_given_body() {
        let v: serde_json::Value =
            serde_json::from_slice(&payload_with("Missed call from Sofia", &SOFIA, 2)).unwrap();
        assert_eq!(v["body"], "Missed call from Sofia");
        assert_eq!(v["total_unread"], 2);
    }

    #[tokio::test]
    async fn gone_subscription_is_dropped() {
        for status in [404, 410] {
            let (store, fake, pusher) = setup();
            *fake.status.lock().unwrap() = status;
            pusher
                .notify(&store, &SOFIA, "Sofia", 1, Instant::now())
                .await;
            assert_eq!(sent(&fake), 1);
            assert_eq!(store.devices().unwrap()[0].push, None, "{status}");
        }
        // Other failures (a busy push service) keep it.
        let (store, fake, pusher) = setup();
        *fake.status.lock().unwrap() = 503;
        pusher
            .notify(&store, &SOFIA, "Sofia", 1, Instant::now())
            .await;
        assert_eq!(store.devices().unwrap()[0].push.as_deref(), Some(SUB));
    }

    #[test]
    fn vapid_key_persists() {
        let store = Store::open_in_memory(&[9; 32]).unwrap();
        let fake: Arc<dyn PushSender> = Arc::new(Arc::new(Fake::default()));
        let a = Pusher::load(&store, fake.clone()).unwrap().vapid_public();
        let b = Pusher::load(&store, fake).unwrap().vapid_public();
        assert_eq!(a, b);
        // An uncompressed P-256 point: 65 bytes, starting with 0x04.
        let raw = B64URL.decode(&a).unwrap();
        assert_eq!(raw.len(), 65);
        assert_eq!(raw[0], 4);
    }
}
