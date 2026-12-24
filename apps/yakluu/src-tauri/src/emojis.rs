//! Custom emoji: making the pictures from files, and the commands behind
//! Settings → Emoji and the picker. Names, storage and sync are in `yakluu-core`.

use std::io::Cursor;

use base64::{engine::general_purpose::STANDARD as B64, Engine};
use image::codecs::{gif::GifDecoder, png::PngDecoder, webp::WebPDecoder};
use image::{AnimationDecoder, DynamicImage, Frame, ImageDecoder, ImageFormat, ImageReader};
use serde::Serialize;
use tauri::{AppHandle, State};
use yakluu_core::emoji::{
    check_image, clean_name, hash_of, usable, valid_name, EmojiRef, MAX_EMOJIS, MAX_EMOJI_IMAGE,
    MAX_EMOJI_NAME,
};
use yakluu_core::now_ms;

use crate::commands::{blocking, key_from_hex};
use crate::core::{AppCore, UiEventView};

/// Biggest file that can be made into an emoji, and the longest side read.
const MAX_SOURCE: u64 = 20 * 1024 * 1024;
const MAX_SOURCE_SIDE: u32 = 8192;
/// Longest side of a picture made here.
const SIDE: u32 = 128;
/// Frames of an animation that has to be made smaller.
const MAX_FRAMES: usize = 600;

const WRONG_KIND: &str = "Emoji can be PNG, JPEG, GIF or WebP pictures.";
const BAD_NAME: &str =
    "Use 2 to 28 letters (a–z), numbers or _ for the name, with at least one letter.";

#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct EmojiRefView {
    pub name: String,
    pub hash: String,
}

impl From<&EmojiRef> for EmojiRefView {
    fn from(e: &EmojiRef) -> Self {
        EmojiRefView {
            name: e.name.clone(),
            hash: hex::encode(e.hash),
        }
    }
}

/// An emoji offered in a chat's picker.
#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct CustomEmojiView {
    pub name: String,
    pub hash: String,
    pub mine: bool,
}

// ---- Pictures ----

/// `w`×`h` made to fit `SIDE`, never bigger than it was.
fn fit(w: u32, h: u32) -> (u32, u32) {
    let longest = w.max(h);
    if longest <= SIDE {
        return (w, h);
    }
    let scale = |v: u32| ((v as u64 * SIDE as u64 / longest as u64) as u32).max(1);
    (scale(w), scale(h))
}

fn shrink(img: DynamicImage) -> DynamicImage {
    let (w, h) = fit(img.width(), img.height());
    if (w, h) == (img.width(), img.height()) {
        return img;
    }
    img.resize_exact(w, h, image::imageops::FilterType::Lanczos3)
}

/// The frames, if it's animated.
fn frames(bytes: &[u8], format: ImageFormat) -> image::ImageResult<Option<image::Frames<'_>>> {
    let src = Cursor::new(bytes);
    Ok(match format {
        ImageFormat::Gif => {
            let still = GifDecoder::new(src.clone())?
                .into_frames()
                .take(2)
                .filter(|f| f.is_ok())
                .count()
                < 2;
            if still {
                None
            } else {
                Some(GifDecoder::new(src)?.into_frames())
            }
        }
        ImageFormat::Png => {
            let d = PngDecoder::new(src)?;
            if d.is_apng()? {
                Some(d.apng()?.into_frames())
            } else {
                None
            }
        }
        ImageFormat::WebP => {
            let d = WebPDecoder::new(src)?;
            d.has_animation().then(|| d.into_frames())
        }
        _ => None,
    })
}

/// An animation as a small GIF.
fn small_gif(frames: image::Frames<'_>) -> Result<Vec<u8>, String> {
    let bad = |_| "That animation couldn't be read.".to_string();
    let mut out = Vec::new();
    {
        let mut enc = image::codecs::gif::GifEncoder::new_with_speed(&mut out, 10);
        enc.set_repeat(image::codecs::gif::Repeat::Infinite)
            .map_err(bad)?;
        for (i, f) in frames.enumerate() {
            if i == MAX_FRAMES {
                return Err("That animation is too long for an emoji.".into());
            }
            let f = f.map_err(bad)?;
            let delay = f.delay();
            let img = shrink(DynamicImage::ImageRgba8(f.into_buffer())).into_rgba8();
            enc.encode_frame(Frame::from_parts(img, 0, 0, delay))
                .map_err(bad)?;
        }
    }
    Ok(out)
}

