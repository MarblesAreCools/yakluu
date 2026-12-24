//! Three whole apps in a group. Two of them don't know each other.

use std::path::Path;
use std::time::{Duration, Instant};

use tokio::sync::mpsc::UnboundedReceiver;
use yakluu_app::commands::{
    add_contact_impl, delete_impl, get_state_impl, messages_impl, react_impl, send_impl,
    set_profile_impl,
};
use yakluu_app::core::{AppCore, MessageView};
use yakluu_app::games::{game_moves_impl, game_start_impl};
use yakluu_app::groups::{
    arrival_name, group_add_impl, group_create_impl, group_hide_impl, group_leave_impl,
    group_remove_impl, group_rename_impl, GroupView,
};
use yakluu_app::remote::dispatch;
use yakluu_core::messenger::UiEvent;
use yakluu_core::MessageStatus;
use yakluu_net::{MemoryStore, NetMode};

struct App {
    core: AppCore,
    rx: UnboundedReceiver<UiEvent>,
    _dir: tempfile::TempDir,
}

impl std::ops::Deref for App {
    type Target = AppCore;
    fn deref(&self) -> &AppCore {
        &self.core
    }
}

async fn app(name: &str) -> App {
    let dir = tempfile::tempdir().unwrap();
    let (db, id) = (MemoryStore::default(), MemoryStore::default());
    let path: &Path = dir.path();
    let (core, rx) = AppCore::start(path, &db, &id, NetMode::LocalOnlyForTests).await;
    assert_eq!(core.startup_error, None);
    set_profile_impl(&core, name, None).unwrap();
    App {
        core,
        rx: rx.unwrap(),
        _dir: dir,
    }
}

