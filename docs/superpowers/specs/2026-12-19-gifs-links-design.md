# Stage 6: GIFs and link previews

Short design. The user said "go ahead and continue all the way", so the
calls below were made without questions and are marked as mine.

## Why

The main design lists "GIF picker and link previews" after calls and
streaming. A chat that feels like Discord needs both: GIFs to react with,
and a card under a pasted link instead of a bare address.

## Goals

- A GIF button next to the emoji button on the computers. It has three tabs:
  - **Search.** Trending results first, then results for what you type.
  - **Favorites.** GIFs you starred, from search or from the chat.
  - **Uploads.** GIF files you added from the computer.
- Picking a GIF sends it at once as an ordinary picture attachment. The
  other person's app never contacts the GIF provider: the bytes travel over
  our own encrypted link like any photo.
- GIFs play in the chat on computers and phones.
- **Link previews.** When you type or paste a link, your computer fetches
  its page and shows a small card above the message box (title,
  description, picture), which you can remove with ✕. The card is sent with
  the message, so the other person's computer never visits the site.
- **YouTube links.** The card gets a ▶ button that loads the player in
  place. Nothing from YouTube loads until it is clicked, and it uses
  youtube-nocookie.com.
- **Two settings,** both on by default: "Link previews" and "GIF search".
  Each says what it reveals: the site, or the GIF service, sees your
  computer's internet address, plus the link or your search words.

## Non-goals

- Picking or searching GIFs on phones. Phones show GIFs and previews they
  receive, and their messages go out without previews.
- Previews for edited text. A preview is fixed when the message is sent.
- Custom emoji. That is separate, later work.
- Paid GIF services.

## Anti-goals

- **Leaking more than the sender chose.** The receiver never fetches
  anything because of a message. Nothing loads from YouTube without a click.
- **A slow send.** The preview is fetched while you type, not when you send.
  If it isn't ready, the message goes without it.
- **A hostile page hurting the app.** Every fetch is capped:
  - 5 seconds.
  - 1 MB of HTML, 5 MB for a preview picture, 10 MB for a GIF.
  - Only http and https.
  - Never `localhost` or private, loopback or link-local addresses written
    as IP addresses.
  - A received preview is checked like an attachment: lengths are capped and
    the picture is limited to 32 KiB, or the message is refused.

## Approaches (GIF provider)

1. **KLIPY, through its Tenor-compatible v2 API** (chosen, my call).
   - Free, with no usage cap.
   - Needs a free app key.
   - Uses the same response shape as the old Tenor API, so the parser is
     ordinary and lenient.
2. **GIPHY's free beta key.** Limited to about 100 requests an hour, and a
   production key costs money. That rules it out ("i dont wanna spend a
   dime").
3. **Tenor.** Closed to new keys in January 2026 and shut down in June 2026.

The key is compiled in from `YAKLUU_GIF_KEY`, which CI fills from the
`KLIPY_KEY` secret. Without a key, the Search tab is hidden and Favorites
and Uploads still work.

## How (decided, my calls)

- **All fetching happens in Rust,** using the existing reqwest and rustls
  client, so the page's content security policy stays tight. Search
  thumbnails (the small "tinygif" format, each at most 300 KB) come back to
  the page as data URLs. A picked GIF is downloaded in Rust: the largest
  format at most 10 MB, falling back to smaller ones. It is then staged like
  a dropped file and sent.
- **Saved GIFs** live in their own encrypted media folder (`gifs/`) with a
  new table, `saved_gifs` (store schema V5): id, kind (favorite or upload),
  name, size, hash, width, height, added. They are served to the window as
  `yakluu-media://…/saved/<id>`. A GIF already saved (same bytes) isn't
  saved twice.
- **Link preview model** (`yakluu-core`):
  - Fields: `LinkPreview { url, title, description, site, image: Option<bytes>, width, height }`.
  - Lives on `Message`, `EventBody::Msg` and `Snapshot` as `#[serde(default)] preview: Option<LinkPreview>`, so older versions ignore it.
  - Caps:
    - url: 2048 bytes, http or https only.
    - title: 300 characters.
    - description: 1000 characters.
    - site: 100 characters.
    - image: JPEG, PNG or WebP, at most 32 KiB.
- **Preview fetch:**
  - Takes the first http or https link in the text.
  - Reads the page's `og:` and `twitter:` meta tags, `<title>` and the meta
    description, and decodes HTML entities.
  - The picture is thumbnailed with the existing `thumbnail()`.
  - If the link points straight at an image, that image is the preview.
  - Results are kept in memory (the last 32) and sending refers to one by
    its URL.
  - A page with nothing usable gives no card.

## Left to the builder

The picker's look follows `EmojiPicker`. The exact wording of the privacy
notes is open, provided it says who sees what.
