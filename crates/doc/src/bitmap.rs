//! Bitmaps: images in the document, kept as PNG data (what is saved) and decoded once, on first
//! use, into straight-alpha RGBA8 pixels for rendering. Shapes show them through
//! [`crate::Paint::Bitmap`]; an imported image is a rectangle filled with its bitmap.

use serde::{Deserialize, Deserializer, Serialize, Serializer};
use std::sync::{Arc, OnceLock};

/// Unique id of a bitmap in the document.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct BitmapId(pub u64);

/// Largest bitmap edge accepted (pixels).
pub const MAX_BITMAP_EDGE: u32 = 8192;

/// Decoded pixels: `width × height` straight-alpha RGBA8, row by row.
#[derive(Debug, PartialEq)]
pub struct Pixels {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

impl Pixels {
    /// The pixel at `(x, y)`, clamped to the edges, as straight RGBA in `0..=1`.
    pub fn at(&self, x: i64, y: i64) -> [f32; 4] {
        let (w, h) = (i64::from(self.width.max(1)), i64::from(self.height.max(1)));
        let (x, y) = (x.clamp(0, w - 1), y.clamp(0, h - 1));
        let i = ((y * w + x) * 4) as usize;
        match self.rgba.get(i..i + 4) {
            Some(p) => [p[0] as f32 / 255.0, p[1] as f32 / 255.0, p[2] as f32 / 255.0, p[3] as f32 / 255.0],
            None => [0.0; 4],
        }
    }
}

/// A bitmap in the document.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Bitmap {
    pub id: BitmapId,
    pub name: String,
    pub width: u32,
    pub height: u32,
    /// The image as PNG.
    #[serde(with = "base64_bytes")]
    pub png: Arc<Vec<u8>>,
    /// Allow Smoothing (ADR 0050): scaled or turned, the image is filtered between its pixels;
    /// off, each pixel stays a hard-edged square (pixel art). On unless a file says otherwise.
    #[serde(default = "yes", skip_serializing_if = "is_yes")]
    pub smoothing: bool,
    #[serde(skip)]
    decoded: Arc<OnceLock<Option<Arc<Pixels>>>>,
}

fn yes() -> bool {
    true
}

fn is_yes(b: &bool) -> bool {
    *b
}

impl PartialEq for Bitmap {
    fn eq(&self, o: &Bitmap) -> bool {
        // Every field is named, so a new one cannot be left out (`decoded` is a cache of `png`).
        let Bitmap { id, name, width, height, png, smoothing, decoded: _ } = self;
        *id == o.id && *name == o.name && *width == o.width && *height == o.height && *smoothing == o.smoothing && (Arc::ptr_eq(png, &o.png) || *png == o.png)
    }
}

impl Bitmap {
    /// A bitmap from PNG data. `None` when it isn't a readable PNG or is too large.
    pub fn from_png(id: BitmapId, name: impl Into<String>, png: Vec<u8>) -> Option<Bitmap> {
        let px = decode_png(&png)?;
        let (width, height) = (px.width, px.height);
        let decoded = OnceLock::new();
        let _ = decoded.set(Some(Arc::new(px)));
        Some(Bitmap { id, name: name.into(), width, height, png: Arc::new(png), smoothing: true, decoded: Arc::new(decoded) })
    }

    /// A bitmap from PNG, JPEG, BMP, WebP or GIF data (told apart by their signatures;
    /// non-PNG images become PNG, keeping the first frame of an animated GIF or WebP).
    pub fn from_image(id: BitmapId, name: impl Into<String>, data: Vec<u8>) -> Result<Bitmap, ImageError> {
        let png = image_to_png(data)?;
        Bitmap::from_png(id, name, png).ok_or(ImageError::Unreadable)
    }

    /// A bitmap from straight RGBA8 pixels, row by row (a decoded video frame, say). `None`
    /// when the size is empty, over [`MAX_BITMAP_EDGE`] or doesn't match the pixels.
    pub fn from_rgba(id: BitmapId, name: impl Into<String>, width: u32, height: u32, rgba: Vec<u8>) -> Option<Bitmap> {
        if width == 0 || height == 0 || width > MAX_BITMAP_EDGE || height > MAX_BITMAP_EDGE || rgba.len() != width as usize * height as usize * 4 {
            return None;
        }
        let png = encode_png(width, height, &rgba)?;
        let decoded = OnceLock::new();
        let _ = decoded.set(Some(Arc::new(Pixels { width, height, rgba })));
        Some(Bitmap { id, name: name.into(), width, height, png: Arc::new(png), smoothing: true, decoded: Arc::new(decoded) })
    }