/// Turns a file's bytes into an emoji picture, within the core's limits.
pub fn make_picture(bytes: &[u8]) -> Result<Vec<u8>, String> {
    let bad = |_| "That picture couldn't be read.".to_string();
    let format = image::guess_format(bytes).map_err(|_| WRONG_KIND.to_string())?;
    if !matches!(
        format,
        ImageFormat::Png | ImageFormat::Jpeg | ImageFormat::Gif | ImageFormat::WebP
    ) {
        return Err(WRONG_KIND.into());
    }
    let (w, h) = ImageReader::with_format(Cursor::new(bytes), format)
        .into_dimensions()
        .map_err(bad)?;
    if w.max(h) > MAX_SOURCE_SIDE {
        return Err("That picture is too big for an emoji.".into());
    }
    let out = if let Some(frames) = frames(bytes, format).map_err(bad)? {
        if check_image(bytes).is_some() {
            bytes.to_vec()
        } else {
            small_gif(frames)?
        }
    } else {
        let mut dec = ImageReader::with_format(Cursor::new(bytes), format)
            .into_decoder()
            .map_err(bad)?;
        // Phone photos say which way is up instead of being turned.
        let turn = dec.orientation().map_err(bad)?;
        let mut img = DynamicImage::from_decoder(dec).map_err(bad)?;
        img.apply_orientation(turn);
        let mut out = Cursor::new(Vec::new());
        shrink(img)
            .into_rgba8()
            .write_to(&mut out, ImageFormat::Png)
            .map_err(bad)?;
        out.into_inner()
    };
    if out.len() > MAX_EMOJI_IMAGE {
        return Err(
            "That animation is over 512 KB even when made smaller. Try a shorter one.".into(),
        );
    }
    check_image(&out).ok_or(WRONG_KIND)?;
    Ok(out)
}

// ---- The list ----

fn err(e: yakluu_core::StoreError) -> String {
    e.to_string()
}

/// My list changed: tells contacts and every screen.
fn changed(core: &AppCore) -> Result<(), String> {
    core.running()?.messenger.emojis_changed();
    core.publish(UiEventView::Emojis { picture: None });
    Ok(())
}

pub fn my_emojis_impl(core: &AppCore) -> Result<Vec<EmojiRefView>, String> {
    let list = core.running()?.store.my_emojis().map_err(err)?;
    Ok(list.iter().map(EmojiRefView::from).collect())
}

pub fn custom_emojis_impl(core: &AppCore, contact: &str) -> Result<Vec<CustomEmojiView>, String> {
    let list = usable(&core.running()?.store, &key_from_hex(contact)?).map_err(err)?;
    Ok(list
        .into_iter()
        .map(|u| CustomEmojiView {
            name: u.emoji.name,
            hash: hex::encode(u.emoji.hash),
            mine: u.mine,
        })
        .collect())
}

/// A picture as a data URL, or `None` while it isn't here.
pub fn emoji_image_impl(core: &AppCore, hash: &str) -> Result<Option<String>, String> {
    let hash = key_from_hex(hash)?;
    let data = core.running()?.store.emoji_image(&hash).map_err(err)?;
    Ok(data
        .and_then(|d| check_image(&d).map(|mime| format!("data:{mime};base64,{}", B64.encode(&d)))))
}

/// `name`, or the first of `name2`, `name3`, … that isn't taken.
fn free_name(name: &str, taken: &[EmojiRef]) -> String {
    let is_free = |n: &str| !taken.iter().any(|e| e.name == n);
    if is_free(name) {
        return name.into();
    }
    (2..)
        .map(|i: usize| {
            let end = i.to_string();
            let stem = &name[..name.len().min(MAX_EMOJI_NAME - end.len())];
            format!("{stem}{end}")
        })
        .find(|n| is_free(n))
        .expect("some number is free")
}

