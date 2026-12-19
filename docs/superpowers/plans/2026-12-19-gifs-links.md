# GIFs and Link Previews Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** add a GIF picker (search, favorites, uploads) and sender-fetched link previews with click-to-load YouTube.

**Architecture:**
- `yakluu-core` gets a `LinkPreview` that travels with the message.
- The app's Rust side does all fetching through one capped HTTP getter, with fakes in tests.
- GIFs become ordinary image attachments.
- Saved GIFs live in their own encrypted media folder.
- The page gets a `GifPicker`, a preview card and two settings.

**Tech Stack:** Rust (reqwest 0.13 and rustls ring, image, rusqlite through `Store`), Tauri 2, Svelte 5, Playwright.

**Spec:** `docs/superpowers/specs/2026-12-19-gifs-links-design.md`

## Global Constraints

- **Caps:**
  - Fetches time out after 5 s.
  - Size limits: HTML 1 MB, preview picture 5 MB, GIF 10 MB (`MAX_GIF = 10 * 1024 * 1024`), search thumbnail 300 KB.
- **Allowed addresses:**
  - Only `http` and `https`.
  - Refuse the host `localhost` (and `*.localhost`).
  - Refuse loopback, private, link-local, unspecified and multicast IP literals.
  - Apply the same check to every redirect hop, with at most 5 redirects.
- **Preview limits:**
  - url: 2048 bytes.
  - title: 300 characters.
  - description: 1000 characters.
  - site: 100 characters.
  - image: at most `MAX_THUMB` (32 KiB), and JPEG, PNG or WebP by sniffing.
  - Over a limit: the received message is `Invalid`. Local text is trimmed to the limit.
- **Backward compatibility:** new wire fields are `#[serde(default)]`. Store schema V5 only adds a table.
- **GIF key:** `option_env!("YAKLUU_GIF_KEY")`. Empty or missing means `gif_available = false`.
- **Settings keys:** `link_previews` and `gif_search`, values "on" or "off". Both default to on.
- **Phones:**
  - Phones only display GIFs and previews: they have no picker and send no previews.
  - A GIF attachment of at most 4 MB loads whole on a phone so it animates.
- **Privacy notes in the UI,** exact copy:
  - Link previews: "Your computer opens the link to make the preview, so that site sees your internet address. The other person's app doesn't open it."
  - GIF search: "Searches go to KLIPY, which sees what you search for and your internet address. GIFs you send travel to the other person like photos."
- **Command registration:** register every new Tauri command in `generate_handler!`, in `build.rs` COMMANDS and in `capabilities/default.json`.

## Review Focus

1. A redirect from a public URL to `http://127.0.0.1/…` or to a private IP must be refused, not followed.
2. A page that sends endless HTML, or a 50 MB `og:image`, must stop at the cap and not hang the composer. A late result must not show up after the text changed.
3. A peer sending a preview with a 1 MB title or a non-image `image` must have the message refused, and must not crash the app.
4. Deleting a favorite must remove its bytes. Favoriting the same GIF twice must keep one copy.
5. With no GIF key, the picker must open on Favorites with no Search tab, and nothing must call the network.

---

### Task 1: LinkPreview in the core

**Files:**
- Modify: `crates/yakluu-core/src/model.rs`, `apply.rs`, `messenger.rs`, and the local-send path (`local_send_trimmed`).
- Test: `apply.rs` tests.

**Interfaces:**
- Produces:
  - `pub struct LinkPreview { pub url: String, pub title: String, pub description: String, pub site: String, #[serde(with="b64opt", default)] pub image: Option<Vec<u8>>, pub width: Option<u32>, pub height: Option<u32> }`.
  - `pub const MAX_PREVIEW_URL: usize = 2048`, `MAX_PREVIEW_TITLE = 300`, `MAX_PREVIEW_DESC = 1000`, `MAX_PREVIEW_SITE = 100`.
  - `LinkPreview::trimmed(self) -> Option<LinkPreview>`: cuts the text fields, drops an oversize or unrecognised image, and gives `None` if the url is bad.
  - `fn check_preview(&LinkPreview) -> Result<(), ApplyError>`.
  - `preview: Option<LinkPreview>` on `Message`, `EventBody::Msg` and `Snapshot`. The local send function takes `preview: Option<LinkPreview>`.