    /// [`Bitmap::from_rgba`] for one picture of many (a video's frames, ADR 0116): only the
    /// PNG is kept, and the pixels are decoded again when the picture is first shown, so a
    /// long sequence costs its PNGs, not every frame's pixels at once.
    pub fn from_rgba_stored(id: BitmapId, name: impl Into<String>, width: u32, height: u32, rgba: &[u8]) -> Option<Bitmap> {
        if width == 0 || height == 0 || width > MAX_BITMAP_EDGE || height > MAX_BITMAP_EDGE || rgba.len() != width as usize * height as usize * 4 {
            return None;
        }
        let png = encode_png(width, height, rgba)?;
        Some(Bitmap { id, name: name.into(), width, height, png: Arc::new(png), smoothing: true, decoded: Arc::new(OnceLock::new()) })
    }

    /// The decoded pixels (decoded once and shared by every clone). `None` for unreadable data.
    pub fn pixels(&self) -> Option<Arc<Pixels>> {
        self.decoded.get_or_init(|| decode_png(&self.png).map(Arc::new)).clone()
    }
}

/// Decodes PNG data to straight RGBA8, whatever its colour type and bit depth.
pub fn decode_png(data: &[u8]) -> Option<Pixels> {
    let mut opts = craft_image_codecs::DecodeOptions::default();
    opts.limits.max_width = MAX_BITMAP_EDGE;
    opts.limits.max_height = MAX_BITMAP_EDGE;
    let img = craft_image_codecs::decode_as_with(craft_image_codecs::Format::Png, data, &opts).ok()?;
    let (width, height) = img.dimensions();
    if width == 0 || height == 0 || width > MAX_BITMAP_EDGE || height > MAX_BITMAP_EDGE {
        return None;
    }
    Some(Pixels { width, height, rgba: img.to_rgba8() })
}

/// Why image data can't become a bitmap.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ImageError {
    /// Not a PNG, JPEG, BMP, WebP or GIF.
    UnknownFormat,
    /// A supported image format that doesn't decode.
    Unreadable,
    /// Empty, or wider or taller than [`MAX_BITMAP_EDGE`].
    BadSize,
}

impl std::fmt::Display for ImageError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            ImageError::UnknownFormat => "not a PNG, JPEG, BMP, WebP or GIF image",
            ImageError::Unreadable => "a damaged or unsupported image",
            ImageError::BadSize => "the image is empty or larger than 8192 px a side",
        })
    }
}

impl std::error::Error for ImageError {}

/// PNG, JPEG, BMP, WebP or GIF data as PNG: PNG passes through; the others are decoded
/// (first frame only for animated GIF or WebP) and re-encoded losslessly.
pub fn image_to_png(data: Vec<u8>) -> Result<Vec<u8>, ImageError> {
    use craft_image_codecs::{CodecError, Format};
    let format = match craft_image_codecs::detect(&data) {
        Some(Format::Png) => return Ok(data),
        Some(f @ (Format::Jpeg | Format::Bmp | Format::WebP | Format::Gif)) => f,
        _ => return Err(ImageError::UnknownFormat),
    };
    let mut opts = craft_image_codecs::DecodeOptions::default();
    opts.limits.max_width = MAX_BITMAP_EDGE;
    opts.limits.max_height = MAX_BITMAP_EDGE;
    let img = craft_image_codecs::decode_as_with(format, &data, &opts).map_err(|e| match e {
        CodecError::LimitExceeded(_) => ImageError::BadSize,
        _ => ImageError::Unreadable,
    })?;
    let (w, h) = img.dimensions();
    if w == 0 || h == 0 || w > MAX_BITMAP_EDGE || h > MAX_BITMAP_EDGE {
        return Err(ImageError::BadSize);
    }
    encode_png(w, h, &img.to_rgba8()).ok_or(ImageError::Unreadable)
}

