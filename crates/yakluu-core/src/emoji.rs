//! Custom emoji: names, the `:name:` references in messages, and picture checks.
//!
//! A message carries the hash behind every `:name:` in it, so its pictures stay
//! right after the emoji is renamed or removed.

use serde::{Deserialize, Serialize};

use crate::model::Key;
use crate::store::{Store, StoreError};

pub type EmojiHash = [u8; 32];

/// Bytes in a stored picture, and its longest side.
pub const MAX_EMOJI_IMAGE: usize = 512 * 1024;
pub const MAX_EMOJI_SIDE: u32 = 512;
/// Characters in a name. With colons and a `~2` it still fits a reaction (32 bytes).
pub const MIN_EMOJI_NAME: usize = 2;
pub const MAX_EMOJI_NAME: usize = 28;
/// Emoji per person.
pub const MAX_EMOJIS: usize = 200;
/// Different custom emoji in one message, its reactions included.
pub const MAX_EMOJI_REFS: usize = 40;
/// Marks the other person's emoji when I have one of the same name.
const CLASH: &str = "~2";

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct EmojiRef {
    pub name: String,
    pub hash: EmojiHash,
}

/// An emoji that can be used in a chat.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Usable {
    pub emoji: EmojiRef,
    pub mine: bool,
}

/// A name someone can give an emoji. It needs a letter, or `10:30:45` would hold one.
pub fn valid_name(name: &str) -> bool {
    name.bytes().any(|b| b.is_ascii_lowercase())
        && (MIN_EMOJI_NAME..=MAX_EMOJI_NAME).contains(&name.len())
        && name
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
}

/// A name as used in a message: possibly marked as the other person's.
fn valid_ref_name(name: &str) -> bool {
    valid_name(name.strip_suffix(CLASH).unwrap_or(name))
}

/// A valid name made from a file name (or anything typed).
pub fn clean_name(text: &str) -> String {
    let stem = match text.rsplit_once('.') {
        Some((s, _)) if !s.is_empty() => s,
        _ => text,
    };
    let mut out = String::new();
    if !stem
        .to_lowercase()
        .contains(|c: char| c.is_ascii_lowercase())
        && stem.contains(|c: char| c.is_ascii_digit())
    {
        out.push_str("emoji_");
    }
    for c in stem.chars().flat_map(char::to_lowercase) {
        if c.is_ascii_lowercase() || c.is_ascii_digit() {
            out.push(c);
        } else if !out.ends_with('_') {
            out.push('_');
        }
    }
    let out: String = out.trim_matches('_').chars().take(MAX_EMOJI_NAME).collect();
    let out = out.trim_end_matches('_');
    if out.len() < MIN_EMOJI_NAME {
        "emoji".into()
    } else {
        out.into()
    }
}

/// The name in `:name:`, if `text` is exactly that.
pub fn reaction_name(text: &str) -> Option<&str> {
    let name = text.strip_prefix(':')?.strip_suffix(':')?;
    valid_ref_name(name).then_some(name)
}

/// Every `:name:` in `text` that `known` recognises, in order (repeats included).
/// An unknown one takes nothing with it: `12:30:cat:` still finds `cat`.
pub fn names_in(text: &str, known: impl Fn(&str) -> bool) -> Vec<&str> {
    let mut out = Vec::new();
    let mut at = 0;
    while let Some(open) = text[at..].find(':').map(|i| at + i) {
        at = open + 1;
        let Some(close) = text[at..].find(':').map(|i| at + i) else {
            break;
        };
        let name = &text[at..close];
        if valid_ref_name(name) && known(name) {
            out.push(name);
            at = close + 1;
        }
    }
    out
}

/// The references a text needs: from `existing` (what the message already had)
/// first, then from `usable`. Names nobody has stay plain text.
pub fn resolve(text: &str, existing: &[EmojiRef], usable: &[Usable]) -> Vec<EmojiRef> {
    let find = |name: &str| {
        existing
            .iter()
            .chain(usable.iter().map(|u| &u.emoji))
            .find(|e| e.name == name)
    };
    let mut out: Vec<EmojiRef> = Vec::new();
    for name in names_in(text, |n| find(n).is_some()) {
        if out.len() == MAX_EMOJI_REFS {
            break;
        }
        if !out.iter().any(|e| e.name == name) {
            out.extend(find(name).cloned());
        }
    }
    out
}

/// What can be used in the chat with `contact`: mine, then theirs. One of theirs
/// named like one of mine is marked, unless it's the very same emoji.
pub fn usable(store: &Store, contact: &Key) -> Result<Vec<Usable>, StoreError> {
    let mine = store.my_emojis()?;
    let theirs = store.contact_emojis(contact)?;
    let mut out: Vec<Usable> = mine
        .iter()
        .map(|e| Usable {
            emoji: e.clone(),
            mine: true,
        })
        .collect();
    for mut e in theirs {
        match mine.iter().find(|m| m.name == e.name) {
            Some(m) if m.hash == e.hash => continue,
            Some(_) => e.name.push_str(CLASH),
            None => {}
        }
        out.push(Usable {
            emoji: e,
            mine: false,
        });
    }
    Ok(out)
}

