//! Publish Settings (ADR 0060): which formats File › Publish writes, each with its options and
//! output name, kept in the document as Animate keeps them.
//!
//! Every format is always present, in the fixed order Publish runs them; a format is on or off.
//! Outputs are templates relative to the document's folder: `{name}` is the document's file name
//! without its extension. A file written before publish settings existed has none and gets
//! [`PublishProfile::default`] (the HTML canvas page on, the rest off) the first time it opens.

use serde::{Deserialize, Serialize};

/// The formats File › Publish can write, in the order it writes them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PublishFormat {
    Html,
    Gif,
    Apng,
    Webp,
    Video,
    Lottie,
    SpriteSheet,
    PngSequence,
    Png,
    Svg,
    Audio,
}

impl PublishFormat {
    /// Every format, in the order Publish runs them.
    pub const ALL: [PublishFormat; 11] = [
        PublishFormat::Html,
        PublishFormat::Gif,
        PublishFormat::Apng,
        PublishFormat::Webp,
        PublishFormat::Video,
        PublishFormat::Lottie,
        PublishFormat::SpriteSheet,
        PublishFormat::PngSequence,
        PublishFormat::Png,
        PublishFormat::Svg,
        PublishFormat::Audio,
    ];

    /// The stable key used by commands and the file format.
    pub fn key(self) -> &'static str {
        match self {
            PublishFormat::Html => "html",
            PublishFormat::Gif => "gif",
            PublishFormat::Apng => "apng",
            PublishFormat::Webp => "webp",
            PublishFormat::Video => "video",
            PublishFormat::Lottie => "lottie",
            PublishFormat::SpriteSheet => "sprite_sheet",
            PublishFormat::PngSequence => "png_sequence",
            PublishFormat::Png => "png",
            PublishFormat::Svg => "svg",
            PublishFormat::Audio => "audio",
        }
    }

    pub fn from_key(key: &str) -> Option<PublishFormat> {
        PublishFormat::ALL.into_iter().find(|f| f.key() == key)
    }

    /// The English name of the format (translated where it is drawn).
    pub fn label(self) -> &'static str {
        match self {
            PublishFormat::Html => "HTML canvas",
            PublishFormat::Gif => "Animated GIF",
            PublishFormat::Apng => "Animated PNG",
            PublishFormat::Webp => "Animated WebP",
            PublishFormat::Video => "Video",
            PublishFormat::Lottie => "Lottie",
            PublishFormat::SpriteSheet => "Sprite sheet",
            PublishFormat::PngSequence => "PNG sequence",
            PublishFormat::Png => "PNG image",
            PublishFormat::Svg => "SVG image",
            PublishFormat::Audio => "Audio",
        }
    }

    /// The output a new profile gives the format.
    pub fn default_output(self) -> &'static str {
        match self {
            PublishFormat::Html => "{name}.html",
            PublishFormat::Gif => "{name}.gif",
            // Not {name}.png: the PNG image has that.
            PublishFormat::Apng => "{name}_animated.png",
            PublishFormat::Webp => "{name}.webp",
            PublishFormat::Video => "{name}.mp4",
            PublishFormat::Lottie => "{name}.json",
            PublishFormat::SpriteSheet => "{name}_sheet.png",
            PublishFormat::PngSequence => "{name}_frames",
            PublishFormat::Png => "{name}.png",
            PublishFormat::Svg => "{name}.svg",
            PublishFormat::Audio => "{name}.wav",
        }
    }

    /// The file extensions the output may end in (none for the PNG sequence: a folder).
    pub fn extensions(self) -> &'static [&'static str] {
        match self {
            PublishFormat::Html => &["html", "htm"],
            PublishFormat::Gif => &["gif"],
            PublishFormat::Apng => &["png", "apng"],
            PublishFormat::Webp => &["webp"],
            PublishFormat::Video => &["mp4", "webm"],
            PublishFormat::Lottie => &["json"],
            PublishFormat::SpriteSheet | PublishFormat::Png => &["png"],
            PublishFormat::PngSequence => &[],
            PublishFormat::Svg => &["svg"],
            PublishFormat::Audio => &["wav"],
        }
    }
}

/// Longest output template, in characters.
pub const MAX_OUTPUT_CHARS: usize = 512;
/// Longest HTML page title, in characters.
pub const MAX_TITLE_CHARS: usize = 256;
/// Largest export scale.
pub const MAX_PUBLISH_SCALE: f32 = 8.0;
/// Most plays an animated PNG or WebP's loop count says (WebP stores it in 16 bits).
pub const MAX_PLAYS: u32 = 65_535;

/// Movie frames to publish (every scene in order, 0-based): `None` ends are the movie's ends.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct FrameRange {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub from: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub to: Option<u32>,
}