/// Straight RGBA8 pixels as PNG.
fn encode_png(w: u32, h: u32, rgba: &[u8]) -> Option<Vec<u8>> {
    let img = craft_image_codecs::Image::from_u8(w, h, craft_image_codecs::ChannelLayout::Rgba, rgba.to_vec()).ok()?;
    craft_image_codecs::encode(&img, craft_image_codecs::Format::Png, &craft_image_codecs::EncodeOptions::default()).ok()
}

/// Bytes as base64 text in files.
pub(crate) mod base64_bytes {
    use super::*;

    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

    pub fn encode(data: &[u8]) -> String {
        craft_mime::base64::STANDARD.encode(data)
    }

    pub fn decode(text: &str) -> Option<Vec<u8>> {
        let val = |c: u8| ALPHABET.iter().position(|&a| a == c).map(|v| v as u32);
        let clean: Vec<u8> = text.bytes().filter(|c| !c.is_ascii_whitespace()).collect();
        if !clean.len().is_multiple_of(4) {
            return None;
        }
        let mut out = Vec::with_capacity(clean.len() / 4 * 3);
        for q in clean.chunks(4) {
            let pad = q.iter().rev().take_while(|&&c| c == b'=').count();
            if pad > 2 {
                return None;
            }
            let mut n = 0u32;
            for (i, &c) in q.iter().enumerate() {
                n <<= 6;
                if i < 4 - pad {
                    n |= val(c)?;
                }
            }
            let bytes = [(n >> 16) as u8, (n >> 8) as u8, n as u8];
            out.extend_from_slice(bytes.get(..3 - pad)?);
        }
        Some(out)
    }

    pub fn serialize<S: Serializer>(data: &Arc<Vec<u8>>, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(&encode(data))
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<Arc<Vec<u8>>, D::Error> {
        let text = String::deserialize(d)?;
        decode(&text).map(Arc::new).ok_or_else(|| serde::de::Error::custom("bitmap data is not valid base64"))
    }
}

pub use base64_bytes::decode as base64_decode;
pub use base64_bytes::encode as base64_encode;

#[cfg(test)]
mod tests {
    use super::*;

    /// #447: a CMYK JPEG imported with scrambled colours (the decoder was asked for RGBA and
    /// wrote three bytes a pixel into four-byte rows). A 16 × 16 picture in quarters of cyan,
    /// magenta, yellow and grey comes out in those colours, opaque, every pixel in its place.
    #[test]
    fn a_cmyk_jpeg_imports_in_its_own_colours() {
        use craft_image_codecs::{ChannelLayout, EncodeOptions, Format, Image};
        // Ink amounts: full cyan, full magenta, full yellow, half black.
        let quarter = |x: u32, y: u32| -> [u8; 4] {
            match (x < 8, y < 8) {
                (true, true) => [255, 0, 0, 0],
                (false, true) => [0, 255, 0, 0],
                (true, false) => [0, 0, 255, 0],
                (false, false) => [0, 0, 0, 128],
            }
        };
        let cmyk: Vec<u8> = (0..16).flat_map(|y| (0..16).flat_map(move |x| quarter(x, y))).collect();
        let img = Image::from_u8(16, 16, ChannelLayout::Cmyk, cmyk).unwrap();
        let opts = EncodeOptions { jpeg_quality: 95, jpeg_chroma_subsampling: false, ..EncodeOptions::default() };
        let jpeg = craft_image_codecs::encode(&img, Format::Jpeg, &opts).unwrap();
        assert!(jpeg.starts_with(&[0xff, 0xd8, 0xff]));

        let png = image_to_png(jpeg).unwrap();
        let back = craft_image_codecs::decode(&png).unwrap();
        assert_eq!(back.dimensions(), (16, 16));
        let rgba = back.to_rgba8();
        let px = |x: usize, y: usize| -> [u8; 4] { [rgba[(y * 16 + x) * 4], rgba[(y * 16 + x) * 4 + 1], rgba[(y * 16 + x) * 4 + 2], rgba[(y * 16 + x) * 4 + 3]] };
        let near = |got: [u8; 4], want: [u8; 3]| got[3] == 255 && got.iter().zip(want).all(|(g, w)| g.abs_diff(w) <= 24);
        // Away from the seams between the quarters (JPEG blocks are 8 × 8, so they are exact).
        for (x, y, want, name) in [(3, 3, [0, 255, 255], "cyan"), (12, 3, [255, 0, 255], "magenta"), (3, 12, [255, 255, 0], "yellow"), (12, 12, [127, 127, 127], "grey")] {
            assert!(near(px(x, y), want), "{name} at ({x}, {y}) came out {:?}", px(x, y));
        }
        // Every pixel of a quarter is that quarter's colour: nothing smeared along the rows.
        for y in 0..8 {
            for x in 0..8 {
                assert!(near(px(x, y), [0, 255, 255]), "({x}, {y}) in the cyan quarter is {:?}", px(x, y));
                assert!(near(px(x + 8, y + 8), [127, 127, 127]), "({}, {}) in the grey quarter is {:?}", x + 8, y + 8, px(x + 8, y + 8));
            }
        }
    }

