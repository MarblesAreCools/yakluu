//! The encrypted file store for attachments.

use std::collections::HashSet;
use std::io::Cursor;

use yakluu_core::media::{MediaError, MediaStore, CHUNK};

const KEY: [u8; 32] = [7; 32];

fn bytes(n: usize) -> Vec<u8> {
    (0..n).map(|i| (i * 31 % 251) as u8).collect()
}

fn hash(b: &[u8]) -> [u8; 32] {
    *blake3::hash(b).as_bytes()
}

#[test]
fn media_roundtrip_and_ranges() {
    let dir = tempfile::tempdir().unwrap();
    let m = MediaStore::open(dir.path(), &KEY).unwrap();
    for (i, n) in [0, 1, CHUNK, CHUNK + 1, 300 * 1024].into_iter().enumerate() {
        let id = [i as u8; 16];
        let data = bytes(n);
        let (size, h) = m.import(&id, &mut Cursor::new(&data)).unwrap();
        assert_eq!((size, h), (n as u64, hash(&data)), "size {n}");
        assert_eq!(m.len(&id), Some(n as u64));
        assert_eq!(m.read(&id, 0, n as u64).unwrap(), data);
        // Ranges across chunk borders, and past the end (clamped).
        for (s, e) in [
            (0, 10),
            (CHUNK - 5, CHUNK + 5),
            (n.saturating_sub(3), n + 100),
        ] {
            let (s, e) = (s.min(n), e);
            assert_eq!(
                m.read(&id, s as u64, e as u64).unwrap(),
                data[s..e.min(n)],
                "{n}: {s}..{e}"
            );
        }
    }
    assert!(matches!(m.read(&[99; 16], 0, 1), Err(MediaError::NotFound)));
}

#[test]
fn media_file_is_not_plaintext() {
    let dir = tempfile::tempdir().unwrap();
    let m = MediaStore::open(dir.path(), &KEY).unwrap();
    let secret = b"a very private photo, honestly".repeat(100);
    m.import(&[1; 16], &mut Cursor::new(&secret)).unwrap();
    for f in std::fs::read_dir(dir.path()).unwrap() {
        let raw = std::fs::read(f.unwrap().path()).unwrap();
        assert!(!raw.windows(14).any(|w| w == b"a very private"));
    }
}

#[test]
fn media_wrong_key_fails() {
    let dir = tempfile::tempdir().unwrap();
    MediaStore::open(dir.path(), &KEY)
        .unwrap()
        .import(&[1; 16], &mut Cursor::new(bytes(100)))
        .unwrap();
    let other = MediaStore::open(dir.path(), &[8; 32]).unwrap();
    assert!(matches!(
        other.read(&[1; 16], 0, 10),
        Err(MediaError::Damaged)
    ));
}

#[test]
fn writer_resumes_at_chunk_boundary() {
    let dir = tempfile::tempdir().unwrap();
    let m = MediaStore::open(dir.path(), &KEY).unwrap();
    let id = [3; 16];
    let data = bytes(150 * 1024);
    {
        let mut w = m.writer(&id).unwrap();
        assert_eq!(w.offset(), 0);
        w.write(&data[..150 * 1024 - 7]).unwrap();
        // Dropped without finishing (connection lost): only whole chunks stay.
    }
    assert_eq!(m.stored(&id), 2 * CHUNK as u64);
    assert_eq!(m.len(&id), None, "not complete");
    let mut w = m.writer(&id).unwrap();
    assert_eq!(w.offset(), 2 * CHUNK as u64);
    w.write(&data[2 * CHUNK..]).unwrap();
    w.finish(data.len() as u64, hash(&data)).unwrap();
    assert_eq!(m.read(&id, 0, data.len() as u64).unwrap(), data);
}

#[test]
fn finish_mismatch_deletes() {
    let dir = tempfile::tempdir().unwrap();
    let m = MediaStore::open(dir.path(), &KEY).unwrap();
    let data = bytes(1000);
    let mut w = m.writer(&[4; 16]).unwrap();
    w.write(&data).unwrap();
    assert!(matches!(w.finish(1000, [0; 32]), Err(MediaError::Mismatch)));
    assert_eq!(m.stored(&[4; 16]), 0);
    assert_eq!(m.len(&[4; 16]), None);
    // A wrong size is a mismatch too.
    let mut w = m.writer(&[4; 16]).unwrap();
    w.write(&data).unwrap();
    assert!(matches!(
        w.finish(999, hash(&data)),
        Err(MediaError::Mismatch)
    ));
}