macro_rules! format_settings {
    ($(#[$meta:meta])* $name:ident, $format:expr, $enabled:expr, { $($(#[$fmeta:meta])* $field:ident : $ty:ty = $default:expr),* $(,)? }) => {
        $(#[$meta])*
        #[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
        #[serde(default)]
        pub struct $name {
            /// Publish writes this format.
            pub enabled: bool,
            /// A path relative to the document's folder; `{name}` is the document's name.
            pub output: String,
            $($(#[$fmeta])* pub $field: $ty,)*
        }
        impl Default for $name {
            fn default() -> Self {
                $name { enabled: $enabled, output: $format.default_output().to_string(), $($field: $default,)* }
            }
        }
    };
}

format_settings!(
    /// The movie as one web page (`file.export_html`, ADR 0028).
    HtmlSettings, PublishFormat::Html, true, {
        /// The page's title; empty: the output's file name.
        title: String = String::new(),
        sound: bool = true,
        fit: bool = true,
    }
);
format_settings!(
    /// An animated GIF (`file.export_gif`).
    GifSettings, PublishFormat::Gif, false, {
        range: FrameRange = FrameRange::default(),
        scale: f32 = 1.0,
        #[serde(rename = "loop")]
        looping: bool = true,
    }
);
format_settings!(
    /// An animated PNG: full colour, real alpha (`file.export_apng`, ADR 0063).
    ApngSettings, PublishFormat::Apng, false, {
        range: FrameRange = FrameRange::default(),
        scale: f32 = 1.0,
        /// How many times it plays; 0: forever.
        #[serde(rename = "loop")]
        plays: u32 = 0,
        /// The stage colour behind it; off: transparent.
        background: bool = false,
    }
);
format_settings!(
    /// An animated WebP, lossless (`file.export_webp`, ADR 0063).
    WebpSettings, PublishFormat::Webp, false, {
        range: FrameRange = FrameRange::default(),
        scale: f32 = 1.0,
        /// How many times it plays; 0: forever.
        #[serde(rename = "loop")]
        plays: u32 = 0,
        /// The stage colour behind it; off: transparent.
        background: bool = false,
    }
);
format_settings!(
    /// MP4 (our own encoder, ADR 0149) or WebM through the user's ffmpeg (`file.export_video`).
    VideoSettings, PublishFormat::Video, false, {
        range: FrameRange = FrameRange::default(),
        scale: f32 = 1.0,
        audio: bool = true,
        /// Quality, bitrate limit, keyframes, profile and colour detail (#752); each left out is
        /// the encoder's usual choice.
        #[serde(flatten)]
        encoding: VideoEncoding = VideoEncoding::default(),
    }
);
format_settings!(
    /// A Lottie animation (`file.export_lottie`).
    LottieSettings, PublishFormat::Lottie, false, {
        range: FrameRange = FrameRange::default(),
        background: bool = false,
    }
);
format_settings!(
    /// A sprite sheet and its JSON frame map (`file.export_sprite_sheet`).
    SpriteSheetSettings, PublishFormat::SpriteSheet, false, {
        range: FrameRange = FrameRange::default(),
        scale: f32 = 1.0,
        /// 0: as square as it can be.
        columns: u32 = 0,
        padding: u32 = 0,
        background: bool = false,
    }
);
format_settings!(
    /// One PNG per frame in a folder (`file.export_png_sequence`).
    PngSequenceSettings, PublishFormat::PngSequence, false, {
        range: FrameRange = FrameRange::default(),
        scale: f32 = 1.0,
        /// The stage colour behind each frame; off: transparent (#536).
        background: bool = true,
    }
);
format_settings!(
    /// One frame as a PNG (`file.export_png`).
    PngSettings, PublishFormat::Png, false, {
        /// The movie frame (0-based, every scene in order).
        frame: u32 = 0,
        scale: f32 = 1.0,
        /// The stage colour behind it; off: transparent (#536).
        background: bool = true,
    }
);
format_settings!(
    /// One frame as an SVG (`file.export_svg`).
    SvgSettings, PublishFormat::Svg, false, {
        /// The movie frame (0-based, every scene in order).
        frame: u32 = 0,
    }
);
format_settings!(
    /// The movie's soundtrack as a WAV (`file.export_audio`).
    AudioSettings, PublishFormat::Audio, false, {
        range: FrameRange = FrameRange::default(),
        rate: u32 = 44_100,
        /// 16, 24, or 32 (float).
        bits: u32 = 16,
    }
);

/// The kind of video a file name asks for: `.webm` is WebM (VP9), `.mp4`, `.m4v` and `.mov`
/// are H.264.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VideoContainer {
    WebM,
    Mp4,
}

impl VideoContainer {
    /// The kind of file Publish writes for the Video output template `output` in a document
    /// named `name` (unknown while it is unsaved): by the extension of the name Publish makes,
    /// `{name}` filled in (a document `walk.mp4.anicraft` makes `walk.mp4` of `{name}`), and
    /// MP4 when that has none, as Publish names it (`.mp4` first). `None` for an extension
    /// Publish refuses.
    pub fn of_output(output: &str, name: Option<&str>) -> Option<Self> {
        let filled = output.trim().replace("{name}", name.unwrap_or("untitled"));
        match std::path::Path::new(&filled).extension() {
            None => Self::from_extension(PublishFormat::Video.extensions().first()?),
            Some(e) => Self::from_extension(e.to_str()?),
        }
    }

    /// From a file extension, without its dot, in any case.
    pub fn from_extension(ext: &str) -> Option<Self> {
        match ext.trim().to_ascii_lowercase().as_str() {
            "webm" => Some(VideoContainer::WebM),
            "mp4" | "m4v" | "mov" => Some(VideoContainer::Mp4),
            _ => None,
        }
    }

    /// The highest `crf` the encoder takes: 63 for VP9, 51 for H.264.
    pub fn max_crf(self) -> u32 {
        match self {
            VideoContainer::WebM => 63,
            VideoContainer::Mp4 => 51,
        }
    }

    /// The `crf` used when none is set: VP9's for WebM, the built-in H.264 encoder's for MP4
    /// (ADR 0149).
    pub fn default_crf(self) -> u32 {
        match self {
            VideoContainer::WebM => 30,
            VideoContainer::Mp4 => 14,
        }
    }

    /// The `crf` ffmpeg is given when none is set. Its MP4 (x264) scale is not ours.
    pub fn ffmpeg_crf(self) -> u32 {
        match self {
            VideoContainer::WebM => self.default_crf(),
            VideoContainer::Mp4 => 18,
        }
    }
}

/// An H.264 profile: which players can decode the video. Baseline suits the oldest phones,
/// High is what most players expect, and the 4:2:2 and 4:4:4 profiles keep more colour for
/// editing, which fewer players read. WebM has no such choice.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum VideoProfile {
    Baseline,
    Main,
    High,
    High422,
    High444,
}

impl VideoProfile {
    pub const ALL: [VideoProfile; 5] = [VideoProfile::Baseline, VideoProfile::Main, VideoProfile::High, VideoProfile::High422, VideoProfile::High444];

    /// The name in commands and files, which is also ffmpeg's.
    pub fn key(self) -> &'static str {
        match self {
            VideoProfile::Baseline => "baseline",
            VideoProfile::Main => "main",
            VideoProfile::High => "high",
            VideoProfile::High422 => "high422",
            VideoProfile::High444 => "high444",
        }
    }

    pub fn from_key(k: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|p| p.key() == k)
    }

    /// Whether this profile can carry pictures stored as `pf`.
    pub fn takes(self, pf: PixelFormat) -> bool {
        match self {
            VideoProfile::Baseline | VideoProfile::Main | VideoProfile::High => pf == PixelFormat::Yuv420p,
            VideoProfile::High422 => pf != PixelFormat::Yuv444p,
            VideoProfile::High444 => true,
        }
    }
}

