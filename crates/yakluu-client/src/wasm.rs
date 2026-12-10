//! Browser bindings: the web app's way to reach its computer.

use std::rc::Rc;

use js_sys::{Function, Promise};
use wasm_bindgen::prelude::*;
use wasm_bindgen_futures::future_to_promise;

use crate::{bind, key32, Client, Creds, Net};

fn js_err(e: String) -> JsValue {
    JsValue::from_str(&e)
}

#[wasm_bindgen]
pub struct WebClient {
    client: Rc<Client>,
}

#[wasm_bindgen]
impl WebClient {
    /// Pairs with the computer in `code`. `secret_hex` is a fresh random
    /// 32-byte key for this phone (from `crypto.getRandomValues`).
    pub async fn pair(
        secret_hex: String,
        code: String,
        name: String,
    ) -> Result<WebClient, JsValue> {
        let endpoint = bind(key32(&secret_hex).map_err(js_err)?, Net::Internet)
            .await
            .map_err(js_err)?;
        let client = Client::pair(endpoint, &code, &name, None)
            .await
            .map_err(js_err)?;
        Ok(WebClient {
            client: Rc::new(client),
        })
    }

    /// Reconnects with saved credentials (the JSON from `creds()`).
    pub async fn connect(creds_json: String) -> Result<WebClient, JsValue> {
        let creds: Creds = serde_json::from_str(&creds_json)
            .map_err(|_| js_err("The saved pairing is damaged. Pair this phone again.".into()))?;
        let endpoint = bind(key32(&creds.secret).map_err(js_err)?, Net::Internet)
            .await
            .map_err(js_err)?;
        let client = Client::connect(endpoint, creds, None).map_err(js_err)?;
        Ok(WebClient {
            client: Rc::new(client),
        })
    }

    /// The credentials to save (JSON).
    pub fn creds(&self) -> String {
        serde_json::to_string(&self.client.creds()).unwrap_or_default()
    }

    /// Calls `f(eventJson)` for each of the computer's UI events.
    pub fn on_event(&self, f: Function) {
        let Some(mut events) = self.client.take_events() else {
            return;
        };
        wasm_bindgen_futures::spawn_local(async move {
            while let Some(ev) = events.recv().await {
                let _ = f.call1(&JsValue::NULL, &JsValue::from_str(&ev.to_string()));
            }
        });
    }

    /// Calls `f(stateJson)` now and on every change of connection state.
    pub fn on_state(&self, f: Function) {
        let mut state = self.client.state();
        wasm_bindgen_futures::spawn_local(async move {
            loop {
                let now = state.borrow_and_update().clone();
                let json = serde_json::to_string(&now).unwrap_or_default();
                let _ = f.call1(&JsValue::NULL, &JsValue::from_str(&json));
                if state.changed().await.is_err() {
                    return;
                }
            }
        });
    }

    /// Runs `cmd` with `args_json` on the computer; resolves to the result JSON.
    pub fn request(&self, cmd: String, args_json: String) -> Promise {
        let client = self.client.clone();
        future_to_promise(async move {
            let args = serde_json::from_str(&args_json).unwrap_or(serde_json::Value::Null);
            let v = client.request(&cmd, args).await.map_err(js_err)?;
            Ok(JsValue::from_str(&v.to_string()))
        })
    }

    pub fn close(&self) -> Promise {
        let client = self.client.clone();
        future_to_promise(async move {
            client.close().await;
            Ok(JsValue::UNDEFINED)
        })
    }
}

/// The computer a pairing code points at, as shown on the computer's Settings →
/// Phones ("ABCD 1234"), so the person can check before pairing.
#[wasm_bindgen]
pub fn computer_of(code: String) -> Result<String, JsValue> {
    let code = yakluu_remote::PairingCode::parse(&code)
        .map_err(|_| js_err("That isn't a YaKluu pairing code.".into()))?;
    Ok(crate::computer_id(&code.computer))
}