#[test]
fn import_refuses_over_limit() {
    let dir = tempfile::tempdir().unwrap();
    let m = MediaStore::open(dir.path(), &KEY).unwrap().with_limit(1000);
    assert!(matches!(
        m.import(&[5; 16], &mut Cursor::new(bytes(1001))),
        Err(MediaError::TooLarge)
    ));
    assert_eq!(m.stored(&[5; 16]), 0);
    assert!(m.import(&[5; 16], &mut Cursor::new(bytes(1000))).is_ok());
    // A writer can't take more than the limit either.
    let mut w = m.writer(&[6; 16]).unwrap();
    assert!(matches!(w.write(&bytes(1001)), Err(MediaError::TooLarge)));
}

#[test]
fn sweep_removes_orphans() {
    let dir = tempfile::tempdir().unwrap();
    let m = MediaStore::open(dir.path(), &KEY).unwrap();
    m.import(&[1; 16], &mut Cursor::new(bytes(10))).unwrap();
    m.import(&[2; 16], &mut Cursor::new(bytes(10))).unwrap();
    m.writer(&[3; 16])
        .unwrap()
        .write(&bytes(2 * CHUNK))
        .unwrap();
    std::fs::write(dir.path().join("not-ours.txt"), b"x").unwrap();
    m.sweep(&HashSet::from([[1; 16]]));
    assert_eq!(m.len(&[1; 16]), Some(10));
    assert_eq!(m.len(&[2; 16]), None);
    assert_eq!(m.stored(&[3; 16]), 0);
    assert!(
        dir.path().join("not-ours.txt").exists(),
        "only our files are touched"
    );
    m.remove(&[1; 16]);
    assert_eq!(m.len(&[1; 16]), None);
}

#[test]
fn cut_file_is_damaged() {
    let dir = tempfile::tempdir().unwrap();
    let m = MediaStore::open(dir.path(), &KEY).unwrap();
    let data = bytes(3 * CHUNK + 100);
    m.import(&[1; 16], &mut Cursor::new(&data)).unwrap();
    let path = dir.path().join(hex::encode([1u8; 16]));
    let len = std::fs::metadata(&path).unwrap().len();
    // Drop the last piece: the file now ends on a whole piece.
    std::fs::OpenOptions::new()
        .write(true)
        .open(&path)
        .unwrap()
        .set_len(len - 116)
        .unwrap();
    assert_eq!(m.len(&[1; 16]), None);
    assert!(m.read(&[1; 16], 0, 10).is_err());
}

#[test]
fn adopt_moves_a_file_between_stores() {
    let dir = tempfile::tempdir().unwrap();
    let staging = MediaStore::open(&dir.path().join("staging"), &[7; 32]).unwrap();
    let media = MediaStore::open(&dir.path().join("media"), &[7; 32]).unwrap();
    let id = [3u8; 16];
    let data: Vec<u8> = (0..200_000u32).map(|i| (i % 251) as u8).collect();
    staging.import(&id, &mut data.as_slice()).unwrap();
    media.adopt(&staging, &id).unwrap();
    assert_eq!(staging.len(&id), None);
    assert_eq!(media.read(&id, 0, u64::MAX).unwrap(), data);
    // Nothing to move: an error, and nothing appears.
    assert!(media.adopt(&staging, &[4u8; 16]).is_err());
    assert_eq!(media.len(&[4u8; 16]), None);
}

#[test]
fn sweep_waits_while_a_file_is_held() {
    // Sending: the file moves into media first, then its message is saved. A sweep
    // in between must not see a file that no message keeps yet.
    let dir = tempfile::tempdir().unwrap();
    let staging = MediaStore::open(&dir.path().join("staging"), &KEY).unwrap();
    let media = std::sync::Arc::new(MediaStore::open(&dir.path().join("media"), &KEY).unwrap());
    let id = [5u8; 16];
    staging.import(&id, &mut Cursor::new(bytes(1000))).unwrap();
    let keep = std::sync::Arc::new(std::sync::Mutex::new(HashSet::new()));

    let guard = media.hold();
    media.adopt(&staging, &id).unwrap();
    let sweeper = {
        let (media, keep) = (media.clone(), keep.clone());
        std::thread::spawn(move || media.sweep_with(|| Some(keep.lock().unwrap().clone())))
    };
    std::thread::sleep(std::time::Duration::from_millis(200));
    keep.lock().unwrap().insert(id); // The message is saved.
    drop(guard);
    sweeper.join().unwrap();
    assert_eq!(media.len(&id), Some(1000));
}