/// How much colour detail each picture keeps: 4:2:0 halves it across and down (every player
/// reads it), 4:2:2 halves it across, 4:4:4 keeps all of it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PixelFormat {
    #[default]
    Yuv420p,
    Yuv422p,
    Yuv444p,
}

impl PixelFormat {
    pub const ALL: [PixelFormat; 3] = [PixelFormat::Yuv420p, PixelFormat::Yuv422p, PixelFormat::Yuv444p];

    /// The name in commands and files, which is also ffmpeg's.
    pub fn key(self) -> &'static str {
        match self {
            PixelFormat::Yuv420p => "yuv420p",
            PixelFormat::Yuv422p => "yuv422p",
            PixelFormat::Yuv444p => "yuv444p",
        }
    }

    pub fn from_key(k: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|p| p.key() == k)
    }
}

/// Lowest bitrate limit, in kbit/s.
pub const MIN_VIDEO_KBITS: u32 = 50;
/// Highest bitrate limit, in kbit/s.
pub const MAX_VIDEO_KBITS: u32 = 200_000;
/// Longest keyframe interval, in frames.
pub const MAX_KEYFRAME_INTERVAL: u32 = 3_600;

/// How a video is encoded (#752). Each setting is optional; left out, the export uses the
/// encoder's defaults: for MP4 the built-in encoder's (crf 14, High, 4:2:0, a keyframe at least
/// every 2 seconds; ADR 0149), for WebM and ffmpeg's MP4 the ones used before these settings
/// (crf 30 or 18, 4:2:0, and ffmpeg's own keyframes, rate and profile).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct VideoEncoding {
    /// Constant quality: lower is better and bigger (0 to 51 for H.264, 0 to 63 for VP9).
    #[serde(skip_serializing_if = "Option::is_none", deserialize_with = "whole_or_none")]
    pub crf: Option<u32>,
    /// The video stream's bitrate limit, in kbit/s (sound comes on top). H.264 keeps to it over
    /// a two-second buffer, so it can briefly go above; VP9 aims to stay under it, and hard
    /// content can go above it.
    #[serde(skip_serializing_if = "Option::is_none", deserialize_with = "whole_or_none")]
    pub max_bitrate: Option<u32>,
    /// The most frames from one keyframe to the next.
    #[serde(skip_serializing_if = "Option::is_none", deserialize_with = "whole_or_none")]
    pub keyframe_interval: Option<u32>,
    /// H.264 only.
    #[serde(skip_serializing_if = "Option::is_none", deserialize_with = "known_or_none")]
    pub h264_profile: Option<VideoProfile>,
    #[serde(skip_serializing_if = "Option::is_none", deserialize_with = "known_or_none")]
    pub pixel_format: Option<PixelFormat>,
}

