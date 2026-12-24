//! Two-node integration tests on localhost (no relays, no discovery).

use iroh::{EndpointAddr, TransportAddr};
use std::time::Duration;
use yakluu_net::{NetError, NetMode, Node, PathKind};

async fn two_nodes() -> (Node, Node) {
    let a = Node::start([1; 32], NetMode::LocalOnlyForTests)
        .await
        .unwrap();
    let b = Node::start([2; 32], NetMode::LocalOnlyForTests)
        .await
        .unwrap();
    (a, b)
}

#[tokio::test]
async fn paired_peers_connect_directly() {
    let (a, b) = two_nodes().await;
    let b_addr = b.local_addr_for_tests().await;
    let acc = tokio::spawn({
        let b = b.clone();
        let ak = a.public_key();
        async move { b.accept_from(ak).await }
    });
    let conn = a.connect(b.public_key(), Some(b_addr)).await.unwrap();
    acc.await.unwrap().unwrap();
    assert_eq!(a.path(b.public_key()), PathKind::Direct);
    drop(conn);
}

#[tokio::test]
async fn unpaired_peer_is_rejected() {
    let (a, b) = two_nodes().await;
    let c = Node::start([3; 32], NetMode::LocalOnlyForTests)
        .await
        .unwrap();
    let b_addr = b.local_addr_for_tests().await;
    let acc = tokio::spawn({
        let b = b.clone();
        let ak = a.public_key();
        async move { tokio::time::timeout(Duration::from_secs(3), b.accept_from(ak)).await }
    });
    let conn = c.connect(b.public_key(), Some(b_addr)).await.unwrap();
    let closed = conn.closed().await;
    assert!(
        format!("{closed:?}").contains("not paired"),
        "unexpected close: {closed:?}"
    );
    assert!(
        acc.await.unwrap().is_err(),
        "accept_from must keep waiting for the paired peer"
    );
}

#[tokio::test]
async fn offline_peer_times_out_with_friendly_error() {
    let (a, _b) = two_nodes().await;
    let err = a.connect([9; 32], None).await.unwrap_err();
    assert!(matches!(err, NetError::Timeout | NetError::Unreachable));
    assert!(err.to_string().contains("Make sure their app is open"));
}

use yakluu_net::conntest;

#[tokio::test]
async fn full_test_reports_direct_and_positive_numbers() {
    let (a, b) = two_nodes().await;
    let b_addr = b.local_addr_for_tests().await;
    let srv = tokio::spawn({
        let b = b.clone();
        let ak = a.public_key();
        async move { conntest::serve_one(&b, ak).await }
    });
    let r = conntest::run(&a, b.public_key(), Some(b_addr), 1024 * 1024)
        .await
        .unwrap();
    srv.await.unwrap().unwrap();
    assert_eq!(r.path, PathKind::Direct);
    assert!(r.rtt_ms_median >= 0.0 && r.upload_mbps > 0.0 && r.download_mbps > 0.0);
    assert!(r.verdict.starts_with("Direct connection"));
}

#[tokio::test]
async fn server_dropping_mid_test_gives_clear_error() {
    let (a, b) = two_nodes().await;
    let b_addr = b.local_addr_for_tests().await;
    let ak = a.public_key();
    let bb = b.clone();
    tokio::spawn(async move {
        let conn = bb.accept_from(ak).await.unwrap();
        let (_s, mut r) = conn.accept_bi().await.unwrap();
        let mut buf = [0u8; 5];
        r.read_exact(&mut buf).await.ok(); // read the first ping, then vanish
        conn.close(0u32.into(), b"bye");
    });
    let err = conntest::run(&a, b.public_key(), Some(b_addr), 1024 * 1024)
        .await
        .unwrap_err();
    assert!(err.to_string().contains("Try again"), "got: {err}");
}