- [ ] Tests:
  - `remote_msg_keeps_its_preview`.
  - `remote_preview_with_long_title_is_refused`.
  - `remote_preview_with_non_image_is_refused`.
  - `remote_preview_with_file_url_is_refused`.
  - `old_msg_without_preview_still_parses`: JSON without the field deserialises with `preview == None`.
  - `local_send_keeps_preview`.
  - `pin_snapshot_carries_preview`.
- [ ] Run them and watch them fail. Implement. Run the full workspace suite. Commit.

### Task 2: Link previews in the app (Rust)

**Files:**
- Create: `apps/yakluu/src-tauri/src/links.rs`, `apps/yakluu/src-tauri/src/net.rs`.
- Modify: `core.rs` (MessageView.preview, Running holds `Previews` and `Arc<dyn Fetch>`), `commands.rs` (send takes `preview: Option<String>`; new commands), `lib.rs`, `build.rs`, `capabilities/default.json`.

**Interfaces:**
- `net.rs`:
  - `pub trait Fetch: Send + Sync { fn get(&self, url: &str, max: usize) -> BoxFuture<Result<Fetched, String>> }`.
  - `pub struct Fetched { pub url: String /* final, after redirects */, pub content_type: String, pub body: Vec<u8> }`.
  - `pub fn allowed_url(url: &str) -> bool`.
  - `pub struct HttpFetch`: reqwest with the push.rs TLS setup, 5 s timeout, and a redirect policy that runs `allowed_url` on each hop (at most 5). It reads the body in chunks and stops at `max`, failing with "too big" when the declared or actual length goes over.
- `links.rs`:
  - `pub fn first_link(text: &str) -> Option<String>`: the first http or https link, with trailing `.,;:!?)]}'"` trimmed.
  - `pub fn parse_meta(html: &str, base: &str) -> Meta { title, description, site, image: Option<String> /* absolute */ }`.
  - `pub fn decode_entities(&str) -> String`.
  - `pub async fn fetch_preview(f: &dyn Fetch, url: &str) -> Option<LinkPreview>`.
  - `pub struct Previews` is an LRU of 32 entries keyed by url.
- `PreviewView { url, title, description, site, image: Option<String> /* data URL */, width, height }`, on `MessageView.preview`.
- Commands:
  - `link_preview(url) -> Option<PreviewView>` gives `None` when the setting is off or the fetch fails.
  - `extras_settings() -> ExtrasSettings { link_previews, gif_search, gif_available }`.
  - `set_extras_setting(name, on)`.

- [ ] Tests (fake `Fetch`):
  - `first_link_finds_and_trims`.
  - `first_link_ignores_non_http`.
  - `parse_meta_prefers_og_then_twitter_then_title`.
  - `parse_meta_handles_single_quotes_unquoted_and_entities`.
  - `parse_meta_makes_image_absolute`.
  - `preview_of_direct_image`.
  - `preview_needs_a_title_or_image`.
  - `preview_skips_huge_image`.
  - `allowed_url_refuses_private_and_localhost`.
  - `http_fetch_stops_at_cap` (local TcpListener).
  - `http_fetch_refuses_redirect_to_loopback`.
  - `link_preview_respects_setting`.
  - `send_with_preview_url_attaches_cached_preview`.
  - `send_with_unknown_preview_sends_without`.
  - `message_view_has_preview_data_url`.
- [ ] Run, fail, implement, pass, then run the app crate suite and clippy. Commit.

### Task 3: GIF search and saved GIFs (Rust)

**Files:**
- Create: `apps/yakluu/src-tauri/src/gifs.rs`.
- Modify: `crates/yakluu-core/src/store.rs` (V5 `saved_gifs`), `media.rs` (`Staging::stage_bytes`, `respond_saved`), `core.rs`, `commands.rs`, `lib.rs` (scheme route `saved/`), `build.rs`, `capabilities/default.json`.