/// A name with a key, read leniently by [`known_or_none`].
trait Keyed: Sized {
    fn from_key(k: &str) -> Option<Self>;
}

impl Keyed for VideoProfile {
    fn from_key(k: &str) -> Option<Self> {
        VideoProfile::from_key(k)
    }
}

impl Keyed for PixelFormat {
    fn from_key(k: &str) -> Option<Self> {
        PixelFormat::from_key(k)
    }
}

/// A name this version doesn't know (written by a newer one) reads as no setting, the
/// encoder's choice, so the document and the presets that hold it still open.
fn known_or_none<'de, D: serde::Deserializer<'de>, T: Keyed>(d: D) -> Result<Option<T>, D::Error> {
    Ok(Option::<String>::deserialize(d)?.and_then(|k| T::from_key(&k)))
}

/// A number a setting can't hold (negative, a fraction, or above `u32`) reads as no setting too,
/// so the file opens; [`VideoEncoding::sanitize`] then leaves out what is over a setting's limits.
fn whole_or_none<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<u32>, D::Error> {
    let whole = |n: &f64| n.fract() == 0.0 && (0.0..=f64::from(u32::MAX)).contains(n);
    Ok(Option::<f64>::deserialize(d)?.filter(whole).map(|n| n as u32))
}

/// An MP4 setting the built-in encoder doesn't have, so ffmpeg has to make the video
/// ([`VideoEncoding::needs_ffmpeg`], ADR 0149).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NeedsFfmpeg {
    /// `crf` 0.
    Lossless,
    /// `crf` and `max_bitrate` together.
    QualityAndLimit,
    /// The 4:2:2 or 4:4:4 profile.
    Profile(VideoProfile),
    /// 4:2:2 or 4:4:4 colour.
    Colour(PixelFormat),
}

impl NeedsFfmpeg {
    /// The setting and what to change, for a command's error.
    pub fn message(self) -> String {
        match self {
            NeedsFfmpeg::Lossless => "the built-in encoder has no lossless video ('crf' 0): use a 'crf' from 1 to 51".to_string(),
            NeedsFfmpeg::QualityAndLimit => "the built-in encoder takes 'crf' or 'max_bitrate', not both: leave one out".to_string(),
            NeedsFfmpeg::Profile(p) => format!("the built-in encoder has no h264_profile '{}': choose baseline, main or high, or leave it out", p.key()),
            NeedsFfmpeg::Colour(pf) => format!("the built-in encoder has no {} colour: use pixel_format yuv420p, or leave it out", pf.key()),
        }
    }
}

/// Why encoder settings can't make a video ([`VideoEncoding::problem`]). The shell words each
/// for its rows; [`VideoProblem::message`] is the wording for commands, with their keys.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VideoProblem {
    /// `crf` above what the encoder takes; `mp4` when that is H.264's limit.
    Crf { max: u32, mp4: bool },
    Bitrate,
    KeyframeInterval,
    /// The profile can't hold pictures stored this way.
    ProfileColour { profile: VideoProfile, pixel_format: PixelFormat },
    /// An H.264 profile for a WebM.
    ProfileOnWebm,
    /// Lossless H.264 (`crf` 0) under a profile other than high444.
    LosslessProfile,
    /// Lossless H.264 with a bitrate limit, which the encoder ignores.
    LosslessLimit,
}

