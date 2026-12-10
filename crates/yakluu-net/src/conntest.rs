//! The connection test: ping round trips, then upload and download throughput.
//!
//! Frames on one bidirectional stream (big-endian):
//! `0x01 Ping{seq u32}` → `0x02 Pong{seq u32}`;
//! `0x03 Upload{len u64}` + len bytes → `0x04 Ack`;
//! `0x05 Download{len u64}` → len bytes; `0x06 Bye`.

use std::time::{Duration, Instant};

use iroh::endpoint::{Connection, RecvStream, SendStream};
use iroh::EndpointAddr;
use serde::Serialize;

use crate::node::{path_of, NetError, Node, PathKind};

pub const DEFAULT_TEST_BYTES: usize = 8 * 1024 * 1024;

const PING: u8 = 0x01;
const PONG: u8 = 0x02;
const UPLOAD: u8 = 0x03;
const ACK: u8 = 0x04;
const DOWNLOAD: u8 = 0x05;
const BYE: u8 = 0x06;

const PING_COUNT: u32 = 20;
pub const PROBE_BYTES: usize = 256 * 1024;

const PHASE_TARGET: Duration = Duration::from_secs(4);

/// How many bytes to send in a throughput phase so it takes about 4 s at the
/// rate the probe measured, between `PROBE_BYTES` and `max`.
pub fn phase_len(probe_bytes: usize, probe_elapsed: Duration, max: usize) -> usize {
    let secs = probe_elapsed.as_secs_f64().max(1e-6);
    let bytes_per_sec = probe_bytes as f64 / secs;
    let target = (bytes_per_sec * PHASE_TARGET.as_secs_f64()) as usize;
    target.clamp(PROBE_BYTES, max.max(PROBE_BYTES))
}
const CHUNK: usize = 64 * 1024;
const SESSION_TIMEOUT: Duration = Duration::from_secs(60);
const LINGER: Duration = Duration::from_secs(5);
const DROPPED: &str = "Connection dropped during the test. Try again.";

#[derive(Serialize, Clone, Debug)]
pub struct TestReport {
    pub path: PathKind,
    pub rtt_ms_median: f64,
    pub upload_mbps: f64,
    pub download_mbps: f64,
    pub verdict: String,
}

fn dropped<E>(_: E) -> NetError {
    NetError::Io(DROPPED.into())
}

fn verdict(path: PathKind) -> &'static str {
    match path {
        PathKind::Direct => "Direct connection ✓ Calls and screen share can run at full 1080p60.",
        PathKind::Relay => {
            "Connected through the backup relay. Messages will work, but calls are limited to 720p."
        }
        PathKind::Mixed | PathKind::Unknown => "Partly direct. Run the test again in a minute.",
    }
}

fn mbps(bytes: usize, elapsed: Duration) -> f64 {
    let secs = elapsed.as_secs_f64().max(1e-6);
    bytes as f64 * 8.0 / secs / 1e6
}

async fn read_u8(r: &mut RecvStream) -> Result<u8, NetError> {
    let mut b = [0u8; 1];
    r.read_exact(&mut b).await.map_err(dropped)?;
    Ok(b[0])
}

async fn read_u32(r: &mut RecvStream) -> Result<u32, NetError> {
    let mut b = [0u8; 4];
    r.read_exact(&mut b).await.map_err(dropped)?;
    Ok(u32::from_be_bytes(b))
}

async fn read_u64(r: &mut RecvStream) -> Result<u64, NetError> {
    let mut b = [0u8; 8];
    r.read_exact(&mut b).await.map_err(dropped)?;
    Ok(u64::from_be_bytes(b))
}

async fn write(s: &mut SendStream, bytes: &[u8]) -> Result<(), NetError> {
    s.write_all(bytes).await.map_err(dropped)
}

async fn discard(r: &mut RecvStream, len: u64) -> Result<(), NetError> {
    let mut buf = vec![0u8; CHUNK];
    let mut left = len;
    while left > 0 {
        let n = left.min(CHUNK as u64) as usize;
        r.read_exact(&mut buf[..n]).await.map_err(dropped)?;
        left -= n as u64;
    }
    Ok(())
}

async fn send_zeros(s: &mut SendStream, len: u64) -> Result<(), NetError> {
    let buf = vec![0u8; CHUNK];
    let mut left = len;
    while left > 0 {
        let n = left.min(CHUNK as u64) as usize;
        write(s, &buf[..n]).await?;
        left -= n as u64;
    }
    Ok(())
}

/// Accepts one connection from `peer` and answers one test session.
pub async fn serve_one(node: &Node, peer: [u8; 32]) -> Result<(), NetError> {
    let conn = node.accept_from(peer).await?;
    serve_conn(conn).await
}

/// Answers test sessions from `peer` forever. Each session runs in its own task,
/// so a frozen or abandoned session never blocks a retry.
pub async fn serve_forever(node: &Node, peer: [u8; 32]) {
    loop {
        match node.accept_paired(peer).await {
            Ok(conn) => {
                tokio::spawn(async move {
                    let _ = serve_conn(conn).await;
                });
            }
            Err(_) => tokio::time::sleep(Duration::from_millis(200)).await,
        }
    }
}

async fn serve_conn(conn: Connection) -> Result<(), NetError> {
    let result = tokio::time::timeout(SESSION_TIMEOUT, serve_session(&conn))
        .await
        .map_err(|_| NetError::TooSlow)
        .and_then(|r| r);
    // Let the client read our last bytes and close first.
    let _ = tokio::time::timeout(LINGER, conn.closed()).await;
    result
}