/// Adds files as emoji, named after the files. Stops at the first one that can't be
/// used; the ones before it stay.
pub fn emoji_add_impl(core: &AppCore, paths: &[String]) -> Result<Vec<EmojiRefView>, String> {
    let r = core.running()?;
    let mut added = false;
    let result = (|| {
        for p in paths {
            let path = std::path::Path::new(p);
            let file = path
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default();
            let shown = yakluu_core::clean_file_name(&file);
            let unread = |_| format!("Couldn't read “{shown}”.");
            if std::fs::metadata(path).map_err(unread)?.len() > MAX_SOURCE {
                return Err(format!("“{shown}” is bigger than 20 MB."));
            }
            let bytes = std::fs::read(path).map_err(unread)?;
            let picture = make_picture(&bytes).map_err(|e| format!("“{shown}”: {e}"))?;
            let list = r.store.my_emojis().map_err(err)?;
            let hash = hash_of(&picture);
            if list.iter().any(|e| e.hash == hash) {
                continue; // Already an emoji.
            }
            if list.len() >= MAX_EMOJIS {
                return Err(format!(
                    "You can have {MAX_EMOJIS} emoji. Delete some to add more."
                ));
            }
            let name = free_name(&clean_name(&file), &list);
            added |= r
                .store
                .add_my_emoji(&name, &picture, now_ms())
                .map_err(err)?;
        }
        Ok(())
    })();
    if added {
        changed(core)?;
    }
    result?;
    my_emojis_impl(core)
}

pub fn emoji_rename_impl(core: &AppCore, name: &str, to: &str) -> Result<(), String> {
    let to = to.trim().trim_matches(':').to_lowercase();
    if !valid_name(&to) {
        return Err(BAD_NAME.into());
    }
    if to == name {
        return Ok(());
    }
    let r = core.running()?;
    if !r.store.rename_my_emoji(name, &to).map_err(err)? {
        return Err(format!("You already have an emoji called “{to}”."));
    }
    changed(core)
}

pub fn emoji_remove_impl(core: &AppCore, name: &str) -> Result<(), String> {
    core.running()?.store.remove_my_emoji(name).map_err(err)?;
    changed(core)
}

#[tauri::command]
pub fn my_emojis(core: State<'_, AppCore>) -> Result<Vec<EmojiRefView>, String> {
    my_emojis_impl(&core)
}

#[tauri::command]
pub fn custom_emojis(
    core: State<'_, AppCore>,
    contact: String,
) -> Result<Vec<CustomEmojiView>, String> {
    custom_emojis_impl(&core, &contact)
}

#[tauri::command]
pub async fn emoji_image(app: AppHandle, hash: String) -> Result<Option<String>, String> {
    blocking(app, move |core| emoji_image_impl(core, &hash)).await
}

#[tauri::command]
pub async fn emoji_add(app: AppHandle, paths: Vec<String>) -> Result<Vec<EmojiRefView>, String> {
    blocking(app, move |core| emoji_add_impl(core, &paths)).await
}

#[tauri::command]
pub fn emoji_rename(core: State<'_, AppCore>, name: String, to: String) -> Result<(), String> {
    emoji_rename_impl(&core, &name, &to)
}