impl VideoProblem {
    /// The settings it is about: a request that sets any of them must not leave it.
    pub fn keys(self) -> &'static [&'static str] {
        match self {
            VideoProblem::Crf { .. } => &["crf"],
            VideoProblem::Bitrate => &["max_bitrate"],
            VideoProblem::KeyframeInterval => &["keyframe_interval"],
            VideoProblem::ProfileColour { .. } => &["h264_profile", "pixel_format"],
            VideoProblem::ProfileOnWebm => &["h264_profile"],
            VideoProblem::LosslessProfile => &["crf", "h264_profile"],
            VideoProblem::LosslessLimit => &["crf", "max_bitrate"],
        }
    }

    /// In words, for a command's error.
    pub fn message(self) -> String {
        match self {
            VideoProblem::Crf { max, mp4: true } => format!("'crf' must be 0 to {max} for MP4 (H.264)"),
            VideoProblem::Crf { max, mp4: false } => format!("'crf' must be 0 to {max}"),
            VideoProblem::Bitrate => format!("'max_bitrate' must be {MIN_VIDEO_KBITS} to {MAX_VIDEO_KBITS} (kbit/s)"),
            VideoProblem::KeyframeInterval => format!("'keyframe_interval' must be 1 to {MAX_KEYFRAME_INTERVAL} frames"),
            VideoProblem::ProfileColour { profile, pixel_format } => {
                let instead = if pixel_format == PixelFormat::Yuv444p { "high444" } else { "high422 or high444" };
                format!("h264_profile '{}' can't hold {} pictures: choose {instead}, or pixel_format yuv420p", profile.key(), pixel_format.key())
            }
            VideoProblem::ProfileOnWebm => "'h264_profile' is for MP4 (H.264); WebM (VP9) chooses its own from the pixel format".to_string(),
            VideoProblem::LosslessProfile => "'crf' 0 is lossless, which only h264_profile high444 holds".to_string(),
            VideoProblem::LosslessLimit => "a lossless video ('crf' 0) can't keep to a bitrate limit".to_string(),
        }
    }
}

impl VideoEncoding {
    /// The first of these settings the built-in MP4 encoder can't follow, or `None`.
    pub fn needs_ffmpeg(&self) -> Option<NeedsFfmpeg> {
        if self.crf == Some(0) {
            Some(NeedsFfmpeg::Lossless)
        } else if self.crf.is_some() && self.max_bitrate.is_some() {
            Some(NeedsFfmpeg::QualityAndLimit)
        } else if let Some(p @ (VideoProfile::High422 | VideoProfile::High444)) = self.h264_profile {
            Some(NeedsFfmpeg::Profile(p))
        } else {
            self.pixel_format.filter(|pf| *pf != PixelFormat::Yuv420p).map(NeedsFfmpeg::Colour)
        }
    }

    /// Why these settings can't make a video: the first reason, or `None`. `container` is the
    /// kind of file when it is known; the checks that depend on it wait until then.
    pub fn problem(&self, container: Option<VideoContainer>) -> Option<VideoProblem> {
        self.problems(container).into_iter().next()
    }

    /// Every reason these settings can't make a video, in a fixed order.
    pub fn problems(&self, container: Option<VideoContainer>) -> Vec<VideoProblem> {
        let mut out = Vec::new();
        let max_crf = container.map_or(VideoContainer::WebM.max_crf(), VideoContainer::max_crf);
        if self.crf.is_some_and(|c| c > max_crf) {
            out.push(VideoProblem::Crf { max: max_crf, mp4: container == Some(VideoContainer::Mp4) });
        }
        if self.max_bitrate.is_some_and(|b| !(MIN_VIDEO_KBITS..=MAX_VIDEO_KBITS).contains(&b)) {
            out.push(VideoProblem::Bitrate);
        }
        if self.keyframe_interval.is_some_and(|k| !(1..=MAX_KEYFRAME_INTERVAL).contains(&k)) {
            out.push(VideoProblem::KeyframeInterval);
        }
        let pixel_format = self.pixel_format.unwrap_or_default();
        if let Some(profile) = self.h264_profile
            && !profile.takes(pixel_format)
        {
            out.push(VideoProblem::ProfileColour { profile, pixel_format });
        }
        if container == Some(VideoContainer::WebM) && self.h264_profile.is_some() {
            out.push(VideoProblem::ProfileOnWebm);
        }
        if container == Some(VideoContainer::Mp4) && self.crf == Some(0) {
            if self.h264_profile.is_some_and(|p| p != VideoProfile::High444) {
                out.push(VideoProblem::LosslessProfile);
            }
            if self.max_bitrate.is_some() {
                out.push(VideoProblem::LosslessLimit);
            }
        }
        out
    }

    /// Leaves out what [`Self::problem`] refuses whatever the kind of file, for settings read
    /// from a file: numbers out of range, then a profile that can't hold the pixel format (a
    /// name this version doesn't know is already left out as it is read). What depends on the
    /// kind of file is checked when the video is made, so a document publishes the same before
    /// and after it is saved and opened again.
    pub fn sanitize(&mut self) {
        self.crf = self.crf.filter(|c| *c <= VideoContainer::WebM.max_crf());
        self.max_bitrate = self.max_bitrate.filter(|b| (MIN_VIDEO_KBITS..=MAX_VIDEO_KBITS).contains(b));
        self.keyframe_interval = self.keyframe_interval.filter(|k| (1..=MAX_KEYFRAME_INTERVAL).contains(k));
        if self.problem(None).is_some() {
            self.h264_profile = None;
        }
    }
}