/// True if a message's references are ones a well-behaved app would send.
pub fn valid_refs(refs: &[EmojiRef]) -> bool {
    refs.len() <= MAX_EMOJI_REFS
        && refs.iter().all(|e| valid_ref_name(&e.name))
        && unique_names(refs)
}

/// True if someone's emoji list keeps within the limits.
pub fn valid_list(list: &[EmojiRef]) -> bool {
    list.len() <= MAX_EMOJIS && list.iter().all(|e| valid_name(&e.name)) && unique_names(list)
}

fn unique_names(refs: &[EmojiRef]) -> bool {
    let mut seen = std::collections::HashSet::new();
    refs.iter().all(|e| seen.insert(&e.name))
}

pub fn hash_of(bytes: &[u8]) -> EmojiHash {
    *blake3::hash(bytes).as_bytes()
}

/// The kind of picture, if it's one an emoji may be: PNG, GIF or WebP within the limits.
/// Only sizes are read, no pixels.
pub fn check_image(bytes: &[u8]) -> Option<&'static str> {
    use image::ImageFormat;
    if bytes.is_empty() || bytes.len() > MAX_EMOJI_IMAGE {
        return None;
    }
    let format = image::guess_format(bytes).ok()?;
    let mime = match format {
        ImageFormat::Png => "image/png",
        ImageFormat::Gif => "image/gif",
        ImageFormat::WebP => "image/webp",
        _ => return None,
    };
    let (w, h) = image::ImageReader::with_format(std::io::Cursor::new(bytes), format)
        .into_dimensions()
        .ok()?;
    let fits = (1..=MAX_EMOJI_SIDE).contains(&w) && (1..=MAX_EMOJI_SIDE).contains(&h);
    (fits && (format != ImageFormat::Gif || gif_frames_fit(bytes))).then_some(mime)
}