#[tauri::command]
pub fn emoji_remove(core: State<'_, AppCore>, name: String) -> Result<(), String> {
    emoji_remove_impl(&core, &name)
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{Delay, Rgba, RgbaImage};
    use yakluu_net::{MemoryStore, NetMode};

    fn still(w: u32, h: u32, format: ImageFormat) -> Vec<u8> {
        let img = DynamicImage::ImageRgba8(RgbaImage::from_fn(w, h, |x, y| {
            Rgba([x as u8, y as u8, 9, 255])
        }));
        let img = if format == ImageFormat::Jpeg {
            DynamicImage::ImageRgb8(img.into_rgb8())
        } else {
            img
        };
        let mut out = Cursor::new(Vec::new());
        img.write_to(&mut out, format).unwrap();
        out.into_inner()
    }

    /// `noise` makes frames that don't compress.
    fn animated(side: u32, n: u8, noise: bool) -> Vec<u8> {
        let mut out = Vec::new();
        {
            let mut enc = image::codecs::gif::GifEncoder::new_with_speed(&mut out, 30);
            for i in 0..n {
                let img = RgbaImage::from_fn(side, side, |x, y| {
                    if x < side / 4 {
                        Rgba([0, 0, 0, 0])
                    } else if noise {
                        let v = blake3::hash(&[x.to_le_bytes(), y.to_le_bytes(), [i; 4]].concat());
                        let v = v.as_bytes();
                        Rgba([v[0], v[1], v[2], 255])
                    } else {
                        Rgba([i * 40, 200, 0, 255])
                    }
                });
                let f = Frame::from_parts(img, 0, 0, Delay::from_numer_denom_ms(100, 1));
                enc.encode_frame(f).unwrap();
            }
        }
        out
    }

    fn dims(b: &[u8]) -> (u32, u32) {
        image::load_from_memory(b)
            .map(|i| (i.width(), i.height()))
            .unwrap()
    }

    #[test]
    fn stills_become_small_pngs() {
        for f in [
            ImageFormat::Png,
            ImageFormat::Jpeg,
            ImageFormat::WebP,
            ImageFormat::Gif,
        ] {
            let p = make_picture(&still(400, 200, f)).unwrap();
            assert_eq!(check_image(&p), Some("image/png"), "{f:?}");
            assert_eq!(dims(&p), (128, 64), "{f:?}");
        }
        // Small ones aren't blown up, and a very thin one keeps a pixel.
        assert_eq!(
            dims(&make_picture(&still(20, 30, ImageFormat::Png)).unwrap()),
            (20, 30)
        );
        assert_eq!(
            dims(&make_picture(&still(2000, 2, ImageFormat::Png)).unwrap()),
            (128, 1)
        );
    }

    #[test]
    fn sideways_phone_photos_are_turned() {
        let jpg = still(400, 200, ImageFormat::Jpeg);
        // EXIF saying "turn a quarter to the right" (orientation 6), after the JPEG's start.
        let mut exif =
            b"Exif\0\0MM\0*\0\0\0\x08\0\x01\x01\x12\0\x03\0\0\0\x01\0\x06\0\0\0\0\0\0".to_vec();
        let mut turned = jpg[..2].to_vec();
        turned.extend([0xFF, 0xE1]);
        turned.extend((exif.len() as u16 + 2).to_be_bytes());
        turned.append(&mut exif);
        turned.extend(&jpg[2..]);
        assert_eq!(dims(&make_picture(&turned).unwrap()), (64, 128));
    }

    #[test]
    fn small_animations_are_kept_as_they_are() {
        let g = animated(64, 3, false);
        assert_eq!(make_picture(&g).unwrap(), g);
    }

    #[test]
    fn odd_animations_are_made_again() {
        // It says it's 16 wide, but its frames are 64.
        let mut g = animated(64, 3, false);
        g[6..10].copy_from_slice(&[16, 0, 16, 0]);
        assert_eq!(check_image(&g), None);
        assert_eq!(check_image(&make_picture(&g).unwrap()), Some("image/gif"));
    }

    #[test]
    fn big_animations_are_shrunk_and_stay_animated_and_see_through() {
        let g = animated(600, 3, false);
        let p = make_picture(&g).unwrap();
        assert_eq!(check_image(&p), Some("image/gif"));
        let frames = GifDecoder::new(Cursor::new(&p))
            .unwrap()
            .into_frames()
            .collect_frames()
            .unwrap();
        assert_eq!(frames.len(), 3);
        assert_eq!(frames[0].buffer().dimensions(), (128, 128));
        assert_eq!(frames[2].delay().numer_denom_ms().0, 100);
        assert_eq!(frames[2].buffer().get_pixel(5, 60).0[3], 0);
        assert_eq!(frames[2].buffer().get_pixel(100, 60).0[3], 255);
    }

    #[test]
    fn unusable_files_are_refused() {
        assert_eq!(make_picture(b"<svg></svg>").unwrap_err(), WRONG_KIND);
        let mut cut = still(50, 50, ImageFormat::Png);
        cut.truncate(60);
        assert!(make_picture(&cut).is_err());
        let e = make_picture(&animated(200, 60, true)).unwrap_err();
        assert!(e.contains("512 KB"), "{e}");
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

    fn file(dir: &std::path::Path, name: &str, bytes: &[u8]) -> String {
        let p = dir.join(name);
        std::fs::write(&p, bytes).unwrap();
        p.to_string_lossy().into_owned()
    }

    fn names(list: &[EmojiRefView]) -> Vec<&str> {
        list.iter().map(|e| e.name.as_str()).collect()
    }

    #[tokio::test]
    async fn add_rename_remove() {
        let dir = tempfile::tempdir().unwrap();
        let core = core(dir.path()).await;
        let mut events = core.subscribe();
        let a = file(
            dir.path(),
            "Happy Cat.png",
            &still(10, 10, ImageFormat::Png),
        );
        let sub = dir.path().join("sub");
        std::fs::create_dir(&sub).unwrap();
        let b = file(&sub, "happy-cat.png", &still(11, 10, ImageFormat::Png));
        // The same picture twice is one emoji; two pictures of one name get two names.
        let list = emoji_add_impl(&core, &[a.clone(), b, a]).unwrap();
        assert_eq!(names(&list), ["happy_cat", "happy_cat2"]);
        assert_eq!(
            events.try_recv().unwrap(),
            UiEventView::Emojis { picture: None }
        );
        let url = emoji_image_impl(&core, &list[0].hash).unwrap().unwrap();
        assert!(url.starts_with("data:image/png;base64,"));
        assert_eq!(emoji_image_impl(&core, &"0".repeat(64)).unwrap(), None);

        assert_eq!(
            emoji_rename_impl(&core, "happy_cat", "no spaces").unwrap_err(),
            BAD_NAME
        );
        assert!(emoji_rename_impl(&core, "happy_cat", "happy_cat2").is_err());
        emoji_rename_impl(&core, "happy_cat", " :Kitty: ").unwrap();
        emoji_remove_impl(&core, "happy_cat2").unwrap();
        assert_eq!(names(&my_emojis_impl(&core).unwrap()), ["kitty"]);
    }

    #[tokio::test]
    async fn a_bad_file_keeps_the_ones_before_it() {
        let dir = tempfile::tempdir().unwrap();
        let core = core(dir.path()).await;
        let mut events = core.subscribe();
        let good = file(dir.path(), "good.png", &still(10, 10, ImageFormat::Png));
        let bad = file(dir.path(), "bad.png", b"text");
        let e = emoji_add_impl(&core, &[good, bad]).unwrap_err();
        assert!(e.contains("bad.png") && e.contains(WRONG_KIND), "{e}");
        assert_eq!(names(&my_emojis_impl(&core).unwrap()), ["good"]);
        assert_eq!(
            events.try_recv().unwrap(),
            UiEventView::Emojis { picture: None }
        );
    }

    #[tokio::test]
    async fn the_list_stops_at_200() {
        let dir = tempfile::tempdir().unwrap();
        let core = core(dir.path()).await;
        let store = &core.running().unwrap().store;
        for i in 0..MAX_EMOJIS {
            store
                .add_my_emoji(&format!("e{i}"), &i.to_le_bytes(), 1)
                .unwrap();
        }
        let f = file(dir.path(), "more.png", &still(10, 10, ImageFormat::Png));
        assert!(emoji_add_impl(&core, &[f]).unwrap_err().contains("200"));
        assert_eq!(my_emojis_impl(&core).unwrap().len(), MAX_EMOJIS);
    }

    #[test]
    fn free_names_stay_valid() {
        let long = "x".repeat(MAX_EMOJI_NAME);
        let taken = [EmojiRef {
            name: long.clone(),
            hash: [0; 32],
        }];
        let n = free_name(&long, &taken);
        assert!(valid_name(&n) && n.ends_with("x2"), "{n}");
    }
}