/// What File › Publish writes: every format with its options (ADR 0060).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct PublishProfile {
    pub html: HtmlSettings,
    pub gif: GifSettings,
    pub apng: ApngSettings,
    pub webp: WebpSettings,
    pub video: VideoSettings,
    pub lottie: LottieSettings,
    pub sprite_sheet: SpriteSheetSettings,
    pub png_sequence: PngSequenceSettings,
    pub png: PngSettings,
    pub svg: SvgSettings,
    pub audio: AudioSettings,
}

fn clean_scale(s: f32) -> f32 {
    if s.is_finite() && s > 0.0 { s.min(MAX_PUBLISH_SCALE) } else { 1.0 }
}

fn clip(s: &mut String, max: usize) {
    if s.chars().count() > max {
        *s = s.chars().take(max).collect();
    }
}

impl PublishProfile {
    pub fn is_default(&self) -> bool {
        *self == PublishProfile::default()
    }

    /// Whether Publish writes `f`, and its output template.
    pub fn target(&self, f: PublishFormat) -> (bool, &str) {
        match f {
            PublishFormat::Html => (self.html.enabled, &self.html.output),
            PublishFormat::Gif => (self.gif.enabled, &self.gif.output),
            PublishFormat::Apng => (self.apng.enabled, &self.apng.output),
            PublishFormat::Webp => (self.webp.enabled, &self.webp.output),
            PublishFormat::Video => (self.video.enabled, &self.video.output),
            PublishFormat::Lottie => (self.lottie.enabled, &self.lottie.output),
            PublishFormat::SpriteSheet => (self.sprite_sheet.enabled, &self.sprite_sheet.output),
            PublishFormat::PngSequence => (self.png_sequence.enabled, &self.png_sequence.output),
            PublishFormat::Png => (self.png.enabled, &self.png.output),
            PublishFormat::Svg => (self.svg.enabled, &self.svg.output),
            PublishFormat::Audio => (self.audio.enabled, &self.audio.output),
        }
    }

    /// `f`'s on/off switch and output template, to change.
    pub fn target_mut(&mut self, f: PublishFormat) -> (&mut bool, &mut String) {
        match f {
            PublishFormat::Html => (&mut self.html.enabled, &mut self.html.output),
            PublishFormat::Gif => (&mut self.gif.enabled, &mut self.gif.output),
            PublishFormat::Apng => (&mut self.apng.enabled, &mut self.apng.output),
            PublishFormat::Webp => (&mut self.webp.enabled, &mut self.webp.output),
            PublishFormat::Video => (&mut self.video.enabled, &mut self.video.output),
            PublishFormat::Lottie => (&mut self.lottie.enabled, &mut self.lottie.output),
            PublishFormat::SpriteSheet => (&mut self.sprite_sheet.enabled, &mut self.sprite_sheet.output),
            PublishFormat::PngSequence => (&mut self.png_sequence.enabled, &mut self.png_sequence.output),
            PublishFormat::Png => (&mut self.png.enabled, &mut self.png.output),
            PublishFormat::Svg => (&mut self.svg.enabled, &mut self.svg.output),
            PublishFormat::Audio => (&mut self.audio.enabled, &mut self.audio.output),
        }
    }

    /// The formats that are on, in publishing order.
    pub fn enabled(&self) -> Vec<PublishFormat> {
        PublishFormat::ALL.into_iter().filter(|f| self.target(*f).0).collect()
    }