/// True if every frame lies within the size the GIF says it has. Browsers grow
/// the picture to its first frame, so a tiny file could otherwise take up
/// hundreds of megabytes on screen.
fn gif_frames_fit(bytes: &[u8]) -> bool {
    let mut opts = gif::DecodeOptions::new();
    opts.check_frame_consistency(true);
    opts.skip_frame_decoding(true);
    let Ok(mut gif) = opts.read_info(bytes) else {
        return false;
    };
    loop {
        match gif.next_frame_info() {
            Ok(Some(_)) => {}
            Ok(None) => return true,
            Err(_) => return false,
        }
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::model::Contact;

    pub fn png(w: u32, h: u32, shade: u8) -> Vec<u8> {
        let img = image::RgbImage::from_pixel(w, h, image::Rgb([shade, 140, 255]));
        let mut out = std::io::Cursor::new(Vec::new());
        img.write_to(&mut out, image::ImageFormat::Png).unwrap();
        out.into_inner()
    }

    fn r(name: &str, b: u8) -> EmojiRef {
        EmojiRef {
            name: name.into(),
            hash: [b; 32],
        }
    }

    fn u(name: &str, b: u8) -> Usable {
        Usable {
            emoji: r(name, b),
            mine: true,
        }
    }

    #[test]
    fn names_are_checked_and_cleaned() {
        assert!(valid_name("cat_2"));
        for bad in [
            "a",
            "Cat",
            "30",
            "2_0",
            "ca t",
            "gató",
            "cat~2",
            "",
            &"x".repeat(29),
        ] {
            assert!(!valid_name(bad), "{bad}");
        }
        assert_eq!(clean_name("My Cat (1).PNG"), "my_cat_1");
        assert_eq!(clean_name("ñandú.gif"), "and");
        assert_eq!(clean_name("🐱.png"), "emoji");
        assert_eq!(clean_name(".png"), "png");
        assert_eq!(clean_name("30.png"), "emoji_30");
        assert!(valid_name(&clean_name(&"7".repeat(40))));
        assert_eq!(clean_name(""), "emoji");
        let long = clean_name(&format!("{}_b.png", "a".repeat(27)));
        assert!(valid_name(&long), "{long}");
        for odd in ["__", "é.é", "a.b.c", "İstanbul.png"] {
            assert!(valid_name(&clean_name(odd)), "{odd}");
        }
    }

    #[test]
    fn longest_marked_name_fits_a_reaction() {
        let t = format!(":{}{CLASH}:", "x".repeat(MAX_EMOJI_NAME));
        assert!(t.len() <= crate::apply::MAX_EMOJI);
        assert!(reaction_name(&t).is_some());
    }

    #[test]
    fn finds_only_known_names_in_text() {
        let known = |n: &str| n == "cat" || n == "dog~2";
        assert_eq!(
            names_in("hi :cat: and:dog~2::cat:", known),
            ["cat", "dog~2", "cat"]
        );
        // A colon belongs to one emoji only.
        assert_eq!(names_in(":cat:dog~2:", known), ["cat"]);
        // A time before an emoji doesn't swallow its first colon.
        assert_eq!(names_in("12:30:cat:", known), ["cat"]);
        // Times and addresses stay as typed whatever emoji there are.
        assert!(names_in("10:30:45 2001:db8:30:1", |_| true)
            .iter()
            .all(|n| *n == "db8"));
        assert!(names_in("10:30:45 :: :Cat: :cat ñ:gató: :", known).is_empty());
    }

    #[test]
    fn resolve_prefers_what_the_message_had() {
        let had = [r("cat", 9)];
        let now = [u("cat", 1), u("dog", 2)];
        assert_eq!(
            resolve(":dog: :cat: :dog: :no:", &had, &now),
            [r("dog", 2), r("cat", 9)]
        );
        assert_eq!(resolve("plain", &had, &now), []);
    }

    #[test]
    fn resolve_stops_at_the_limit() {
        let many: Vec<Usable> = (0..60).map(|i| u(&format!("e{i:02}"), i)).collect();
        let text: String = many.iter().map(|x| format!(":{}:", x.emoji.name)).collect();
        assert_eq!(resolve(&text, &[], &many).len(), MAX_EMOJI_REFS);
    }

    #[test]
    fn usable_marks_their_clashing_names() {
        let s = Store::open_in_memory(&[1; 32]).unwrap();
        let k = [2; 32];
        s.add_contact(&Contact {
            key: k,
            nickname: None,
            name: None,
            avatar: None,
            added_at: 0,
        })
        .unwrap();
        let (a, b) = (png(8, 8, 1), png(8, 8, 2));
        s.add_my_emoji("cat", &a, 1).unwrap();
        s.add_my_emoji("same", &b, 1).unwrap();
        s.set_contact_emojis(
            &k,
            &[
                r("cat", 7),
                r("dog", 8),
                EmojiRef {
                    name: "same".into(),
                    hash: hash_of(&b),
                },
            ],
        )
        .unwrap();
        let got: Vec<(String, bool)> = usable(&s, &k)
            .unwrap()
            .into_iter()
            .map(|u| (u.emoji.name, u.mine))
            .collect();
        assert_eq!(
            got,
            [
                ("cat".into(), true),
                ("same".into(), true),
                ("cat~2".into(), false),
                ("dog".into(), false)
            ]
        );
    }

    #[test]
    fn list_and_ref_limits() {
        assert!(valid_list(&[r("cat", 1), r("dog", 1)]));
        assert!(!valid_list(&[r("cat", 1), r("cat", 2)]));
        assert!(!valid_list(&[r("cat~2", 1)]));
        assert!(valid_refs(&[r("cat~2", 1), r("cat", 1)]));
        assert!(!valid_refs(&[r("<b>", 1)]));
        let many: Vec<EmojiRef> = (0..=MAX_EMOJIS).map(|i| r(&format!("e{i}"), 1)).collect();
        assert!(!valid_list(&many));
        assert!(valid_list(&many[1..]));
        assert!(!valid_refs(&many[..=MAX_EMOJI_REFS]));
    }

    #[test]
    fn pictures_are_checked() {
        assert_eq!(check_image(&png(128, 128, 1)), Some("image/png"));
        assert_eq!(check_image(&png(MAX_EMOJI_SIDE + 1, 8, 1)), None);
        assert_eq!(check_image(b"<svg></svg>"), None);
        assert_eq!(check_image(b""), None);
        let mut big = png(8, 8, 1);
        big.resize(MAX_EMOJI_IMAGE + 1, 0);
        assert_eq!(check_image(&big), None);
        let mut jpg = std::io::Cursor::new(Vec::new());
        image::RgbImage::new(8, 8)
            .write_to(&mut jpg, image::ImageFormat::Jpeg)
            .unwrap();
        assert_eq!(check_image(&jpg.into_inner()), None);
    }

    /// Browsers grow a GIF to its first frame, whatever size it says it is.
    #[test]
    fn a_gif_with_frames_bigger_than_it_says_is_refused() {
        let mut gif = Vec::new();
        {
            let mut enc = image::codecs::gif::GifEncoder::new(&mut gif);
            for _ in 0..2 {
                let img = image::RgbaImage::from_pixel(64, 64, image::Rgba([9, 9, 9, 255]));
                enc.encode_frame(image::Frame::new(img)).unwrap();
            }
        }
        assert_eq!(check_image(&gif), Some("image/gif"));
        // Bytes 6 to 9 are the size it says it is.
        gif[6..10].copy_from_slice(&[16, 0, 16, 0]);
        assert_eq!(check_image(&gif), None);
    }
}
