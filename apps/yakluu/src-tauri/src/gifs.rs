//! GIFs: searching the GIF service (KLIPY, in the Tenor v2 format), and the
//! favorites and uploads kept on this computer for the picker.

use std::collections::{HashMap, VecDeque};
use std::sync::Mutex;

use base64::Engine;
use serde::Serialize;
use tauri::{AppHandle, State};

use crate::commands::blocking;
use yakluu_core::media::MediaStore;
use yakluu_core::{now_ms, AttId, Attachment, GifKind, SavedGif, Store};

use crate::core::AppCore;
use crate::extras;
use crate::media::{att_from_hex, find, not_found, serve, sniff, thumbnail, Reply, Staged};
use crate::net::Fetch;

/// Biggest GIF sent from the picker or kept as a favorite or upload.
pub const MAX_GIF: usize = 10 * 1024 * 1024;
/// Biggest search thumbnail shown.
const MAX_GIF_THUMB: usize = 300 * 1024;
/// Biggest search answer read.
const MAX_ANSWER: usize = 2 * 1024 * 1024;
/// Results per page.
const PER_PAGE: u32 = 24;
/// Search results remembered for picking.
const KEEP_HITS: usize = 500;
const API: &str = "https://api.klipy.com/v2/";

const NOT_SET_UP: &str = "GIF search isn't set up in this version.";
const OFF: &str = "GIF search is off.";
const SEARCH_FAILED: &str = "Couldn't reach the GIF service. Try again.";
const GONE: &str = "That GIF is no longer available. Search again.";
const NO_DOWNLOAD: &str = "Couldn't download that GIF. Try another one.";
const ONLY_GIFS: &str = "Only GIF files can be added here.";
const ONLY_GIF_FAVORITES: &str = "Only GIFs can be added to favorites.";

/// One size of a GIF on the service.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Format {
    pub url: String,
    pub width: u32,
    pub height: u32,
    /// Bytes, if the service said.
    pub size: Option<u64>,
}

/// A search result.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GifHit {
    pub id: String,
    pub title: String,
    /// For the picker.
    pub small: Option<Format>,
    /// For sending, largest first.
    pub full: Vec<Format>,
}

fn format(v: &serde_json::Value) -> Option<Format> {
    let url = v.get("url")?.as_str()?.to_string();
    if !crate::net::allowed_url(&url) {
        return None;
    }
    let dims = v.get("dims").and_then(|d| d.as_array());
    let dim = |i: usize| {
        dims.and_then(|d| d.get(i))
            .and_then(|n| n.as_u64())
            .unwrap_or(0) as u32
    };
    Some(Format {
        url,
        width: dim(0),
        height: dim(1),
        size: v.get("size").and_then(|n| n.as_u64()).filter(|n| *n > 0),
    })
}

/// Reads a Tenor-v2-shaped answer, skipping anything malformed. Also the next page's key.
pub fn parse_results(json: &[u8]) -> (Vec<GifHit>, Option<String>) {
    let Ok(v) = serde_json::from_slice::<serde_json::Value>(json) else {
        return (vec![], None);
    };
    let next = v
        .get("next")
        .and_then(|n| n.as_str())
        .filter(|n| !n.is_empty() && *n != "0")
        .map(str::to_string);
    let Some(items) = v.get("results").and_then(|r| r.as_array()) else {
        return (vec![], None);
    };
    let mut hits = Vec::new();
    for item in items {
        let id = match item.get("id") {
            Some(serde_json::Value::String(s)) if !s.is_empty() => s.clone(),
            Some(serde_json::Value::Number(n)) => n.to_string(),
            _ => continue,
        };
        let Some(formats) = item.get("media_formats").and_then(|m| m.as_object()) else {
            continue;
        };
        let get = |name: &str| formats.get(name).and_then(format);
        let full: Vec<Format> = ["gif", "mediumgif", "tinygif", "nanogif"]
            .iter()
            .filter_map(|n| get(n))
            .collect();
        let small = get("tinygif").or_else(|| get("nanogif"));
        if full.is_empty() || small.is_none() {
            continue;
        }
        let text = |k: &str| {
            item.get(k)
                .and_then(|t| t.as_str())
                .map(str::trim)
                .filter(|t| !t.is_empty())
        };
        let title = text("title")
            .or_else(|| text("content_description"))
            .unwrap_or("GIF")
            .chars()
            .take(100)
            .collect();
        hits.push(GifHit {
            id,
            title,
            small,
            full,
        });
    }
    (hits, next)
}