#[tokio::test]
async fn path_comes_from_the_tests_own_connection() {
    // Both people press Start: while A's test runs, B also connects to A and
    // then hangs up. A must still report the path of its own connection.
    let (a, b) = two_nodes().await;
    let (a_addr, b_addr) = (
        a.local_addr_for_tests().await,
        b.local_addr_for_tests().await,
    );
    let (ak, bk) = (a.public_key(), b.public_key());
    tokio::spawn({
        let b = b.clone();
        async move { conntest::serve_one(&b, ak).await }
    });
    tokio::spawn({
        let a = a.clone();
        async move {
            let incoming = a.accept_from(bk).await.unwrap();
            incoming.close(0u32.into(), b"done");
        }
    });
    tokio::spawn({
        let b = b.clone();
        async move {
            tokio::time::sleep(Duration::from_millis(30)).await;
            let c = b.connect(ak, Some(a_addr)).await.unwrap();
            let _ = c.closed().await;
        }
    });
    let r = conntest::run(&a, bk, Some(b_addr), 64 * 1024 * 1024)
        .await
        .unwrap();
    assert_eq!(r.path, PathKind::Direct);
}

#[tokio::test]
async fn retry_works_while_an_earlier_session_is_frozen() {
    let (a, b) = two_nodes().await;
    let b_addr = b.local_addr_for_tests().await;
    let (ak, bk) = (a.public_key(), b.public_key());
    tokio::spawn({
        let b = b.clone();
        async move { conntest::serve_forever(&b, ak).await }
    });
    // A first attempt that sends one ping and then freezes (no close).
    let frozen = a.connect(bk, Some(b_addr.clone())).await.unwrap();
    let (mut s, _r) = frozen.open_bi().await.unwrap();
    s.write_all(&[0x01, 0, 0, 0, 0]).await.unwrap();
    // The retry must be accepted and finish while the frozen one is still open.
    let r = tokio::time::timeout(
        Duration::from_secs(15),
        conntest::run(&a, bk, Some(b_addr), 1024 * 1024),
    )
    .await
    .expect("retry was not accepted while the first session was frozen");
    assert!(r.is_ok(), "{r:?}");
    drop(frozen);
}

use yakluu_net::CHAT_ALPN;

async fn chat_node(seed: u8) -> Node {
    Node::start_with(
        [seed; 32],
        NetMode::LocalOnlyForTests,
        vec![CHAT_ALPN.to_vec()],
    )
    .await
    .unwrap()
}

#[tokio::test]
async fn chat_alpn_connects() {
    let (a, b) = (chat_node(11).await, chat_node(12).await);
    let b_addr = b.local_addr_for_tests().await;
    let ak = a.public_key();
    let acc = tokio::spawn({
        let b = b.clone();
        async move { b.accept_known(move |k| *k == ak).await }
    });
    a.connect_alpn(b.public_key(), Some(b_addr), CHAT_ALPN)
        .await
        .unwrap();
    let (who, _conn) = acc.await.unwrap().unwrap();
    assert_eq!(who, ak);
}

#[tokio::test]
async fn accept_known_admits_listed_and_rejects_others() {
    let (a, b, c) = (
        chat_node(13).await,
        chat_node(14).await,
        chat_node(15).await,
    );
    let b_addr = b.local_addr_for_tests().await;
    let ak = a.public_key();
    let acc = tokio::spawn({
        let b = b.clone();
        async move { b.accept_known(move |k| *k == ak).await }
    });
    let rejected = c
        .connect_alpn(b.public_key(), Some(b_addr.clone()), CHAT_ALPN)
        .await
        .unwrap();
    assert!(format!("{:?}", rejected.closed().await).contains("not paired"));
    a.connect_alpn(b.public_key(), Some(b_addr), CHAT_ALPN)
        .await
        .unwrap();
    let (who, _conn) = acc.await.unwrap().unwrap();
    assert_eq!(who, ak);
}

const SIDE: &[u8] = b"yakluu/test-side/1";