**Interfaces:**
- `store.rs`:
  - `pub struct SavedGif { id: AttId, kind: String, name: String, size: u64, hash: [u8;32], width: Option<u32>, height: Option<u32>, added: i64 }`.
  - Methods: `save_gif(&SavedGif)`, `saved_gifs(kind) -> Vec<SavedGif>` (newest first), `saved_gif(id)`, `saved_gif_by_hash(kind, hash)`, `remove_saved_gif(id)`.
- `gifs.rs`:
  - `pub fn parse_results(json: &[u8]) -> (Vec<GifHit>, Option<String> /* next */)`.
  - `GifHit { id, title, small: Option<Format>, full: Vec<Format> /* largest first */ }`.
  - `Format { url, width, height, size }`.
  - `pub fn search_url(key, query, pos) -> String` (featured when the query is empty).
  - `pub struct Gifs { hits: Mutex<HashMap<String, GifHit>> }`.
  - `async fn download(f: &dyn Fetch, hit: &GifHit) -> Result<Vec<u8>, String>`: the first format of at most `MAX_GIF` that sniffs as `image/gif`.
- Commands:
  - `gif_search(query, pos) -> GifPage { results: [{id, title, thumb /* data URL */, width, height}], next }`: errors "GIF search is off." or "GIF search isn't set up in this version."
  - `gif_pick(id) -> Staged`.
  - `gif_saved(kind) -> Vec<SavedGifView{id, name, width, height}>`.
  - `gif_favorite_hit(id)`.
  - `gif_favorite_att(msg, att)`.
  - `gif_upload(paths) -> Vec<SavedGifView>`: GIF files only, at most `MAX_GIF` each; error "Only GIF files can be added here."
  - `gif_remove(id)`.
  - `gif_send_saved(id) -> Staged`.

- [ ] Tests:
  - `parse_results_reads_tenor_v2_shape`.
  - `parse_results_skips_broken_entries`.
  - `search_url_uses_featured_for_empty_query`.
  - `download_falls_back_to_smaller_format`.
  - `gif_search_off_without_key`.
  - `gif_pick_stages_a_gif`.
  - `favorite_twice_keeps_one`.
  - `upload_refuses_non_gif`.
  - `remove_deletes_bytes`.
  - `send_saved_stages_a_copy`.
  - `saved_route_serves_bytes`.
  - Store tests `saved_gifs_roundtrip`, `v4_store_upgrades_to_v5`.
- [ ] Run, fail, implement, pass, then the full suite, clippy and fmt. Commit.

### Task 4: The page

**Files:**
- Create: `src/lib/components/GifPicker.svelte`, `src/lib/components/LinkCard.svelte`, `src/lib/links.ts` (`firstLink`, `youtubeId`).
- Modify: `Chat.svelte` (GIF button, composer preview chip, star in the message menu), `Message.svelte` (card), `Attachments.svelte` (phone GIFs of at most 4 MB load whole), `Settings.svelte` (two toggles and notes), `api.ts`, `types.ts`, `tests/mock-backend.js`, `tests/ui.spec.ts`, `tests/phone.spec.ts`.
- `tauri.conf.json` CSP: add `frame-src https://www.youtube-nocookie.com`.

**Interfaces:** consumes Task 2 and 3 commands with camelCase arguments.

- [ ] Playwright tests (desktop):
  - `gif_picker_searches_and_sends`.
  - `gif_picker_hides_search_without_key`.
  - `gif_favorite_from_chat_shows_in_favorites`.
  - `gif_upload_and_remove`.
  - `link_preview_chip_appears_and_is_sent`.
  - `link_preview_chip_can_be_removed`.
  - `stale_preview_is_ignored_after_text_changes`.
  - `received_preview_card_shows`.
  - `youtube_card_loads_player_only_on_click`.
  - `link_previews_setting_off_fetches_nothing`.
- [ ] Phone tests: `phone_shows_link_card`, `phone_has_no_gif_button`.
- [ ] Run `npm run build` then Playwright. Commit.

### Task 5: CI key and README

- [ ] `build.yml` Build app step: `YAKLUU_GIF_KEY: ${{ secrets.KLIPY_KEY }}`.
- [ ] README section "GIFs and link previews", covering the key, the privacy notes and how to add the key.
- [ ] Run the whole suite. Commit.
