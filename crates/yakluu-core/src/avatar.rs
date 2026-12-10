//! Profile picture checks: small, square 256×256, still images only.

pub const MAX_AVATAR: usize = 300 * 1024;

#[derive(Debug, thiserror::Error, Clone, PartialEq, Eq)]
#[error("Profile pictures must be an image under 300 KB.")]
pub struct AvatarError;

/// Checks size, format (PNG, JPEG or WebP), 256×256 dimensions, and that it isn't
/// animated. Only the header is decoded.
pub fn validate_avatar(bytes: &[u8]) -> Result<(), AvatarError> {
    use image::ImageFormat;
    if bytes.is_empty() || bytes.len() > MAX_AVATAR {
        return Err(AvatarError);
    }
    let format = image::guess_format(bytes).map_err(|_| AvatarError)?;
    if !matches!(
        format,
        ImageFormat::Png | ImageFormat::Jpeg | ImageFormat::WebP
    ) {
        return Err(AvatarError);
    }
    if is_animated(format, bytes) {
        return Err(AvatarError);
    }
    let dims = image::ImageReader::with_format(std::io::Cursor::new(bytes), format)
        .into_dimensions()
        .map_err(|_| AvatarError)?;
    if dims != (256, 256) {
        return Err(AvatarError);
    }
    Ok(())
}

fn is_animated(format: image::ImageFormat, bytes: &[u8]) -> bool {
    match format {
        // APNG carries an acTL chunk.
        image::ImageFormat::Png => bytes.windows(4).any(|w| w == b"acTL"),
        // Extended WebP sets the animation flag in its VP8X header.
        image::ImageFormat::WebP => {
            bytes.len() > 20 && &bytes[12..16] == b"VP8X" && bytes[20] & 0x02 != 0
        }
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::apply::apply_remote;
    use crate::model::{Contact, Event, EventBody};
    use crate::store::Store;

    pub(crate) fn png(w: u32, h: u32) -> Vec<u8> {
        let img = image::RgbImage::from_pixel(w, h, image::Rgb([120, 140, 255]));
        let mut out = std::io::Cursor::new(Vec::new());
        img.write_to(&mut out, image::ImageFormat::Png).unwrap();
        out.into_inner()
    }

    #[test]
    fn accepts_256_png() {
        assert_eq!(validate_avatar(&png(256, 256)), Ok(()));
    }

    #[test]
    fn rejects_text_file() {
        assert_eq!(validate_avatar(b"hello, not an image"), Err(AvatarError));
    }

    #[test]
    fn rejects_oversized() {
        let mut big = png(256, 256);
        big.resize(MAX_AVATAR + 1, 0);
        assert_eq!(validate_avatar(&big), Err(AvatarError));
    }

    #[test]
    fn rejects_wrong_dimensions() {
        assert_eq!(validate_avatar(&png(300, 256)), Err(AvatarError));
        assert_eq!(validate_avatar(&png(4000, 4000)), Err(AvatarError));
    }

    #[test]
    fn rejects_gif() {
        let mut out = std::io::Cursor::new(Vec::new());
        let img = image::RgbaImage::new(256, 256);
        if img.write_to(&mut out, image::ImageFormat::Gif).is_ok() {
            assert_eq!(validate_avatar(&out.into_inner()), Err(AvatarError));
        }
        let mut gif = b"GIF89a".to_vec();
        gif.extend_from_slice(&[0, 1, 0, 1, 0, 0, 0]);
        assert_eq!(validate_avatar(&gif), Err(AvatarError));
    }

    #[test]
    fn error_copy() {
        assert_eq!(
            AvatarError.to_string(),
            "Profile pictures must be an image under 300 KB."
        );
    }

    #[test]
    fn remote_profile_with_bad_avatar_keeps_name_drops_avatar() {
        let store = Store::open_in_memory(&[1; 32]).unwrap();
        let k = [5; 32];
        store
            .add_contact(&Contact {
                key: k,
                nickname: None,
                name: None,
                avatar: None,
                added_at: 0,
            })
            .unwrap();
        let ev = Event {
            id: [2; 16],
            ts: 1,
            body: EventBody::Profile {
                name: "Lucía".into(),
                avatar: Some(b"<script>".to_vec()),
            },
        };
        let applied = apply_remote(&store, &k, &ev).unwrap();
        assert!(applied.profile);
        let c = store.contact(&k).unwrap().unwrap();
        assert_eq!(c.name.as_deref(), Some("Lucía"));
        assert_eq!(c.avatar, None);
    }

    #[test]
    fn my_profile_with_bad_avatar_is_rejected() {
        let store = Store::open_in_memory(&[1; 32]).unwrap();
        let p = crate::model::Profile {
            name: "Me".into(),
            avatar: Some(vec![0; 10]),
        };
        assert!(crate::apply::set_my_profile_and_broadcast(&store, &p).is_err());
        assert!(crate::apply::set_my_profile_and_broadcast(
            &store,
            &crate::model::Profile {
                name: "Me".into(),
                avatar: Some(png(256, 256))
            }
        )
        .is_ok());
    }
}
