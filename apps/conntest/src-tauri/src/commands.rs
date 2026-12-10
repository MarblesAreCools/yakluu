//! Tauri commands. The logic lives in plain async fns so it can be tested without a window.

use std::sync::Arc;

use serde::Serialize;
use tokio::sync::Mutex;
use tokio::task::JoinHandle;
use yakluu_net::{conntest, safety_number, ContactCode, Node, TestReport};

pub struct AppState {
    pub node: Node,
    pub peer: Option<[u8; 32]>,
    pub warning: Option<String>,
    serve_task: Option<JoinHandle<()>>,
}

pub type Shared = Arc<Mutex<AppState>>;

pub fn new_shared(node: Node, warning: Option<String>) -> Shared {
    Arc::new(Mutex::new(AppState {
        node,
        peer: None,
        warning,
        serve_task: None,
    }))
}

#[derive(Serialize, Clone, Debug)]
pub struct MyInfo {
    pub code: String,
    pub warning: Option<String>,
}

#[derive(Serialize, Clone, Debug)]
pub struct PairInfo {
    pub safety_number: String,
}

pub async fn get_my_code_impl(state: &Shared) -> MyInfo {
    let st = state.lock().await;
    MyInfo {
        code: st.node.my_code().encode(),
        warning: st.warning.clone(),
    }
}

pub async fn pair_impl(state: &Shared, code: String) -> Result<PairInfo, String> {
    let peer = ContactCode::parse(&code).map_err(|e| e.to_string())?.key;
    let mut st = state.lock().await;
    let me = st.node.public_key();
    if peer == me {
        return Err("That's your own code. Paste your partner's code.".into());
    }
    let already_serving =
        st.peer == Some(peer) && st.serve_task.as_ref().is_some_and(|t| !t.is_finished());
    if !already_serving {
        if let Some(old) = st.serve_task.take() {
            old.abort();
        }
        st.peer = Some(peer);
        // Answer tests started by the partner. Each session runs in its own task.
        let node = st.node.clone();
        st.serve_task = Some(tokio::spawn(async move {
            conntest::serve_forever(&node, peer).await;
        }));
    }
    Ok(PairInfo {
        safety_number: safety_number(&me, &peer),
    })
}

pub async fn run_test_impl(state: &Shared) -> Result<TestReport, String> {
    let (node, peer) = {
        let st = state.lock().await;
        let peer = st.peer.ok_or("Pair with your partner first.")?;
        (st.node.clone(), peer)
    };
    conntest::run(&node, peer, None, conntest::DEFAULT_TEST_BYTES)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn get_my_code(state: tauri::State<'_, Shared>) -> Result<MyInfo, String> {
    Ok(get_my_code_impl(&state).await)
}

#[tauri::command]
pub async fn pair(state: tauri::State<'_, Shared>, code: String) -> Result<PairInfo, String> {
    pair_impl(&state, code).await
}

#[tauri::command]
pub async fn run_test(state: tauri::State<'_, Shared>) -> Result<TestReport, String> {
    run_test_impl(&state).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use yakluu_net::{ContactCode, NetMode, Node};

    async fn test_state() -> Shared {
        let node = Node::start([4; 32], NetMode::LocalOnlyForTests)
            .await
            .unwrap();
        new_shared(node, None)
    }

    #[tokio::test]
    async fn pairing_with_own_code_is_rejected() {
        let st = test_state().await;
        let own = st.lock().await.node.my_code().encode();
        let err = pair_impl(&st, own).await.unwrap_err();
        assert_eq!(err, "That's your own code. Paste your partner's code.");
    }

    #[tokio::test]
    async fn run_before_pair_is_friendly() {
        let st = test_state().await;
        assert_eq!(
            run_test_impl(&st).await.unwrap_err(),
            "Pair with your partner first."
        );
    }

    #[tokio::test]
    async fn pair_returns_safety_number() {
        let st = test_state().await;
        let other = ContactCode {
            key: Node::start([5; 32], NetMode::LocalOnlyForTests)
                .await
                .unwrap()
                .public_key(),
        };
        let info = pair_impl(&st, other.encode()).await.unwrap();
        assert_eq!(info.safety_number.split(' ').count(), 4);
    }

    #[tokio::test]
    async fn pressing_pair_again_does_not_break_partners_test() {
        let st = test_state().await;
        let (a_node, a_addr) = {
            let g = st.lock().await;
            (g.node.clone(), g.node.local_addr_for_tests().await)
        };
        let b = Node::start([6; 32], NetMode::LocalOnlyForTests)
            .await
            .unwrap();
        let b_code = b.my_code().encode();
        pair_impl(&st, b_code.clone()).await.unwrap();
        let partner = tokio::spawn({
            let b = b.clone();
            let ak = a_node.public_key();
            async move { yakluu_net::conntest::run(&b, ak, Some(a_addr), 32 * 1024 * 1024).await }
        });
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
        pair_impl(&st, b_code).await.unwrap();
        let r = partner.await.unwrap();
        assert!(r.is_ok(), "partner's test broke: {r:?}");
    }

    #[tokio::test]
    async fn bad_code_shows_friendly_message() {
        let st = test_state().await;
        assert_eq!(
            pair_impl(&st, "hello".into()).await.unwrap_err(),
            "This isn't a YaKluu code"
        );
    }
}