    fn png_of(w: u32, h: u32, rgba: &[u8]) -> Vec<u8> {
        encode_png(w, h, rgba).unwrap()
    }

    #[test]
    fn shared_base64_encoder_preserves_all_byte_remainders() {
        for (input, expected) in
            [("", ""), ("f", "Zg=="), ("fo", "Zm8="), ("foo", "Zm9v"), ("foob", "Zm9vYg=="), ("fooba", "Zm9vYmE="), ("foobar", "Zm9vYmFy")]
        {
            assert_eq!(base64_bytes::encode(input.as_bytes()), expected);
        }
        let all: Vec<u8> = (0..=255).cycle().take(513).collect();
        for len in 0..=all.len() {
            let encoded = base64_bytes::encode(&all[..len]);
            assert_eq!(encoded.len(), len.div_ceil(3) * 4);
            assert_eq!(encoded.bytes().rev().take_while(|b| *b == b'=').count(), (3 - len % 3) % 3);
            assert_eq!(base64_bytes::decode(&encoded).as_deref(), Some(&all[..len]));
        }
    }

    #[test]
    fn base64_round_trips() {
        for data in [&b""[..], b"f", b"fo", b"foo", b"foob", b"fooba", b"foobar", &[0, 255, 128, 7, 9]] {
            let e = base64_bytes::encode(data);
            assert_eq!(base64_bytes::decode(&e).as_deref(), Some(data), "{e}");
        }
        assert_eq!(base64_bytes::encode(b"foobar"), "Zm9vYmFy");
        assert!(base64_bytes::decode("abc").is_none());
        assert!(base64_bytes::decode("ab$=").is_none());
    }

    #[test]
    fn bitmaps_decode_once_and_survive_a_save() {
        let px = [255, 0, 0, 255, 0, 255, 0, 128];
        let b = Bitmap::from_png(BitmapId(3), "two", png_of(2, 1, &px)).unwrap();
        assert_eq!((b.width, b.height), (2, 1));
        let p = b.pixels().unwrap();
        assert_eq!(p.rgba, px);
        assert_eq!(p.at(1, 0), [0.0, 1.0, 0.0, 128.0 / 255.0]);
        assert_eq!(p.at(-5, 9), [1.0, 0.0, 0.0, 1.0], "clamped to the edge");
        let json = serde_json::to_string(&b).unwrap();
        let back: Bitmap = serde_json::from_str(&json).unwrap();
        assert_eq!(back, b);
        assert_eq!(back.pixels().unwrap().rgba, px, "decoded again after loading");
        assert!(Bitmap::from_png(BitmapId(1), "x", b"not a png".to_vec()).is_none());
        // Images in general: PNG passes through, other formats are told apart from damage.
        assert_eq!(Bitmap::from_image(BitmapId(4), "y", png_of(2, 1, &px)).unwrap().pixels().unwrap().rgba, px);
        assert_eq!(image_to_png(b"not an image".to_vec()).err(), Some(ImageError::UnknownFormat));
        assert_eq!(image_to_png(b"GIF89a".to_vec()).err(), Some(ImageError::Unreadable));
        assert_eq!(image_to_png(vec![0xff, 0xd8, 0xff, 0xe0, 0, 1]).err(), Some(ImageError::Unreadable));
    }