async fn until(what: &str, mut ok: impl FnMut() -> bool) {
    let start = Instant::now();
    while !ok() {
        assert!(
            start.elapsed() < Duration::from_secs(60),
            "timed out: {what}"
        );
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

fn key(a: &App) -> String {
    hex::encode(a.running().unwrap().node.public_key())
}

/// Adds each other as contacts. `a` may call `b` something else.
fn meet(a: &App, b: &App, nickname: Option<&str>) {
    let code = |x: &App| x.running().unwrap().node.my_code().encode();
    add_contact_impl(a, &code(b), nickname.map(Into::into)).unwrap();
    add_contact_impl(b, &code(a), None).unwrap();
}

async fn hints(all: &[&App]) -> tokio::task::JoinHandle<()> {
    let nodes: Vec<_> = all
        .iter()
        .map(|a| a.running().unwrap().node.clone())
        .collect();
    let set: Vec<_> = all
        .iter()
        .map(|a| a.running().unwrap().messenger.addr_hints_for_tests())
        .collect();
    tokio::spawn(async move {
        loop {
            for n in &nodes {
                let addr = n.local_addr_for_tests().await;
                set.iter().for_each(|h| h(n.public_key(), addr.clone()));
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
    })
}

fn group(a: &App) -> Option<GroupView> {
    get_state_impl(a).groups.into_iter().next()
}

fn messages(a: &App, g: &str) -> Vec<MessageView> {
    messages_impl(a, g, None).unwrap()
}

fn names(g: &GroupView) -> Vec<&str> {
    g.members.iter().map(|m| m.name.as_str()).collect()
}

#[tokio::test(flavor = "multi_thread")]
async fn a_group_from_start_to_end() {
    let (a, b, mut c) = (app("Marco").await, app("Sofía").await, app("Pablo").await);
    meet(&a, &b, Some("Sof")); // Only here is she "Sof".
    meet(&a, &c, None);
    let h = hints(&[&a, &b, &c]).await;
    until("A knows their names", || {
        let s = get_state_impl(&a);
        s.contacts.iter().any(|c| c.name == "Pablo")
            && a.running().unwrap().store.contacts().unwrap().len() == 2
    })
    .await;
    until("A heard from B", || {
        let l = a.running().unwrap().store.contacts().unwrap();
        l.iter().all(|c| c.name.is_some())
    })
    .await;

    assert_eq!(
        group_create_impl(&a, " ", &[key(&b)]).unwrap_err(),
        "Give the group a name of up to 50 characters."
    );
    let g = group_create_impl(&a, "Map team", &[key(&b), key(&c)]).unwrap();
    assert!(g.mine && g.active);
    assert_eq!(names(&g), ["Marco", "Sof", "Pablo"]);
    until("everyone has it", || {
        group(&b).is_some() && group(&c).is_some()
    })
    .await;
    let at_c = group(&c).unwrap();
    assert_eq!(names(&at_c), ["Marco", "Sofía", "Pablo"]);
    assert!(!at_c.mine);
    // C can add B as a contact from there; not those who are already, or C.
    let codes: Vec<_> = at_c.members.iter().map(|m| m.code.is_some()).collect();
    assert_eq!(codes, [false, true, false]);
    assert!(at_c.members[0].owner && at_c.members[2].me);

    let said = send_impl(&b, &g.id, "hola", None, vec![]).unwrap();
    assert_eq!(said.waiting_for.len(), 2);
    until("C has it", || messages(&c, &g.id).len() == 1).await;
    until("B knows", || {
        let m = &messages(&b, &g.id)[0];
        m.status == MessageStatus::Delivered && m.waiting_for.is_empty()
    })
    .await;
    let got = &messages(&c, &g.id)[0];
    assert_eq!(got.from.as_deref(), Some(&*key(&b)));
    // What a notification says: who and where, never what.
    let ev = loop {
        let ev = tokio::time::timeout(Duration::from_secs(20), c.rx.recv()).await;
        if let ev @ UiEvent::Arrived { .. } = ev.unwrap().unwrap() {
            break ev;
        }
    };
    let name = arrival_name(&c.running().unwrap().store, &ev);
    assert_eq!(name, "Sofía (Map team)");

    react_impl(&a, &messages(&a, &g.id)[0].id, "👍", true).unwrap();
    until("everyone sees who liked it", || {
        let r = &messages(&c, &g.id)[0].reactions;
        r.len() == 1 && !r[0].mine && r[0].who.as_deref() == Some(&*key(&a))
    })
    .await;

    // A phone reads and writes, but doesn't manage.
    let phone = [5; 32];
    let state = dispatch(&a, &phone, "get_state", serde_json::json!({})).unwrap();
    assert_eq!(state["groups"][0]["name"], "Map team");
    let args = serde_json::json!({"contact": g.id, "body": "from my phone"});
    dispatch(&a, &phone, "send", args).unwrap();
    until("it arrives", || messages(&c, &g.id).len() == 2).await;
    for cmd in [
        "group_create",
        "group_rename",
        "group_add",
        "group_remove",
        "group_leave",
        "group_hide",
    ] {
        assert!(dispatch(&a, &phone, cmd, serde_json::json!({"id": g.id})).is_err());
    }

    group_rename_impl(&a, &g.id, "Lobby team").unwrap();
    assert!(group_rename_impl(&b, &g.id, "mine").is_err());
    group_remove_impl(&a, &g.id, &key(&b)).unwrap();
    until("B is out", || !group(&b).unwrap().active).await;
    assert_eq!(
        send_impl(&b, &g.id, "hey", None, vec![]).unwrap_err(),
        "You're not in this group any more."
    );
    until("C knows", || {
        let g = group(&c).unwrap();
        g.name == "Lobby team" && g.members.len() == 2 && g.past[0].name == "Sofía"
    })
    .await;
    // Still there to read, until B is done with it.
    assert_eq!(messages(&b, &g.id).len(), 2);
    group_hide_impl(&b, &g.id).unwrap();
    assert!(group(&b).is_none() && messages(&b, &g.id).is_empty());

    group_add_impl(&a, &g.id, &[key(&b)]).unwrap();
    until("B is back", || group(&b).is_some_and(|g| g.active)).await;
    group_leave_impl(&c, &g.id).unwrap();
    until("everyone knows C left", || {
        [&a, &b]
            .iter()
            .all(|x| group(x).unwrap().members.len() == 2)
    })
    .await;
    delete_impl(&a, &messages(&a, &g.id).last().unwrap().id).unwrap();
    h.abort();
}

#[tokio::test(flavor = "multi_thread")]
async fn a_deleted_group_doesnt_come_back_by_itself() {
    let (a, b) = (app("Marco").await, app("Sofía").await);
    meet(&a, &b, None);
    let g = group_create_impl(&a, "Map team", &[key(&b)]).unwrap();
    let id = hex::decode(&g.id).unwrap().try_into().unwrap();
    let news = UiEvent::Group { id };
    let r = a.running().unwrap();
    assert!(r.event_view(&news).is_some());
    group_leave_impl(&a, &g.id).unwrap();
    group_hide_impl(&a, &g.id).unwrap();
    // Say, the owner's word that I'm out, which comes later.
    assert!(r.event_view(&news).is_none());
}

#[tokio::test(flavor = "multi_thread")]
async fn files_i_attach_are_marked_as_mine() {
    let a = app("Marco").await;
    let r = a.running().unwrap();
    let s = r.staging.stage_bytes("a.txt", b"hello").unwrap();
    let id = hex::decode(&s.id).unwrap().try_into().unwrap();
    assert!(yakluu_core::is_own(&id, &r.node.public_key()));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_game_is_played_in_a_group() {
    let (a, b, c) = (app("Marco").await, app("Sofía").await, app("Pablo").await);
    meet(&a, &b, None);
    meet(&a, &c, None);
    let hints = hints(&[&a, &b, &c]).await;
    let g = group_create_impl(&a, "Map team", &[key(&b), key(&c)])
        .unwrap()
        .id;
    until("they're in it", || {
        group(&b).is_some() && group(&c).is_some()
    })
    .await;
    let start = r#"{"g":"chess"}"#;
    let m = game_start_impl(&a, &g, "🎮 Chess", start).unwrap();
    assert_eq!(m.game.as_deref(), Some(start));
    let has = |x: &App| {
        messages(x, &g)
            .iter()
            .any(|m| m.game.as_deref() == Some(start))
    };
    until("both see it", || has(&b) && has(&c)).await;
    // One plays from a phone.
    let args = serde_json::json!({ "id": m.id, "n": 1, "data": "e4" });
    let phone = |cmd, x| dispatch(&b, &[9; 32], cmd, x);
    phone("game_move", args.clone()).unwrap();
    assert!(phone("game_move", args).is_err(), "that one's made");
    let note = serde_json::json!({ "id": m.id, "data": "left" });
    phone("game_play", note).unwrap();
    let all = |x: &App| {
        let mut v = game_moves_impl(x, &m.id).unwrap();
        v.sort_by_key(|m| m.n);
        v.into_iter().map(|m| (m.who, m.data)).collect::<Vec<_>>()
    };
    let want = [(key(&a), start.to_string()), (key(&b), "e4".to_string())];
    until("everyone has the move", || {
        [&a, &b, &c].iter().all(|x| all(x) == want)
    })
    .await;
    let seen = phone("game_moves", serde_json::json!({ "id": m.id })).unwrap();
    let who = |k: String| seen.as_array().unwrap().iter().find(|m| m["who"] == k);
    assert_eq!(who(key(&a)).unwrap()["data"], start);
    assert_eq!(who(key(&b)).unwrap()["data"], "e4");
    let list = phone("game_list", serde_json::json!({ "contact": g })).unwrap();
    assert_eq!(
        (&list[0]["id"], &list[0]["moves"]),
        (&m.id.clone().into(), &1.into())
    );
    delete_impl(&a, &m.id).unwrap();
    until("it's gone", || all(&b).is_empty() && all(&c).is_empty()).await;
    hints.abort();
}
