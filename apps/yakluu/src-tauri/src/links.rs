//! Link previews: finding the link in a message, reading a page's title and
//! picture, and keeping recent previews until they're sent.

use std::collections::VecDeque;
use std::sync::Mutex;

use base64::Engine;
use serde::Serialize;
use yakluu_core::model::{is_preview_image, LinkPreview};

use crate::net::{allowed_url, Fetch};

/// Most bytes of a page read for its preview.
pub const MAX_HTML: usize = 1024 * 1024;
/// Most bytes of a preview's picture before it's made small.
pub const MAX_PREVIEW_IMAGE: usize = 5 * 1024 * 1024;
/// How many fetched previews are kept for sending.
const KEEP: usize = 32;

/// The first web link in a message, without the punctuation around it.
pub fn first_link(text: &str) -> Option<String> {
    let lower = text.to_ascii_lowercase();
    let mut from = 0;
    while let Some(at) = lower[from..].find("http").map(|i| i + from) {
        from = at + 4;
        let boundary = text[..at]
            .chars()
            .next_back()
            .is_none_or(|c| !c.is_alphanumeric());
        let rest = &lower[at..];
        if !boundary || !(rest.starts_with("http://") || rest.starts_with("https://")) {
            continue;
        }
        let end = text[at..]
            .find(|c: char| c.is_whitespace() || matches!(c, '<' | '>' | '"'))
            .map_or(text.len(), |i| at + i);
        let mut link = &text[at..end];
        while let Some(last) = link.chars().next_back() {
            let unbalanced = |open: char, close: char| {
                last == close && link.matches(open).count() < link.matches(close).count()
            };
            if matches!(last, '.' | ',' | ';' | ':' | '!' | '?' | '\'' | '"')
                || unbalanced('(', ')')
                || unbalanced('[', ']')
                || unbalanced('{', '}')
            {
                link = &link[..link.len() - last.len_utf8()];
            } else {
                break;
            }
        }
        let ok = reqwest::Url::parse(link)
            .ok()
            .is_some_and(|u| u.host_str().is_some_and(|h| !h.is_empty()));
        if ok {
            return Some(link.to_string());
        }
    }
    None
}