async fn serve_session(conn: &Connection) -> Result<(), NetError> {
    let (mut send, mut recv) = conn.accept_bi().await.map_err(dropped)?;
    loop {
        match read_u8(&mut recv).await? {
            PING => {
                let seq = read_u32(&mut recv).await?;
                let mut frame = vec![PONG];
                frame.extend_from_slice(&seq.to_be_bytes());
                write(&mut send, &frame).await?;
            }
            UPLOAD => {
                let len = read_u64(&mut recv).await?;
                discard(&mut recv, len).await?;
                write(&mut send, &[ACK]).await?;
            }
            DOWNLOAD => {
                let len = read_u64(&mut recv).await?;
                send_zeros(&mut send, len).await?;
            }
            BYE => break,
            _ => return Err(NetError::Io("Unexpected data from your partner.".into())),
        }
    }
    send.finish().map_err(dropped)?;
    Ok(())
}

/// Connects to `peer` and runs the whole test, sending and receiving `bytes` each way.
pub async fn run(
    node: &Node,
    peer: [u8; 32],
    addr_hint: Option<EndpointAddr>,
    bytes: usize,
) -> Result<TestReport, NetError> {
    let conn = node.connect(peer, addr_hint).await?;
    let measured = tokio::time::timeout(SESSION_TIMEOUT, run_session(&conn, bytes))
        .await
        .map_err(|_| NetError::TooSlow)
        .and_then(|r| r);
    let path = path_of(&conn);
    conn.close(0u32.into(), b"done");
    let (rtt_ms_median, upload_mbps, download_mbps) = measured?;
    Ok(TestReport {
        path,
        rtt_ms_median,
        upload_mbps,
        download_mbps,
        verdict: verdict(path).to_string(),
    })
}

async fn run_session(conn: &Connection, bytes: usize) -> Result<(f64, f64, f64), NetError> {
    let (mut send, mut recv) = conn.open_bi().await.map_err(dropped)?;

    let mut rtts = Vec::with_capacity(PING_COUNT as usize);
    for seq in 0..PING_COUNT {
        let mut frame = vec![PING];
        frame.extend_from_slice(&seq.to_be_bytes());
        let t = Instant::now();
        write(&mut send, &frame).await?;
        if read_u8(&mut recv).await? != PONG || read_u32(&mut recv).await? != seq {
            return Err(NetError::Io("Unexpected data from your partner.".into()));
        }
        rtts.push(t.elapsed().as_secs_f64() * 1000.0);
    }
    rtts.sort_by(f64::total_cmp);
    let rtt_median = rtts[rtts.len() / 2];

    let probe = PROBE_BYTES.min(bytes);
    let probe_up = upload(&mut send, &mut recv, probe).await?;
    let up_len = phase_len(probe, probe_up, bytes);
    let upload_mbps = mbps(up_len, upload(&mut send, &mut recv, up_len).await?);

    let probe_down = download(&mut send, &mut recv, probe).await?;
    let down_len = phase_len(probe, probe_down, bytes);
    let download_mbps = mbps(down_len, download(&mut send, &mut recv, down_len).await?);

    write(&mut send, &[BYE]).await?;
    send.finish().map_err(dropped)?;
    // Wait for the server to finish its side so nothing is cut off.
    recv.read_to_end(1024).await.map_err(dropped)?;
    Ok((rtt_median, upload_mbps, download_mbps))
}

/// Sends `len` bytes and returns how long until the server acknowledged them.
async fn upload(
    send: &mut SendStream,
    recv: &mut RecvStream,
    len: usize,
) -> Result<Duration, NetError> {
    let mut frame = vec![UPLOAD];
    frame.extend_from_slice(&(len as u64).to_be_bytes());
    write(send, &frame).await?;
    let t = Instant::now();
    send_zeros(send, len as u64).await?;
    if read_u8(recv).await? != ACK {
        return Err(NetError::Io("Unexpected data from your partner.".into()));
    }
    Ok(t.elapsed())
}

/// Asks for `len` bytes and returns how long they took to arrive.
async fn download(
    send: &mut SendStream,
    recv: &mut RecvStream,
    len: usize,
) -> Result<Duration, NetError> {
    let mut frame = vec![DOWNLOAD];
    frame.extend_from_slice(&(len as u64).to_be_bytes());
    let t = Instant::now();
    write(send, &frame).await?;
    discard(recv, len as u64).await?;
    Ok(t.elapsed())
}

#[cfg(test)]
mod tests {
    use super::*;

    const KIB: usize = 1024;

    #[test]
    fn phase_len_targets_four_seconds() {
        // 256 KiB in 1 s → about 1 MiB for a 4 s phase.
        assert_eq!(
            phase_len(256 * KIB, Duration::from_secs(1), 8 * 1024 * KIB),
            1024 * KIB
        );
    }

    #[test]
    fn phase_len_is_capped_by_max() {
        assert_eq!(
            phase_len(256 * KIB, Duration::from_millis(1), 8 * 1024 * KIB),
            8 * 1024 * KIB
        );
    }

    #[test]
    fn phase_len_never_below_probe_size() {
        assert_eq!(
            phase_len(256 * KIB, Duration::from_secs(60), 8 * 1024 * KIB),
            PROBE_BYTES
        );
    }

    #[test]
    fn slow_link_message_is_not_unreachable() {
        let msg = NetError::TooSlow.to_string();
        assert!(msg.contains("too slow"));
        assert!(!msg.contains("Make sure their app is open"));
    }
}