#[tokio::test]
async fn side_route_gets_its_protocol_and_refuses_others() {
    use yakluu_net::CONNTEST_ALPN;
    let alpns = || vec![CONNTEST_ALPN.to_vec(), SIDE.to_vec()];
    let host = Node::start_with([1; 32], NetMode::LocalOnlyForTests, alpns())
        .await
        .unwrap();
    let phone = Node::start_with([2; 32], NetMode::LocalOnlyForTests, alpns())
        .await
        .unwrap();
    let stranger = Node::start_with([3; 32], NetMode::LocalOnlyForTests, alpns())
        .await
        .unwrap();
    let pk = phone.public_key();
    let mut side = host.route(SIDE, move |k| *k == pk);
    // The main accept loop keeps running for its own peers, as the messenger's does.
    let main = tokio::spawn({
        let host = host.clone();
        async move { tokio::time::timeout(Duration::from_secs(5), host.accept_from([9; 32])).await }
    });
    let addr = host.local_addr_for_tests().await;

    let conn = phone
        .connect_alpn(host.public_key(), Some(addr.clone()), SIDE)
        .await
        .unwrap();
    let (peer, got) = tokio::time::timeout(Duration::from_secs(5), side.recv())
        .await
        .unwrap()
        .unwrap();
    assert_eq!(peer, pk);
    assert_eq!(got.alpn(), SIDE);
    // Side connections don't replace chat connections in the node's own table.
    assert!(host.connection_for_tests(pk).is_none());

    let bad = stranger
        .connect_alpn(host.public_key(), Some(addr), SIDE)
        .await
        .unwrap();
    let closed = bad.closed().await;
    assert!(format!("{closed:?}").contains("not paired"), "{closed:?}");
    assert!(side.try_recv().is_err());
    assert!(
        main.await.unwrap().is_err(),
        "main loop must not have accepted anyone"
    );
    drop(conn);
}

#[tokio::test]
async fn connect_to_app_without_alpn_says_no_protocol() {
    let a = Node::start([1; 32], NetMode::LocalOnlyForTests)
        .await
        .unwrap();
    let b = Node::start_with(
        [2; 32],
        NetMode::LocalOnlyForTests,
        vec![yakluu_net::CHAT_ALPN.to_vec()],
    )
    .await
    .unwrap();
    let b_addr = b.local_addr_for_tests().await;
    tokio::spawn({
        let b = b.clone();
        async move {
            let _ = b.accept_known(|_| true).await;
        }
    });
    let err = tokio::time::timeout(
        Duration::from_secs(5),
        a.connect_alpn(b.public_key(), Some(b_addr), b"yakluu/call/1"),
    )
    .await
    .expect("fails fast")
    .unwrap_err();
    assert_eq!(err, NetError::NoProtocol);
}

#[tokio::test]
async fn a_stuck_stranger_keeps_nobody_out() {
    let (a, b) = two_nodes().await;
    let c = Node::start([3; 32], NetMode::LocalOnlyForTests)
        .await
        .unwrap();
    let b_addr = b.local_addr_for_tests().await;
    // Between C and B: only C's first packet gets through, and no answers.
    let hole = tokio::net::UdpSocket::bind("127.0.0.1:0").await.unwrap();
    let to_hole = TransportAddr::Ip(hole.local_addr().unwrap());
    let b_ip = b_addr
        .addrs
        .iter()
        .find_map(|x| match x {
            TransportAddr::Ip(ip) if ip.is_ipv4() => Some(ip.port()),
            _ => None,
        })
        .unwrap();
    let (got, first) = tokio::sync::oneshot::channel();
    tokio::spawn(async move {
        let mut buf = [0; 2048];
        let (n, _) = hole.recv_from(&mut buf).await.unwrap();
        hole.send_to(&buf[..n], ("127.0.0.1", b_ip)).await.unwrap();
        got.send(()).unwrap();
        std::future::pending::<()>().await;
    });
    tokio::spawn({
        let bk = b.public_key();
        let addr = EndpointAddr::from_parts(b_addr.id, [to_hole]);
        async move { c.connect(bk, Some(addr)).await.map(drop) }
    });
    let ak = a.public_key();
    let accepting = tokio::spawn({
        let b = b.clone();
        async move { b.accept_known(move |k| *k == ak).await.map(drop) }
    });
    first.await.unwrap();
    tokio::time::sleep(Duration::from_millis(300)).await;
    let conn = a.connect(b.public_key(), Some(b_addr)).await.unwrap();
    tokio::time::timeout(Duration::from_secs(3), accepting)
        .await
        .expect("A gets in while C is stuck")
        .unwrap()
        .unwrap();
    drop(conn);
}