/// Turns `&amp;`, `&#39;`, `&#x1F600;` and friends into their characters.
pub fn decode_entities(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(at) = rest.find('&') {
        out.push_str(&rest[..at]);
        rest = &rest[at..];
        let semi = rest
            .char_indices()
            .take(12)
            .find(|(_, c)| *c == ';')
            .map(|(i, _)| i);
        let decoded = semi.and_then(|end| {
            let name = &rest[1..end];
            let c = match name {
                "amp" => Some('&'),
                "lt" => Some('<'),
                "gt" => Some('>'),
                "quot" => Some('"'),
                "apos" => Some('\''),
                "nbsp" => Some('\u{a0}'),
                _ => {
                    let n = if let Some(h) = name.strip_prefix("#x").or(name.strip_prefix("#X")) {
                        u32::from_str_radix(h, 16).ok()
                    } else {
                        name.strip_prefix('#').and_then(|d| d.parse().ok())
                    };
                    n.and_then(char::from_u32)
                }
            };
            c.map(|c| (c, end + 1))
        });
        match decoded {
            Some((c, len)) => {
                out.push(c);
                rest = &rest[len..];
            }
            None => {
                out.push('&');
                rest = &rest[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

/// What a page says about itself.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Meta {
    pub title: String,
    pub description: String,
    pub site: String,
    /// The picture's absolute address.
    pub image: Option<String>,
}

fn clean(s: &str) -> String {
    decode_entities(s)
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

/// A tag's attributes, from just after its name to its `>`; also where it ended.
fn attributes(html: &str, mut i: usize) -> (Vec<(String, String)>, usize) {
    let b = html.as_bytes();
    let mut out = Vec::new();
    loop {
        while i < b.len() && (b[i].is_ascii_whitespace() || b[i] == b'/') {
            i += 1;
        }
        if i >= b.len() || b[i] == b'>' {
            return (out, i + 1);
        }
        let start = i;
        while i < b.len() && !b[i].is_ascii_whitespace() && !matches!(b[i], b'=' | b'>' | b'/') {
            i += 1;
        }
        let name = html[start..i].to_ascii_lowercase();
        while i < b.len() && b[i].is_ascii_whitespace() {
            i += 1;
        }
        let mut value = String::new();
        if i < b.len() && b[i] == b'=' {
            i += 1;
            while i < b.len() && b[i].is_ascii_whitespace() {
                i += 1;
            }
            if i < b.len() && (b[i] == b'"' || b[i] == b'\'') {
                let q = b[i];
                let vstart = i + 1;
                let vend = html[vstart..]
                    .bytes()
                    .position(|c| c == q)
                    .map_or(b.len(), |p| vstart + p);
                value = html[vstart..vend].to_string();
                i = vend + 1;
            } else {
                let vstart = i;
                while i < b.len() && !b[i].is_ascii_whitespace() && b[i] != b'>' {
                    i += 1;
                }
                value = html[vstart..i].to_string();
            }
        }
        if !name.is_empty() {
            out.push((name, value));
        }
    }
}

/// Reads a page's `og:`/`twitter:` tags, `<title>` and description.
pub fn parse_meta(html: &str, base: &str) -> Meta {
    let lower = html.to_ascii_lowercase();
    let mut tags: Vec<(String, String)> = Vec::new();
    let mut title_tag = None;
    let mut i = 0;
    while let Some(at) = lower[i..].find('<').map(|p| p + i) {
        let rest = &lower[at..];
        let skip_to = |end: &str| {
            lower[at..]
                .find(end)
                .map_or(lower.len(), |p| at + p + end.len())
        };
        if rest.starts_with("<!--") {
            i = skip_to("-->");
        } else if rest.starts_with("<script") {
            i = skip_to("</script");
        } else if rest.starts_with("<style") {
            i = skip_to("</style");
        } else if rest.starts_with("<meta")
            && rest[5..].starts_with(|c: char| c.is_ascii_whitespace() || c == '/')
        {
            let (attrs, end) = attributes(html, at + 5);
            let get = |k: &str| attrs.iter().find(|(n, _)| n == k).map(|(_, v)| v.clone());
            if let (Some(key), Some(content)) = (get("property").or(get("name")), get("content")) {
                tags.push((key.to_ascii_lowercase(), content));
            }
            i = end;
        } else if rest.starts_with("<title") && title_tag.is_none() {
            let open = lower[at..].find('>').map_or(lower.len(), |p| at + p + 1);
            let close = lower[open..]
                .find("</title")
                .map_or(lower.len(), |p| open + p);
            title_tag = Some(clean(&html[open..close]));
            i = close;
        } else {
            i = at + 1;
        }
        if i >= lower.len() {
            break;
        }
    }
    let first = |keys: &[&str]| {
        keys.iter()
            .find_map(|k| tags.iter().find(|(n, v)| n == k && !v.trim().is_empty()))
            .map(|(_, v)| clean(v))
    };
    let image = first(&[
        "og:image",
        "og:image:secure_url",
        "og:image:url",
        "twitter:image",
        "twitter:image:src",
    ])
    .and_then(|src| reqwest::Url::parse(base).ok()?.join(&src).ok())
    .filter(|u| matches!(u.scheme(), "http" | "https"))
    .map(|u| u.to_string());
    Meta {
        title: first(&["og:title", "twitter:title"])
            .or(title_tag)
            .unwrap_or_default(),
        description: first(&["og:description", "twitter:description", "description"])
            .unwrap_or_default(),
        site: first(&["og:site_name"]).unwrap_or_default(),
        image,
    }
}

/// The host to show under a card ("example.com").
fn site_of(url: &str) -> String {
    reqwest::Url::parse(url)
        .ok()
        .and_then(|u| {
            u.host_str()
                .map(|h| h.trim_start_matches("www.").to_string())
        })
        .unwrap_or_default()
}

/// Opens `url` and makes its card, or `None` if there's nothing worth showing.
pub async fn fetch_preview(f: &dyn Fetch, url: &str) -> Option<LinkPreview> {
    if !allowed_url(url) {
        return None;
    }
    let page = f.get(url, MAX_HTML).await.ok()?;
    let site = site_of(&page.url);
    let ct = page.content_type.as_str();
    if ct.starts_with("image/") {
        if !page.complete {
            return None;
        }
        let t = crate::media::thumbnail(&page.body)?;
        let name = reqwest::Url::parse(&page.url)
            .ok()
            .and_then(|u| u.path_segments()?.next_back().map(str::to_string))
            .unwrap_or_default();
        return LinkPreview {
            url: url.to_string(),
            title: name,
            description: String::new(),
            site,
            image: Some(t.jpeg),
            width: Some(t.width),
            height: Some(t.height),
        }
        .trimmed();
    }
    if !(ct.is_empty() || ct == "text/html" || ct == "application/xhtml+xml") {
        return None;
    }
    let meta = parse_meta(&String::from_utf8_lossy(&page.body), &page.url);
    let mut thumb = None;
    if let Some(src) = meta.image.as_deref().filter(|u| allowed_url(u)) {
        if let Ok(img) = f.get(src, MAX_PREVIEW_IMAGE).await {
            if img.complete {
                thumb = crate::media::thumbnail(&img.body);
            }
        }
    }
    if meta.title.is_empty() && thumb.is_none() {
        return None;
    }
    LinkPreview {
        url: url.to_string(),
        title: meta.title,
        description: meta.description,
        site: if meta.site.is_empty() {
            site
        } else {
            meta.site
        },
        width: thumb.as_ref().map(|t| t.width),
        height: thumb.as_ref().map(|t| t.height),
        image: thumb.map(|t| t.jpeg),
    }
    .trimmed()
}

/// Previews fetched lately, by address, waiting to be sent.
#[derive(Default)]
pub struct Previews(Mutex<VecDeque<LinkPreview>>);

impl Previews {
    pub fn put(&self, p: LinkPreview) {
        let mut q = self.0.lock().unwrap();
        q.retain(|x| x.url != p.url);
        q.push_back(p);
        while q.len() > KEEP {
            q.pop_front();
        }
    }

    pub fn get(&self, url: &str) -> Option<LinkPreview> {
        self.0
            .lock()
            .unwrap()
            .iter()
            .find(|p| p.url == url)
            .cloned()
    }
}

/// A card as the screens see it; the picture is a data URL.
#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct PreviewView {
    pub url: String,
    pub title: String,
    pub description: String,
    pub site: String,
    /// Only for a card being written; a sent card's picture is read with `preview_image`.
    pub image: Option<String>,
    pub has_image: bool,
    pub width: Option<u32>,
    pub height: Option<u32>,
}

/// A picture as a data URL.
pub fn image_data_url(i: &[u8]) -> Option<String> {
    is_preview_image(i).then(|| {
        let mime = if i.starts_with(&[0xFF, 0xD8]) {
            "image/jpeg"
        } else if i.starts_with(&[0x89]) {
            "image/png"
        } else {
            "image/webp"
        };
        format!(
            "data:{mime};base64,{}",
            base64::engine::general_purpose::STANDARD.encode(i)
        )
    })
}

impl PreviewView {
    /// A sent card: without its picture, so a page of messages stays small (phones
    /// get each reply in one frame of at most 1 MiB).
    pub fn in_message(p: &LinkPreview) -> PreviewView {
        PreviewView {
            image: None,
            ..PreviewView::from(p)
        }
    }
}

impl From<&LinkPreview> for PreviewView {
    fn from(p: &LinkPreview) -> PreviewView {
        let image = p.image.as_deref().and_then(image_data_url);
        PreviewView {
            url: p.url.clone(),
            title: p.title.clone(),
            description: p.description.clone(),
            site: p.site.clone(),
            has_image: image.is_some(),
            image,
            width: p.width,
            height: p.height,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::net::tests::FakeFetch;

    fn png() -> Vec<u8> {
        let img = image::RgbImage::from_pixel(40, 20, image::Rgb([200, 30, 30]));
        let mut out = std::io::Cursor::new(Vec::new());
        img.write_to(&mut out, image::ImageFormat::Png).unwrap();
        out.into_inner()
    }

    #[test]
    fn first_link_finds_and_trims() {
        assert_eq!(
            first_link("look at https://example.com/a?b=1, it's good").as_deref(),
            Some("https://example.com/a?b=1")
        );
        assert_eq!(
            first_link("(see http://e.com/x).").as_deref(),
            Some("http://e.com/x")
        );
        assert_eq!(
            first_link("wiki: https://en.wikipedia.org/wiki/Foo_(bar)!").as_deref(),
            Some("https://en.wikipedia.org/wiki/Foo_(bar)")
        );
        assert_eq!(
            first_link("HTTPS://E.COM first, then https://two.com").as_deref(),
            Some("HTTPS://E.COM")
        );
    }

    #[test]
    fn first_link_ignores_non_http() {
        assert_eq!(first_link("no links here"), None);
        assert_eq!(first_link("ftp://e.com and file:///x"), None);
        assert_eq!(first_link("just https:// alone"), None);
        assert_eq!(first_link("myhttps://e.com"), None);
    }

    #[test]
    fn decode_entities_handles_named_and_numbers() {
        assert_eq!(
            decode_entities(
                "Tom &amp; Jerry &lt;3 &quot;hi&quot; &#39;x&#39; &#x1F600; &nbsp;&bogus;"
            ),
            "Tom & Jerry <3 \"hi\" 'x' 😀 \u{a0}&bogus;"
        );
    }

    #[test]
    fn parse_meta_prefers_og_then_twitter_then_title() {
        let html = r#"<html><head><title>Plain title</title>
            <meta name="twitter:title" content="Tweet title">
            <meta property="og:title" content="OG title">
            <meta name="description" content="Plain desc">
            <meta name="twitter:description" content="Tweet desc">
            <meta property="og:site_name" content="Site">
            </head></html>"#;
        let m = parse_meta(html, "https://e.com/page");
        assert_eq!(m.title, "OG title");
        assert_eq!(m.description, "Tweet desc");
        assert_eq!(m.site, "Site");
        let m = parse_meta(
            "<TITLE>\n  Only   the\n title </TITLE><meta name=description content=hey>",
            "https://e.com/",
        );
        assert_eq!(m.title, "Only the title");
        assert_eq!(m.description, "hey");
    }

    #[test]
    fn parse_meta_handles_single_quotes_unquoted_and_entities() {
        let html = "<!-- <meta property=\"og:title\" content=\"comment\"> -->\
            <meta content='It&#39;s &amp; done' property='og:title'/>\
            <meta property=og:image content=/img/a.png>";
        let m = parse_meta(html, "https://e.com/dir/page");
        assert_eq!(m.title, "It's & done");
        assert_eq!(m.image.as_deref(), Some("https://e.com/img/a.png"));
    }

    #[test]
    fn decode_entities_survives_non_ascii_after_ampersand() {
        assert_eq!(decode_entities("東京&大阪の天気"), "東京&大阪の天気");
        assert_eq!(decode_entities("&аналитика"), "&аналитика");
        assert_eq!(
            decode_entities("Tom&Jérôme &amp; café"),
            "Tom&Jérôme & café"
        );
        assert_eq!(
            parse_meta("<title>東京&大阪の天気</title>", "https://e.com/").title,
            "東京&大阪の天気"
        );
        // Random mixes of markup and multi-byte text never panic.
        let bits = [
            "&",
            ";",
            "<",
            ">",
            "#",
            "x",
            "<meta ",
            "<title>",
            "</title>",
            "content=",
            "'",
            "\"",
            "=",
            "東",
            "京",
            "é",
            "а",
            "😀",
            " ",
            "http://",
            "https://e.com",
            ")",
            "(",
            "&#",
            "&amp",
        ];
        for _ in 0..3000 {
            let n = rand::random_range(0..40);
            let s: String = (0..n)
                .map(|_| bits[rand::random_range(0..bits.len())])
                .collect();
            decode_entities(&s);
            parse_meta(&s, "https://e.com/");
            first_link(&s);
        }
    }

    #[test]
    fn parse_meta_survives_cut_pages() {
        let page = "<html><!-- c --><title>Tí&amp;tle</title><script>x<y</script>\
            <meta property='og:title' content=\"Ünï\"><meta name=x content=y/>\
            <meta property=og:image content=/a.png></head>";
        for end in 0..=page.len() {
            if page.is_char_boundary(end) {
                parse_meta(&page[..end], "https://e.com/");
                first_link(&page[..end]);
                decode_entities(&page[..end]);
            }
        }
        for junk in [
            "<",
            "<meta",
            "<meta ",
            "<meta content='",
            "&#",
            "&#x;",
            "&#99999999;",
            "<title",
        ] {
            parse_meta(junk, "not a url");
            decode_entities(junk);
        }
    }

    #[test]
    fn parse_meta_makes_image_absolute() {
        let m = parse_meta(
            r#"<meta property="og:image" content="pic.jpg">"#,
            "https://e.com/dir/page",
        );
        assert_eq!(m.image.as_deref(), Some("https://e.com/dir/pic.jpg"));
        let m = parse_meta(
            r#"<meta property="og:image" content="javascript:alert(1)">"#,
            "https://e.com/",
        );
        assert_eq!(m.image, None);
    }

    #[tokio::test]
    async fn preview_of_a_page_with_picture() {
        let f = FakeFetch::default();
        f.page(
            "https://e.com/a",
            "text/html",
            r#"<meta property="og:title" content="A"><meta property="og:image" content="/p.png">"#,
        );
        f.page("https://e.com/p.png", "image/png", png());
        let p = fetch_preview(&f, "https://e.com/a").await.unwrap();
        assert_eq!(p.url, "https://e.com/a");
        assert_eq!(p.title, "A");
        assert_eq!(p.site, "e.com");
        assert!(is_preview_image(p.image.as_ref().unwrap()));
        assert_eq!((p.width, p.height), (Some(40), Some(20)));
    }

    #[tokio::test]
    async fn preview_of_direct_image() {
        let f = FakeFetch::default();
        f.page("https://www.e.com/cat.png", "image/png", png());
        let p = fetch_preview(&f, "https://www.e.com/cat.png")
            .await
            .unwrap();
        assert_eq!(p.title, "cat.png");
        assert_eq!(p.site, "e.com");
        assert!(p.image.is_some());
    }

    #[tokio::test]
    async fn preview_needs_a_title_or_image() {
        let f = FakeFetch::default();
        f.page("https://e.com/empty", "text/html", "<p>nothing</p>");
        assert_eq!(fetch_preview(&f, "https://e.com/empty").await, None);
        f.page("https://e.com/bin", "application/zip", vec![0u8; 10]);
        assert_eq!(fetch_preview(&f, "https://e.com/bin").await, None);
    }

    #[tokio::test]
    async fn preview_skips_huge_image() {
        let f = FakeFetch::default();
        f.page(
            "https://e.com/a",
            "text/html",
            r#"<title>T</title><meta property="og:image" content="/big.png">"#,
        );
        f.page(
            "https://e.com/big.png",
            "image/png",
            vec![0u8; MAX_PREVIEW_IMAGE + 1],
        );
        let p = fetch_preview(&f, "https://e.com/a").await.unwrap();
        assert_eq!(p.title, "T");
        assert_eq!(p.image, None);
    }

    #[tokio::test]
    async fn preview_never_fetches_local_addresses() {
        let f = FakeFetch::default();
        f.page("http://127.0.0.1/a", "text/html", "<title>secret</title>");
        assert_eq!(fetch_preview(&f, "http://127.0.0.1/a").await, None);
        f.page(
            "https://e.com/a",
            "text/html",
            r#"<title>T</title><meta property="og:image" content="http://10.0.0.1/p.png">"#,
        );
        fetch_preview(&f, "https://e.com/a").await.unwrap();
        assert_eq!(
            *f.asked.lock().unwrap(),
            vec!["https://e.com/a".to_string()]
        );
    }

    #[test]
    fn previews_keep_the_latest() {
        let p = Previews::default();
        for i in 0..40 {
            p.put(LinkPreview {
                url: format!("https://e.com/{i}"),
                title: "t".into(),
                description: String::new(),
                site: String::new(),
                image: None,
                width: None,
                height: None,
            });
        }
        assert!(p.get("https://e.com/0").is_none());
        assert_eq!(p.get("https://e.com/39").unwrap().url, "https://e.com/39");
    }

    #[test]
    fn view_has_a_data_url() {
        let v = PreviewView::from(&LinkPreview {
            url: "https://e.com".into(),
            title: "t".into(),
            description: "d".into(),
            site: "s".into(),
            image: Some(png()),
            width: Some(40),
            height: Some(20),
        });
        assert!(v.image.unwrap().starts_with("data:image/png;base64,iVBOR"));
    }
}