/// The address for trending GIFs (empty query) or a search.
pub fn search_url(key: &str, query: &str, pos: Option<&str>) -> String {
    let query = query.trim();
    let mut u = reqwest::Url::parse(API)
        .and_then(|b| {
            b.join(if query.is_empty() {
                "featured"
            } else {
                "search"
            })
        })
        .expect("fixed address");
    {
        let mut q = u.query_pairs_mut();
        q.append_pair("key", key);
        if !query.is_empty() {
            q.append_pair("q", query);
        }
        q.append_pair("client_key", "yakluu");
        q.append_pair("limit", &PER_PAGE.to_string());
        q.append_pair("media_filter", "gif,mediumgif,tinygif,nanogif");
        q.append_pair("contentfilter", "medium");
        if let Some(p) = pos.filter(|p| !p.is_empty()) {
            q.append_pair("pos", p);
        }
    }
    u.to_string()
}

/// The GIF's bytes: the biggest size that fits, falling back to smaller ones.
pub async fn download(f: &dyn Fetch, hit: &GifHit) -> Result<Vec<u8>, String> {
    for fmt in &hit.full {
        if fmt.size.is_some_and(|s| s > MAX_GIF as u64) {
            continue;
        }
        if let Ok(got) = f.get(&fmt.url, MAX_GIF).await {
            if got.complete && sniff(&got.body) == "image/gif" {
                return Ok(got.body);
            }
        }
    }
    Err(NO_DOWNLOAD.into())
}

/// Search results remembered so a pick can find its GIF.
#[derive(Default)]
pub struct Gifs(Mutex<VecDeque<GifHit>>);

impl Gifs {
    fn remember(&self, hits: &[GifHit]) {
        let mut kept = self.0.lock().unwrap();
        kept.retain(|k| hits.iter().all(|h| h.id != k.id));
        kept.extend(hits.iter().cloned());
        let over = kept.len().saturating_sub(KEEP_HITS);
        kept.drain(..over);
    }

    fn get(&self, id: &str) -> Option<GifHit> {
        self.0.lock().unwrap().iter().find(|h| h.id == id).cloned()
    }
}

#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct GifResult {
    pub id: String,
    pub title: String,
    /// A data URL of the small animated version.
    pub thumb: String,
    pub width: u32,
    pub height: u32,
}

#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct GifPage {
    pub results: Vec<GifResult>,
    pub next: Option<String>,
}

#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct SavedGifView {
    pub id: String,
    pub name: String,
    pub width: Option<u32>,
    pub height: Option<u32>,
}

fn saved_view(g: &SavedGif) -> SavedGifView {
    SavedGifView {
        id: hex::encode(g.id),
        name: g.name.clone(),
        width: g.width,
        height: g.height,
    }
}

fn data_url(bytes: &[u8]) -> Option<String> {
    let mime = sniff(bytes);
    matches!(
        mime.as_str(),
        "image/gif" | "image/webp" | "image/png" | "image/jpeg"
    )
    .then(|| {
        format!(
            "data:{mime};base64,{}",
            base64::engine::general_purpose::STANDARD.encode(bytes)
        )
    })
}