    /// Brings every value into range, so whatever a file holds, publishing can run: scales in
    /// (0, 8], a known sample rate and bit depth, bounded text.
    pub fn sanitize(&mut self) {
        for f in PublishFormat::ALL {
            let (_, output) = self.target_mut(f);
            clip(output, MAX_OUTPUT_CHARS);
            if output.trim().is_empty() {
                *output = f.default_output().to_string();
            }
        }
        clip(&mut self.html.title, MAX_TITLE_CHARS);
        for s in [&mut self.gif.scale, &mut self.apng.scale, &mut self.webp.scale, &mut self.video.scale, &mut self.sprite_sheet.scale, &mut self.png_sequence.scale, &mut self.png.scale] {
            *s = clean_scale(*s);
        }
        self.sprite_sheet.padding = self.sprite_sheet.padding.min(256);
        self.apng.plays = self.apng.plays.min(MAX_PLAYS);
        self.webp.plays = self.webp.plays.min(MAX_PLAYS);
        self.sprite_sheet.columns = self.sprite_sheet.columns.min(10_000);
        self.video.encoding.sanitize();
        self.audio.rate = self.audio.rate.clamp(8_000, 192_000);
        if !matches!(self.audio.bits, 16 | 24 | 32) {
            self.audio.bits = 16;
        }
        for r in [&mut self.gif.range, &mut self.apng.range, &mut self.webp.range, &mut self.video.range, &mut self.lottie.range, &mut self.sprite_sheet.range, &mut self.png_sequence.range, &mut self.audio.range] {
            if let (Some(a), Some(b)) = (r.from, r.to)
                && b < a
            {
                *r = FrameRange { from: Some(b), to: Some(a) };
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_round_trip_and_defaults_are_distinct() {
        for f in PublishFormat::ALL {
            assert_eq!(PublishFormat::from_key(f.key()), Some(f));
        }
        let p = PublishProfile::default();
        assert_eq!(p.enabled(), vec![PublishFormat::Html], "a new document publishes its web page");
        let mut outs: Vec<&str> = PublishFormat::ALL.iter().map(|f| p.target(*f).1).collect();
        outs.sort_unstable();
        outs.dedup();
        assert_eq!(outs.len(), PublishFormat::ALL.len(), "no two formats write the same file by default");
    }

    #[test]
    fn profile_round_trips_and_missing_fields_default() {
        let mut p = PublishProfile::default();
        p.gif.enabled = true;
        p.gif.scale = 0.5;
        p.gif.looping = false;
        p.gif.range = FrameRange { from: Some(2), to: Some(9) };
        p.html.title = "Walk".into();
        p.audio.bits = 24;
        let text = serde_json::to_string(&p).unwrap();
        assert!(text.contains("\"loop\":false") && text.contains("\"enabled\":true"), "{text}");
        let back: PublishProfile = serde_json::from_str(&text).unwrap();
        assert_eq!(back, p);
        // A profile from an older build, with fields and formats missing.
        let partial: PublishProfile = serde_json::from_str(r#"{"gif": {"enabled": true}}"#).unwrap();
        assert!(partial.gif.enabled && partial.html.enabled);
        assert_eq!(partial.gif.output, "{name}.gif");
        assert_eq!(partial.gif.scale, 1.0);
        assert_eq!((partial.apng.plays, partial.webp.background, partial.webp.enabled), (0, false, false), "formats newer than the file get their defaults");
        let mut q = PublishProfile::default();
        q.apng.plays = 3;
        q.webp.background = true;
        let text = serde_json::to_string(&q).unwrap();
        assert!(text.contains("\"apng\"") && text.contains("\"loop\":3"), "{text}");
        assert_eq!(serde_json::from_str::<PublishProfile>(&text).unwrap(), q);
    }

    #[test]
    fn a_saved_webm_output_is_kept() {
        let mut p: PublishProfile = serde_json::from_str(r#"{"video": {"output": "{name}.webm"}}"#).unwrap();
        p.sanitize();
        assert_eq!(p.video.output, "{name}.webm");
    }

    #[test]
    fn sanitize_brings_everything_into_range() {
        let mut p = PublishProfile::default();
        p.gif.scale = f32::NAN;
        p.png.scale = 1e9;
        p.audio.rate = 5;
        p.audio.bits = 7;
        p.sprite_sheet.padding = u32::MAX;
        p.webp.plays = u32::MAX;
        p.video.output = "  ".into();
        p.html.title = "x".repeat(10_000);
        p.lottie.range = FrameRange { from: Some(9), to: Some(2) };
        p.sanitize();
        assert_eq!((p.gif.scale, p.png.scale, p.audio.rate, p.audio.bits, p.sprite_sheet.padding), (1.0, MAX_PUBLISH_SCALE, 8_000, 16, 256));
        assert_eq!(p.video.output, "{name}.mp4");
        assert_eq!(p.webp.plays, MAX_PLAYS);
        assert_eq!(p.html.title.chars().count(), MAX_TITLE_CHARS);
        assert_eq!(p.lottie.range, FrameRange { from: Some(2), to: Some(9) });
    }

    #[test]
    fn video_encoding_refuses_what_the_encoder_would_refuse_or_ignore() {
        let e = |crf, max_bitrate, keyframe_interval, h264_profile, pixel_format| VideoEncoding { crf, max_bitrate, keyframe_interval, h264_profile, pixel_format };
        let (mp4, webm) = (Some(VideoContainer::Mp4), Some(VideoContainer::WebM));
        // Whatever the file: ranges, and a profile that can't hold the colour detail.
        for bad in [e(Some(64), None, None, None, None), e(None, Some(10), None, None, None), e(None, None, Some(0), None, None), e(None, None, Some(MAX_KEYFRAME_INTERVAL + 1), None, None)] {
            assert!(bad.problem(None).is_some(), "{bad:?}");
        }
        for (profile, pf, fits) in [(VideoProfile::High, PixelFormat::Yuv444p, false), (VideoProfile::Baseline, PixelFormat::Yuv422p, false), (VideoProfile::High422, PixelFormat::Yuv444p, false), (VideoProfile::High422, PixelFormat::Yuv422p, true), (VideoProfile::High444, PixelFormat::Yuv444p, true)] {
            assert_eq!(e(None, None, None, Some(profile), Some(pf)).problem(None).is_none(), fits, "{profile:?} {pf:?}");
        }
        // H.264 stops at 51, and lossless takes only high444 and no bitrate limit (ffmpeg refuses
        // the profile, and ignores the limit without a word).
        assert!(e(Some(52), None, None, None, None).problem(mp4).is_some() && e(Some(52), None, None, None, None).problem(webm).is_none());
        assert!(e(Some(0), None, None, Some(VideoProfile::High), None).problem(mp4).is_some());
        assert!(e(Some(0), Some(800), None, None, None).problem(mp4).is_some());
        assert!(e(Some(0), None, None, Some(VideoProfile::High444), None).problem(mp4).is_none());
        // VP9 has no H.264 profile.
        assert!(e(None, None, None, Some(VideoProfile::Main), None).problem(webm).is_some());
        assert!(VideoEncoding::default().problem(mp4).is_none() && VideoEncoding::default().problem(webm).is_none());
        // The kind of file is the one Publish writes: no extension is an MP4, as Publish names it.
        let kinds = ["{name}.MP4", "out/clip.webm", "{name}", "my.folder/movie", "clip.avi"].map(|o| VideoContainer::of_output(o, Some("walk")));
        assert_eq!(kinds, [mp4, webm, mp4, mp4, None]);
        // `{name}` is filled in first: a document named walk.webm publishes `{name}` as a WebM.
        assert_eq!((VideoContainer::of_output("{name}", Some("walk.webm")), VideoContainer::of_output("{name}.mp4", None)), (webm, mp4));
        // Every reason is listed, each with the settings it is about.
        let both = e(Some(0), Some(800), None, Some(VideoProfile::High), None).problems(mp4);
        assert_eq!(both, [VideoProblem::LosslessProfile, VideoProblem::LosslessLimit]);
        assert!(both.iter().all(|p| p.keys().contains(&"crf")));
    }

    #[test]
    fn video_encoding_is_saved_only_when_set_and_bad_values_are_dropped_on_load() {
        // A document from before these settings, and one without any, save no encoder keys.
        let old: PublishProfile = serde_json::from_str(r#"{"video": {"enabled": true, "scale": 0.5}}"#).unwrap();
        assert_eq!(old.video.encoding, VideoEncoding::default());
        let text = serde_json::to_string(&old).unwrap();
        assert!(!text.contains("crf") && !text.contains("h264_profile") && !text.contains("pixel_format"), "{text}");
        let mut p = PublishProfile::default();
        p.video.encoding = VideoEncoding { crf: Some(23), max_bitrate: Some(4000), keyframe_interval: Some(48), h264_profile: Some(VideoProfile::High), pixel_format: None };
        let text = serde_json::to_string(&p).unwrap();
        assert!(text.contains("\"crf\":23") && text.contains("\"h264_profile\":\"high\"") && !text.contains("pixel_format"), "{text}");
        assert_eq!(serde_json::from_str::<PublishProfile>(&text).unwrap(), p);
        // A file holding values the encoder can't take opens with them left out, and keeps what
        // only depends on the output (a profile with a .webm name), for Publish to report.
        let mut q: PublishProfile = serde_json::from_str(r#"{"video": {"crf": 99, "max_bitrate": 1, "keyframe_interval": 0, "h264_profile": "high", "pixel_format": "yuv444p"}}"#).unwrap();
        q.sanitize();
        assert_eq!(q.video.encoding, VideoEncoding { pixel_format: Some(PixelFormat::Yuv444p), ..VideoEncoding::default() });
        // So does one whose numbers no setting can hold: the other settings are kept.
        for bad in [r#""crf": -1"#, r#""crf": 21.5"#, r#""max_bitrate": 4294967296"#, r#""keyframe_interval": -30"#, r#""crf": null"#] {
            let text = format!(r#"{{"video": {{{bad}, "pixel_format": "yuv422p"}}}}"#);
            let read: PublishProfile = serde_json::from_str(&text).unwrap_or_else(|e| panic!("{text}: {e}"));
            assert_eq!(read.video.encoding, VideoEncoding { pixel_format: Some(PixelFormat::Yuv422p), ..VideoEncoding::default() }, "{text}");
        }
        let mut r: PublishProfile = serde_json::from_str(r#"{"video": {"output": "{name}.webm", "h264_profile": "main"}}"#).unwrap();
        r.sanitize();
        assert_eq!(r.video.encoding.h264_profile, Some(VideoProfile::Main));
        // Names from a newer version read as the encoder's choice; the file still opens.
        let newer: PublishProfile = serde_json::from_str(r#"{"video": {"crf": 20, "h264_profile": "high10", "pixel_format": "yuv420p10le"}}"#).unwrap();
        assert_eq!(newer.video.encoding, VideoEncoding { crf: Some(20), ..VideoEncoding::default() });
    }
}