    #[test]
    fn bmp_webp_and_gif_import_and_truncated_files_fail_cleanly() {
        use craft_image_codecs::{ChannelLayout, EncodeOptions, Format, Image};
        let opaque = [255, 0, 0, 255, 0, 255, 0, 255, 0, 0, 255, 255, 255, 255, 0, 255];
        let with_alpha = [255, 0, 0, 255, 0, 255, 0, 128, 0, 0, 255, 255, 255, 255, 0, 0];

        // 24-bit BMP: RGB pixels survive lossless re-encoding to PNG.
        let rgb: Vec<u8> = opaque.as_chunks::<4>().0.iter().flat_map(|p| [p[0], p[1], p[2]]).collect();
        let bmp = craft_image_codecs::encode(&Image::from_u8(2, 2, ChannelLayout::Rgb, rgb).unwrap(), Format::Bmp, &EncodeOptions::default()).unwrap();
        assert!(bmp.starts_with(b"BM"));
        let b = Bitmap::from_image(BitmapId(10), "tile.bmp", bmp.clone()).unwrap();
        assert_eq!((b.width, b.height), (2, 2));
        assert!(b.png.starts_with(b"\x89PNG"));
        assert_eq!(b.pixels().unwrap().rgba, opaque);
        assert!(image_to_png(bmp[..14].to_vec()).is_err(), "truncated BMP header fails cleanly");
        assert!(image_to_png(bmp[..bmp.len() - 4].to_vec()).is_err(), "truncated BMP pixels fail cleanly");

        // Lossless WebP: dimensions, colours and alpha channel survive.
        let webp_opts = EncodeOptions { webp_lossless: true, ..EncodeOptions::default() };
        let webp = craft_image_codecs::encode(&Image::from_u8(2, 2, ChannelLayout::Rgba, with_alpha.to_vec()).unwrap(), Format::WebP, &webp_opts).unwrap();
        assert!(webp.starts_with(b"RIFF") && &webp[8..12] == b"WEBP");
        let w = Bitmap::from_image(BitmapId(11), "tile.webp", webp.clone()).unwrap();
        assert_eq!((w.width, w.height), (2, 2));
        assert!(w.png.starts_with(b"\x89PNG"));
        assert_eq!(w.pixels().unwrap().rgba, with_alpha);
        assert!(image_to_png(webp[..16].to_vec()).is_err(), "truncated WebP fails cleanly");

        // GIF: dimensions and palette colours survive; truncated GIF errors cleanly.
        let gif = craft_image_codecs::encode(&Image::from_u8(2, 2, ChannelLayout::Rgba, opaque.to_vec()).unwrap(), Format::Gif, &EncodeOptions::default()).unwrap();
        assert!(gif.starts_with(b"GIF8"));
        let g = Bitmap::from_image(BitmapId(12), "tile.gif", gif.clone()).unwrap();
        assert_eq!((g.width, g.height), (2, 2));
        assert!(g.png.starts_with(b"\x89PNG"));
        let gpx = g.pixels().unwrap();
        assert!(gpx.at(0, 0)[0] > 0.9 && gpx.at(0, 0)[1] < 0.1 && gpx.at(0, 0)[2] < 0.1, "red: {:?}", gpx.at(0, 0));
        assert!(gpx.at(1, 0)[1] > 0.9 && gpx.at(1, 0)[0] < 0.1 && gpx.at(1, 0)[2] < 0.1, "green: {:?}", gpx.at(1, 0));
        assert!(gpx.at(0, 1)[2] > 0.9 && gpx.at(0, 1)[0] < 0.1 && gpx.at(0, 1)[1] < 0.1, "blue: {:?}", gpx.at(0, 1));
        assert!(gpx.at(1, 1)[0] > 0.9 && gpx.at(1, 1)[1] > 0.9 && gpx.at(1, 1)[2] < 0.1, "yellow: {:?}", gpx.at(1, 1));
        assert_eq!(image_to_png(gif[..12].to_vec()).err(), Some(ImageError::Unreadable));

        // Formats craft-image-codecs recognizes that AniCraft doesn't import stay UnknownFormat.
        assert_eq!(image_to_png(b"II*\0\x08\0\0\0".to_vec()).err(), Some(ImageError::UnknownFormat));
    }
}