pub async fn search_impl(
    core: &AppCore,
    query: &str,
    pos: Option<&str>,
) -> Result<GifPage, String> {
    let r = core.running()?;
    let key = r.gif_key().ok_or(NOT_SET_UP)?;
    if !extras::is_on(&r.store, extras::GIF_SEARCH) {
        return Err(OFF.into());
    }
    let fetch = r.fetcher();
    let answer = fetch
        .get(&search_url(&key, query, pos), MAX_ANSWER)
        .await
        .map_err(|_| SEARCH_FAILED.to_string())?;
    if !answer.complete {
        return Err(SEARCH_FAILED.into());
    }
    let (hits, next) = parse_results(&answer.body);
    r.gifs.remember(&hits);
    let mut tasks = tokio::task::JoinSet::new();
    for (i, hit) in hits.iter().enumerate() {
        let (f, small) = (fetch.clone(), hit.small.clone());
        tasks.spawn(async move {
            let small = small?;
            let got = f.get(&small.url, MAX_GIF_THUMB).await.ok()?;
            got.complete.then_some(())?;
            Some((i, data_url(&got.body)?))
        });
    }
    let mut thumbs = HashMap::new();
    while let Some(done) = tasks.join_next().await {
        if let Ok(Some((i, url))) = done {
            thumbs.insert(i, url);
        }
    }
    let results = hits
        .iter()
        .enumerate()
        .filter_map(|(i, h)| {
            let size = &h.full[0];
            Some(GifResult {
                id: h.id.clone(),
                title: h.title.clone(),
                thumb: thumbs.remove(&i)?,
                width: size.width,
                height: size.height,
            })
        })
        .collect();
    Ok(GifPage { results, next })
}

fn file_name(title: &str) -> String {
    let base: String = title
        .chars()
        .filter(|c| !matches!(c, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|'))
        .take(60)
        .collect();
    let base = base.trim();
    format!("{}.gif", if base.is_empty() { "GIF" } else { base })
}

async fn download_hit(core: &AppCore, id: &str) -> Result<(GifHit, Vec<u8>), String> {
    let r = core.running()?;
    let hit = r.gifs.get(id).ok_or(GONE)?;
    let fetch = r.fetcher();
    let bytes = download(fetch.as_ref(), &hit).await?;
    Ok((hit, bytes))
}

pub async fn pick_impl(core: &AppCore, id: &str) -> Result<Staged, String> {
    let (hit, bytes) = download_hit(core, id).await?;
    core.running()?
        .staging
        .stage_bytes(&file_name(&hit.title), &bytes)
}

/// One save at a time, so two saves of the same GIF can't both miss each other.
static KEEPING: Mutex<()> = Mutex::new(());

/// Keeps a GIF for the picker (once per kind: the same bytes give the same one).
fn keep(core: &AppCore, kind: GifKind, name: &str, bytes: &[u8]) -> Result<SavedGifView, String> {
    let r = core.running()?;
    let _one = KEEPING.lock().unwrap_or_else(|e| e.into_inner());
    let hash = *blake3::hash(bytes).as_bytes();
    let err = |e: yakluu_core::store::StoreError| e.to_string();
    if let Some(g) = r.store.saved_gif_by_hash(kind, &hash).map_err(err)? {
        if r.gif_files.len(&g.id) == Some(g.size) {
            return Ok(saved_view(&g));
        }
        r.store.remove_saved_gif(&g.id).map_err(err)?;
    }
    let id: AttId = rand::random();
    let (size, hash) = r
        .gif_files
        .import(&id, &mut std::io::Cursor::new(bytes))
        .map_err(|_| "Couldn't keep that GIF. Try again.".to_string())?;
    let dims = thumbnail(bytes);
    let g = SavedGif {
        id,
        kind,
        name: yakluu_core::clean_file_name(name),
        size,
        hash,
        width: dims.as_ref().map(|t| t.width),
        height: dims.as_ref().map(|t| t.height),
        added: now_ms(),
    };
    if let Err(e) = r.store.save_gif(&g) {
        r.gif_files.remove(&id);
        return Err(e.to_string());
    }
    Ok(saved_view(&g))
}

pub async fn favorite_hit_impl(core: &AppCore, id: &str) -> Result<SavedGifView, String> {
    let (hit, bytes) = download_hit(core, id).await?;
    keep(core, GifKind::Favorite, &file_name(&hit.title), &bytes)
}

pub fn favorite_att_impl(core: &AppCore, msg: &str, att: &str) -> Result<SavedGifView, String> {
    let r = core.running()?;
    let msg_id = crate::commands::id_from_hex(msg)?;
    let (_, a) = find(&r.store, &msg_id, &att_from_hex(att)?)?;
    if a.mime != "image/gif" {
        return Err(ONLY_GIF_FAVORITES.into());
    }
    if a.size > MAX_GIF as u64 || r.media.len(&a.id) != Some(a.size) {
        return Err("That GIF can't be added (it isn't all here, or it's over 10 MB).".into());
    }
    let bytes = r
        .media
        .read(&a.id, 0, a.size)
        .map_err(|_| "Couldn't read that GIF.".to_string())?;
    if sniff(&bytes) != "image/gif" {
        return Err(ONLY_GIF_FAVORITES.into());
    }
    keep(core, GifKind::Favorite, &a.name, &bytes)
}

pub fn upload_impl(core: &AppCore, paths: &[String]) -> Result<Vec<SavedGifView>, String> {
    let mut files = Vec::new();
    for p in paths {
        let path = std::path::Path::new(p);
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        let shown = yakluu_core::clean_file_name(&name);
        let meta = std::fs::metadata(path).map_err(|_| format!("Couldn't read “{shown}”."))?;
        if meta.len() > MAX_GIF as u64 {
            return Err(format!("“{shown}” is bigger than 10 MB."));
        }
        let bytes = std::fs::read(path).map_err(|_| format!("Couldn't read “{shown}”."))?;
        if sniff(&bytes) != "image/gif" {
            return Err(ONLY_GIFS.into());
        }
        files.push((name, bytes));
    }
    files
        .iter()
        .map(|(name, bytes)| keep(core, GifKind::Upload, name, bytes))
        .collect()
}

fn kind_of(kind: &str) -> Result<GifKind, String> {
    match kind {
        "favorite" => Ok(GifKind::Favorite),
        "upload" => Ok(GifKind::Upload),
        _ => Err("Unknown kind of GIF.".into()),
    }
}

pub fn saved_impl(core: &AppCore, kind: &str) -> Result<Vec<SavedGifView>, String> {
    let r = core.running()?;
    let list = r
        .store
        .saved_gifs(kind_of(kind)?)
        .map_err(|e| e.to_string())?;
    Ok(list.iter().map(saved_view).collect())
}

pub fn remove_impl(core: &AppCore, id: &str) -> Result<(), String> {
    let r = core.running()?;
    let id = att_from_hex(id)?;
    r.store.remove_saved_gif(&id).map_err(|e| e.to_string())?;
    r.gif_files.remove(&id);
    Ok(())
}

pub fn send_saved_impl(core: &AppCore, id: &str) -> Result<Staged, String> {
    let r = core.running()?;
    let g = r
        .store
        .saved_gif(&att_from_hex(id)?)
        .map_err(|e| e.to_string())?
        .ok_or("That GIF is no longer saved.")?;
    let bytes = r
        .gif_files
        .read(&g.id, 0, g.size)
        .map_err(|_| "Couldn't read that GIF.".to_string())?;
    r.staging.stage_bytes(&g.name, &bytes)
}

/// Answers `yakluu-media://…/saved/<id>` with a saved GIF.
pub fn respond_saved(files: &MediaStore, store: &Store, path: &str, range: Option<&str>) -> Reply {
    let Some(id) = path
        .trim_matches('/')
        .strip_prefix("saved/")
        .and_then(|h| hex::decode(h).ok())
        .and_then(|b| AttId::try_from(b).ok())
    else {
        return not_found();
    };
    let Some(g) = store.saved_gif(&id).ok().flatten() else {
        return not_found();
    };
    if files.len(&g.id) != Some(g.size) {
        return not_found();
    }
    let a = Attachment {
        id: g.id,
        name: g.name,
        mime: "image/gif".into(),
        size: g.size,
        hash: g.hash,
        thumb: None,
        width: g.width,
        height: g.height,
        duration_ms: None,
    };
    let headers = vec![
        ("X-Content-Type-Options", "nosniff".to_string()),
        ("Cache-Control", "no-store".to_string()),
    ];
    serve(files, &a, headers, range)
}

// ---- Commands -------------------------------------------------------------

#[tauri::command]
pub async fn gif_search(
    core: State<'_, AppCore>,
    query: String,
    pos: Option<String>,
) -> Result<GifPage, String> {
    search_impl(&core, &query, pos.as_deref()).await
}

#[tauri::command]
pub async fn gif_pick(core: State<'_, AppCore>, id: String) -> Result<Staged, String> {
    pick_impl(&core, &id).await
}

#[tauri::command]
pub async fn gif_favorite_hit(
    core: State<'_, AppCore>,
    id: String,
) -> Result<SavedGifView, String> {
    favorite_hit_impl(&core, &id).await
}

// These read and write whole files: off the window's thread.
#[tauri::command]
pub async fn gif_favorite_att(
    app: AppHandle,
    msg: String,
    att: String,
) -> Result<SavedGifView, String> {
    blocking(app, move |core| favorite_att_impl(core, &msg, &att)).await
}

#[tauri::command]
pub async fn gif_upload(app: AppHandle, paths: Vec<String>) -> Result<Vec<SavedGifView>, String> {
    blocking(app, move |core| upload_impl(core, &paths)).await
}

#[tauri::command]
pub fn gif_saved(core: State<'_, AppCore>, kind: String) -> Result<Vec<SavedGifView>, String> {
    saved_impl(&core, &kind)
}

#[tauri::command]
pub async fn gif_remove(app: AppHandle, id: String) -> Result<(), String> {
    blocking(app, move |core| remove_impl(core, &id)).await
}

#[tauri::command]
pub async fn gif_send_saved(app: AppHandle, id: String) -> Result<Staged, String> {
    blocking(app, move |core| send_saved_impl(core, &id)).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::net::tests::FakeFetch;
    use std::sync::Arc;
    use yakluu_net::{MemoryStore, NetMode};

    pub fn gif_bytes(w: u16, h: u16) -> Vec<u8> {
        let mut out = Vec::new();
        {
            let mut enc = image::codecs::gif::GifEncoder::new(&mut out);
            let frame = image::Frame::new(image::RgbaImage::from_pixel(
                w as u32,
                h as u32,
                image::Rgba([0, 200, 0, 255]),
            ));
            enc.encode_frames(vec![frame.clone(), frame]).unwrap();
        }
        out
    }

    const SEARCH: &str = r#"{
        "results": [
            {"id": "1", "title": "", "content_description": "Happy cat",
             "media_formats": {
                "gif": {"url": "https://g.test/1.gif", "dims": [400, 300], "size": 20000000},
                "mediumgif": {"url": "https://g.test/1m.gif", "dims": [200, 150], "size": 900},
                "tinygif": {"url": "https://g.test/1t.gif", "dims": [100, 75], "size": 300}}},
            {"id": "2", "media_formats": {}},
            {"title": "no id", "media_formats": {"gif": {"url": "https://g.test/x.gif"}}},
            {"id": "3", "title": "Dog", "media_formats": {
                "gif": {"url": "https://g.test/3.gif", "dims": [10, 10]},
                "nanogif": {"url": "https://g.test/3n.gif", "dims": [5, 5]}}},
            "junk"
        ],
        "next": "abc"
    }"#;

    #[test]
    fn whats_on_screen_can_be_picked() {
        let gifs = Gifs::default();
        let page = |from: usize| -> Vec<GifHit> {
            let hit = |i: usize| GifHit {
                id: i.to_string(),
                title: String::new(),
                small: None,
                full: vec![],
            };
            (from..from + 30).map(hit).collect()
        };
        for p in 0..40 {
            gifs.remember(&page(p * 30));
            // Scrolled up a little, and shown again.
            gifs.remember(&page(p * 30));
            for i in (p * 30).saturating_sub(300)..p * 30 + 30 {
                assert!(gifs.get(&i.to_string()).is_some(), "{i} after page {p}");
            }
        }
        assert_eq!(gifs.get("0"), None);
    }

    #[test]
    fn parse_results_reads_tenor_v2_shape() {
        let (hits, next) = parse_results(SEARCH.as_bytes());
        assert_eq!(next.as_deref(), Some("abc"));
        assert_eq!(hits.len(), 2);
        assert_eq!(hits[0].id, "1");
        assert_eq!(hits[0].title, "Happy cat");
        assert_eq!(hits[0].small.as_ref().unwrap().url, "https://g.test/1t.gif");
        let full: Vec<_> = hits[0].full.iter().map(|f| f.url.as_str()).collect();
        assert_eq!(
            full,
            [
                "https://g.test/1.gif",
                "https://g.test/1m.gif",
                "https://g.test/1t.gif"
            ]
        );
        assert_eq!((hits[0].full[0].width, hits[0].full[0].height), (400, 300));
        assert_eq!(hits[1].title, "Dog");
        assert_eq!(hits[1].small.as_ref().unwrap().url, "https://g.test/3n.gif");
    }

    #[test]
    fn parse_results_skips_broken_entries() {
        assert_eq!(parse_results(b"not json"), (vec![], None));
        assert_eq!(parse_results(br#"{"results": 5}"#), (vec![], None));
        let (hits, next) = parse_results(br#"{"results": [], "next": ""}"#);
        assert!(hits.is_empty());
        assert_eq!(next, None);
    }

    #[test]
    fn search_url_uses_featured_for_empty_query() {
        let u = search_url("KEY", "  ", None);
        assert!(u.starts_with("https://api.klipy.com/v2/featured?"), "{u}");
        assert!(u.contains("key=KEY"));
        let u = search_url("KEY", "happy cat&x=1", Some("p2"));
        assert!(u.starts_with("https://api.klipy.com/v2/search?"), "{u}");
        assert!(u.contains("q=happy+cat%26x%3D1"), "{u}");
        assert!(u.contains("pos=p2"));
    }

    #[tokio::test]
    async fn download_falls_back_to_smaller_format() {
        let f = FakeFetch::default();
        f.page(
            "https://g.test/1m.gif",
            "image/gif",
            b"<html>not a gif".to_vec(),
        );
        f.page("https://g.test/1t.gif", "image/gif", gif_bytes(4, 3));
        let (hits, _) = parse_results(SEARCH.as_bytes());
        let bytes = download(&f, &hits[0]).await.unwrap();
        assert_eq!(bytes, gif_bytes(4, 3));
        // The 20 MB one was never asked for.
        assert!(!f
            .asked
            .lock()
            .unwrap()
            .contains(&"https://g.test/1.gif".to_string()));
    }

    async fn core(dir: &std::path::Path) -> AppCore {
        let (core, _rx) = AppCore::start(
            dir,
            &MemoryStore::default(),
            &MemoryStore::default(),
            NetMode::LocalOnlyForTests,
        )
        .await;
        core
    }

    fn fake_service(core: &AppCore) -> Arc<FakeFetch> {
        let f = Arc::new(FakeFetch::default());
        f.page(&search_url("K", "", None), "application/json", SEARCH);
        f.page("https://g.test/1t.gif", "image/gif", gif_bytes(4, 3));
        f.page("https://g.test/1m.gif", "image/gif", gif_bytes(8, 6));
        f.page("https://g.test/3n.gif", "image/gif", b"broken".to_vec());
        let r = core.running().unwrap();
        r.set_fetch(f.clone());
        r.set_gif_key(Some("K".into()));
        f
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn gif_search_off_without_key_or_setting() {
        let dir = tempfile::tempdir().unwrap();
        let core = core(dir.path()).await;
        let f = fake_service(&core);
        core.running().unwrap().set_gif_key(None);
        assert_eq!(
            search_impl(&core, "", None).await.unwrap_err(),
            "GIF search isn't set up in this version."
        );
        core.running().unwrap().set_gif_key(Some("K".into()));
        crate::extras::set(
            &core.running().unwrap().store,
            crate::extras::GIF_SEARCH,
            false,
        )
        .unwrap();
        assert_eq!(
            search_impl(&core, "", None).await.unwrap_err(),
            "GIF search is off."
        );
        assert!(f.asked.lock().unwrap().is_empty());
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn gif_search_returns_thumbnails_it_could_load() {
        let dir = tempfile::tempdir().unwrap();
        let core = core(dir.path()).await;
        fake_service(&core);
        let page = search_impl(&core, "", None).await.unwrap();
        assert_eq!(page.next.as_deref(), Some("abc"));
        assert_eq!(page.results.len(), 1, "the broken thumbnail is left out");
        assert_eq!(page.results[0].id, "1");
        assert!(page.results[0].thumb.starts_with("data:image/gif;base64,"));
        assert_eq!((page.results[0].width, page.results[0].height), (400, 300));
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn gif_pick_stages_a_gif() {
        let dir = tempfile::tempdir().unwrap();
        let core = core(dir.path()).await;
        fake_service(&core);
        assert!(pick_impl(&core, "1").await.is_err(), "not searched yet");
        search_impl(&core, "", None).await.unwrap();
        let staged = pick_impl(&core, "1").await.unwrap();
        assert_eq!(staged.mime, "image/gif");
        assert_eq!(staged.name, "Happy cat.gif");
        assert_eq!(staged.size, gif_bytes(8, 6).len() as u64);
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn favorite_twice_keeps_one_and_remove_deletes_bytes() {
        let dir = tempfile::tempdir().unwrap();
        let core = core(dir.path()).await;
        fake_service(&core);
        search_impl(&core, "", None).await.unwrap();
        let a = favorite_hit_impl(&core, "1").await.unwrap();
        let b = favorite_hit_impl(&core, "1").await.unwrap();
        assert_eq!(a.id, b.id);
        assert_eq!((a.width, a.height), (Some(8), Some(6)));
        let list = saved_impl(&core, "favorite").unwrap();
        assert_eq!(list.len(), 1);
        let r = core.running().unwrap();
        let id = crate::media::att_from_hex(&a.id).unwrap();
        assert!(r.gif_files.len(&id).is_some());
        remove_impl(&core, &a.id).unwrap();
        assert!(saved_impl(&core, "favorite").unwrap().is_empty());
        assert!(r.gif_files.len(&id).is_none());
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn favorite_twice_at_once_keeps_one() {
        let dir = tempfile::tempdir().unwrap();
        let core = core(dir.path()).await;
        let bytes = gif_bytes(30, 30);
        let ids: Vec<String> = std::thread::scope(|s| {
            let tasks: Vec<_> = (0..8)
                .map(|_| s.spawn(|| keep(&core, GifKind::Favorite, "x.gif", &bytes).unwrap().id))
                .collect();
            tasks.into_iter().map(|t| t.join().unwrap()).collect()
        });
        assert!(ids.iter().all(|i| *i == ids[0]));
        assert_eq!(saved_impl(&core, "favorite").unwrap().len(), 1);
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn upload_refuses_non_gif_and_keeps_gifs() {
        let dir = tempfile::tempdir().unwrap();
        let core = core(dir.path()).await;
        let png = dir.path().join("pic.png");
        image::RgbImage::new(2, 2).save(&png).unwrap();
        let gif = dir.path().join("dance.gif");
        std::fs::write(&gif, gif_bytes(6, 4)).unwrap();
        assert_eq!(
            upload_impl(&core, &[png.to_string_lossy().into_owned()]).unwrap_err(),
            "Only GIF files can be added here."
        );
        let added = upload_impl(&core, &[gif.to_string_lossy().into_owned()]).unwrap();
        assert_eq!(added[0].name, "dance.gif");
        assert_eq!(saved_impl(&core, "upload").unwrap().len(), 1);
        assert!(saved_impl(&core, "favorite").unwrap().is_empty());
        assert!(saved_impl(&core, "bogus").is_err());
        let big = dir.path().join("big.gif");
        let mut bytes = gif_bytes(2, 2);
        bytes.resize(MAX_GIF + 1, 0);
        std::fs::write(&big, bytes).unwrap();
        assert!(upload_impl(&core, &[big.to_string_lossy().into_owned()])
            .unwrap_err()
            .contains("bigger than 10 MB"));
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn send_saved_stages_a_copy_and_serves_it() {
        let dir = tempfile::tempdir().unwrap();
        let core = core(dir.path()).await;
        let gif = dir.path().join("wave.gif");
        std::fs::write(&gif, gif_bytes(6, 4)).unwrap();
        let saved = upload_impl(&core, &[gif.to_string_lossy().into_owned()]).unwrap();
        let staged = send_saved_impl(&core, &saved[0].id).unwrap();
        assert_eq!(staged.mime, "image/gif");
        assert_ne!(staged.id, saved[0].id);
        let r = core.running().unwrap();
        // The saved one stays after its copy is sent or discarded.
        r.staging
            .discard(&crate::media::att_from_hex(&staged.id).unwrap());
        assert_eq!(saved_impl(&core, "upload").unwrap().len(), 1);
        let (status, headers, body) = respond_saved(
            &r.gif_files,
            &r.store,
            &format!("saved/{}", saved[0].id),
            None,
        );
        assert_eq!(status, 200);
        assert_eq!(body, gif_bytes(6, 4));
        assert!(headers
            .iter()
            .any(|(k, v)| *k == "Content-Type" && v == "image/gif"));
        let (status, _, _) = respond_saved(&r.gif_files, &r.store, "saved/zz", None);
        assert_eq!(status, 404);
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn favorite_from_chat_needs_a_gif() {
        let dir = tempfile::tempdir().unwrap();
        let core = core(dir.path()).await;
        let other = yakluu_net::Node::start(rand::random(), NetMode::LocalOnlyForTests)
            .await
            .unwrap();
        let code = yakluu_net::ContactCode {
            key: other.public_key(),
        }
        .encode();
        let c = crate::commands::add_contact_impl(&core, &code, None)
            .unwrap()
            .contact;
        let gif = dir.path().join("hi.gif");
        std::fs::write(&gif, gif_bytes(6, 4)).unwrap();
        let png = dir.path().join("p.png");
        image::RgbImage::new(2, 2).save(&png).unwrap();
        let r = core.running().unwrap();
        let sg = r.staging.stage_path(&gif).unwrap();
        let sp = r.staging.stage_path(&png).unwrap();
        let m = crate::commands::send_impl(&core, &c.key, "", None, vec![sg.id.clone()]).unwrap();
        let fav = favorite_att_impl(&core, &m.id, &m.attachments[0].id).unwrap();
        assert_eq!(fav.name, "hi.gif");
        let m2 = crate::commands::send_impl(&core, &c.key, "", None, vec![sp.id]).unwrap();
        assert_eq!(
            favorite_att_impl(&core, &m2.id, &m2.attachments[0].id).unwrap_err(),
            "Only GIFs can be added to favorites."
        );
    }
}
