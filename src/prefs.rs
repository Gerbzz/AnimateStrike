//! User preferences: appearance (fonts, UI scale), stage rendering, file dialogs. Stored as
//! JSON in the platform's settings folder (`platform::load_settings`; browser storage on the web). A missing or broken file
//! falls back to defaults; it never stops the app from starting.

use serde::{Deserialize, Serialize};

/// Which typeface a text role uses.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum FontChoice {
    /// The fonts AniCraft bundles (Inter / JetBrains Mono, or egui's defaults).
    #[default]
    Bundled,
    /// A font family installed on this computer.
    System(String),
}

/// When the stage renders edits (ADR 0006).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum RenderMode {
    /// Edits render immediately while frames are cheap, in the background when the scene is
    /// heavy (with an outline preview of what you drag).
    #[default]
    Auto,
    /// Always render edits immediately (lowest latency, may stutter on heavy scenes).
    Immediate,
    /// Always render in the background (UI never waits; picture can trail by a frame).
    Background,
}

impl RenderMode {
    pub const ALL: [(RenderMode, &'static str, &'static str); 3] = [
        (RenderMode::Auto, tr_noop!("Auto"), tr_noop!("Edits show immediately; heavy scenes render in the background with an outline preview.")),
        (RenderMode::Immediate, tr_noop!("Immediate"), tr_noop!("Every edit renders before the next frame. Lowest latency; can stutter on very heavy scenes.")),
        (RenderMode::Background, tr_noop!("Background"), tr_noop!("Always render off the UI thread. The window never waits; the picture can trail by a frame.")),
    ];
}

/// Which renderer draws the stage (ADR 0019, ADR 0032). The GPU takes part in builds with the
/// `gpu-stage` feature (on by default) on a computer with a usable graphics card; elsewhere
/// the setting is kept but the CPU draws.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum StageRenderer {
    /// The graphics card, the CPU drawing whatever it can't (the default, ADR 0032).
    #[default]
    Gpu,
    /// The reference renderer: exact, and what every export uses.
    Cpu,
}

/// How the window itself is drawn (#207, #255): AniCraft picks, or one graphics interface the user
/// chose for this computer. Takes effect the next time AniCraft starts; whichever is chosen, a
/// failure falls back to the next way that works (`startup`). Read leniently, so a value a
/// newer build wrote never resets the other preferences.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum WindowBackend {
    /// The platform's order (`platform::window_attempts`).
    #[default]
    Auto,
    Vulkan,
    /// Windows' own (Direct3D 12).
    Dx12,
    Metal,
    OpenGl,
}

impl WindowBackend {
    /// The choice's name and what it is for, as Preferences lists it (English keys).
    pub fn describe(self) -> (&'static str, &'static str) {
        match self {
            WindowBackend::Auto => (tr_noop!("Automatic"), tr_noop!("AniCraft tries the best way for this computer first, and the next one if a way doesn't work.")),
            WindowBackend::Vulkan => (tr_noop!("Vulkan"), tr_noop!("Try this if the window flickers or goes black with another choice.")),
            WindowBackend::Dx12 => (tr_noop!("DirectX 12"), tr_noop!("Windows' own graphics: try this if the window flickers or goes black with another choice.")),
            WindowBackend::Metal => (tr_noop!("Metal"), tr_noop!("The Mac's own graphics.")),
            WindowBackend::OpenGl => (tr_noop!("OpenGL"), tr_noop!("Older and slower, but works with most graphics drivers. The stage is drawn on the CPU or on a graphics device of its own.")),
        }
    }
}

fn lenient_palette<'de, D: serde::Deserializer<'de>>(d: D) -> Result<crate::theme::Palette, D::Error> {
    Ok(serde_json::from_value(serde_json::Value::deserialize(d)?).unwrap_or_default())
}

fn lenient_backend<'de, D: serde::Deserializer<'de>>(d: D) -> Result<WindowBackend, D::Error> {
    Ok(serde_json::from_value(serde_json::Value::deserialize(d)?).unwrap_or_default())
}

impl StageRenderer {
    pub const ALL: [(StageRenderer, &'static str, &'static str); 2] = [
        (StageRenderer::Gpu, tr_noop!("Graphics card (GPU)"), tr_noop!("Draws the stage on the graphics card, and on the CPU when there is no card that can. The picture is the same either way.")),
        (StageRenderer::Cpu, tr_noop!("CPU (reference)"), tr_noop!("The reference renderer: slower on large stages. Exports always use it.")),
    ];
}

/// What a frame's picture sits on (#984). Only how the picture is shown: never the artwork or
/// an export.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum ThumbnailBackground {
    /// The document's Stage colour.
    #[default]
    Stage,
    Light,
    Dark,
    Checkerboard,
}

impl ThumbnailBackground {
    pub const ALL: [(ThumbnailBackground, &'static str); 4] =
        [(ThumbnailBackground::Stage, tr_noop!("Stage")), (ThumbnailBackground::Light, tr_noop!("Light")), (ThumbnailBackground::Dark, tr_noop!("Dark")), (ThumbnailBackground::Checkerboard, tr_noop!("Checkerboard"))];
}

fn lenient_thumbnail_background<'de, D: serde::Deserializer<'de>>(d: D) -> Result<ThumbnailBackground, D::Error> {
    Ok(serde_json::from_value(serde_json::Value::deserialize(d)?).unwrap_or_default())
}

/// Saved theme settings held aside while `--theme` overrides them for this run only.
#[derive(Clone, Debug, PartialEq)]
struct PersistedTheme {
    theme: crate::theme::Palette,
    theme_file: Option<String>,
    theme_follows_system: Option<bool>,
}

/// Persisted values for look fields currently overridden for this run only (`--theme` / `--scale`).
/// Never serialized; [`Prefs::save`] writes these instead of the run-only values until the user
/// deliberately chooses a new theme or scale in Preferences.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct RunOnlyLook {
    theme: Option<PersistedTheme>,
    ui_scale: Option<f32>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Prefs {
    /// The interface language (ADR 0040): a craft-i18n locale code (`de`, `pt-br`), or
    /// `auto` to follow the system's. A code this build has no catalog for follows the system
    /// too, and is kept, so a newer build that has it shows it again.
    pub language: String,
    pub ui_font: FontChoice,
    pub data_font: FontChoice,
    /// Dark (Graphite), Light (ADR 0077) or high contrast (ADR 0022), when chosen by hand. A
    /// palette this build doesn't know (a newer build's) reads as Graphite, keeping the rest.
    #[serde(deserialize_with = "lenient_palette")]
    pub theme: crate::theme::Palette,
    /// A theme of your own, chosen by hand (ADR 0117): its file's name in the themes folder,
    /// without `.json`. `theme` then holds the palette it is based on, which is what shows if
    /// the file is gone or no longer passes its checks (and what an older build shows).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub theme_file: Option<String>,
    /// Follow the system (ADR 0064, ADR 0077): high contrast while the system asks for more
    /// contrast, otherwise light or dark as its apps are. `None` (never chosen): Dark (Graphite),
    /// still switching to high contrast when the system asks for more contrast, as creative tools
    /// open dark whatever the system's light/dark setting (the lead's call on #266).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub theme_follows_system: Option<bool>,
    /// Interface scale (1.0 = 100%).
    pub ui_scale: f32,
    pub render_mode: RenderMode,
    /// Stored as `stage` since the GPU became the default (ADR 0032): every build before wrote
    /// the old `stage_renderer` key as `Cpu` without anyone choosing it (no released build had
    /// the choice), so that key is not read.
    #[serde(rename = "stage")]
    pub stage_renderer: StageRenderer,
    /// How the window is drawn, from the next start (#207, #255).
    #[serde(deserialize_with = "lenient_backend")]
    pub window_backend: WindowBackend,
    /// Native open/save dialogs; off = a built-in path field (for Linux setups without an XDG
    /// desktop portal).
    pub native_dialogs: bool,
    /// Extra space before frame 1 on the timeline, in points, on top of the room the playhead
    /// needs (the playhead can't go there). Fixed on screen, whatever the zoom.
    pub timeline_start_gap: f32,
    /// Frame view › Short (ADR 0061): timeline rows at their short height.
    pub timeline_short_rows: bool,
    /// How wide the timeline's layer column is, in points: the line between the layers and
    /// the frames drags (#384). A narrow dock still takes what it needs for the frames.
    pub timeline_layer_w: f32,
    /// The timeline's parenting view (ADR 0113): the layer list shows each layer's parent.
    pub timeline_parenting: bool,
    pub(crate) stagger_hold_first: bool,
    pub(crate) stagger_overwrite: bool,
    pub(crate) stagger_stretch_tweens: bool,
    pub(crate) stagger_padding: crate::stagger_ui::Padding,
    /// What the Frame Picker's pictures sit on (#984).
    #[serde(deserialize_with = "lenient_thumbnail_background")]
    pub thumbnail_background: ThumbnailBackground,
    /// Keyboard shortcuts the user changed: action id → its full list of keys (empty =
    /// unbound). Actions not listed keep their defaults (`keymap`).
    pub shortcuts: std::collections::BTreeMap<String, Vec<String>>,
    /// Last-used tool in each toolbar group, keyed by stable slot and shortcut action IDs.
    #[serde(deserialize_with = "crate::tool_flyouts::read_faces", skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub(crate) tool_faces: crate::tool_flyouts::Faces,
    /// Keep a crash-recovery copy of unsaved work (ADR 0015).
    pub autosave: bool,
    /// Longest time unsaved work goes without a recovery copy, in seconds.
    pub autosave_secs: u32,
    /// Also make a copy after this many changes (0: by time only).
    pub autosave_edits: u32,
    /// Onion skin options (ADR 0047), kept from session to session.
    pub onion: OnionPrefs,
    /// Publish Settings presets, by name (ADR 0060): yours on this computer, for any document.
    pub publish_presets: std::collections::BTreeMap<String, anicraft_engine::doc::publish::PublishProfile>,
    /// File › Open Recent and the start screen's list (ADR 0059): pinned favourites, then the
    /// last 10 documents opened or saved.
    #[serde(deserialize_with = "lenient_recent")]
    pub recent: anicraft_engine::cmds_recent::RecentFiles,
    /// Show the start screen when AniCraft starts without a document to open (ADR 0059).
    pub start_screen: bool,
    /// The status bar has said once that a click with the Selection tool takes one piece of raw
    /// artwork and a double-click the pieces joined to it (#343).
    pub pieces_hint_shown: bool,
    /// Brushes of your own (ADR 0068), for the Brush and the Paint Brush.
    #[serde(deserialize_with = "lenient_brushes")]
    pub brushes: anicraft_engine::brush_library::BrushLibrary,
    /// The Brush's and the Paint Brush's settings as they were left (#331): size, tip,
    /// smoothing, pressure and the rest come back with the next start. None until changed.
    #[serde(deserialize_with = "lenient_brush")]
    pub brush_tool: Option<anicraft_engine::brush_library::BrushPreset>,
    #[serde(deserialize_with = "lenient_brush")]
    pub paint_brush_tool: Option<anicraft_engine::brush_library::BrushPreset>,
    /// Filter presets of your own (ADR 0091), for movie clips and buttons in any document.
    #[serde(deserialize_with = "lenient_filter_presets")]
    pub filter_presets: anicraft_engine::filter_library::FilterLibrary,
    /// The built-in filter presets you have hidden from the presets menu (ADR 0099), by name.
    pub filter_presets_hidden: Vec<String>,
    /// Test Movie plays in a window of its own (ADR 0062); off, or where a system can't open
    /// one, it floats inside the editor.
    pub test_movie_window: bool,
    /// Where the Test Movie window was last, in points (its top-left corner); `None` until it
    /// has been opened where the system says where windows are.
    pub test_movie_pos: Option<[f32; 2]>,
    /// Window › Workspace (ADR 0075): the workspace in use, each one's arrangement of the
    /// panels, and your own saved ones.
    #[serde(deserialize_with = "crate::dock::lenient_workspaces")]
    pub workspaces: crate::dock::Workspaces,
    /// Whether the rulers, grid and guides show and snap (ADR 0076), kept from session to
    /// session; where the guides are and how they look is the document's.
    pub aids: anicraft_engine::ViewAids,
    /// The monitor volume for playback, scrubbing, previews and Test Movie (ADR 0095), `0..=1`:
    /// the listener's, never the document's, and never in an export.
    pub sound_volume: f32,
    /// Control › Mute Sounds: playback is silent (the playhead still keeps time).
    pub sound_muted: bool,
    /// Control › Audio Scrubbing: a playhead moved while stopped plays a short slice of the
    /// stream sounds there.
    pub audio_scrubbing: bool,
    /// The offer to add an AppImage to the applications menu was answered (ADR 0094): it is
    /// made once; Preferences › About adds or removes the entry any time.
    pub desktop_offered: bool,
    /// Persisted look fields held aside while `--theme` / `--scale` overrides them for this run.
    #[serde(skip)]
    pub(crate) run_only_look: RunOnlyLook,
}

/// Most publish presets kept, and the longest name one has.
pub const MAX_PUBLISH_PRESETS: usize = 100;
pub const MAX_PRESET_NAME: usize = 64;

/// Onion skin options that carry over between sessions (ADR 0047). Whether onion skin and Edit
/// Multiple Frames are on, and anchored markers, last for the session only, as in Animate.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct OnionPrefs {
    /// Frames before and after the playhead the markers reach (unless Onion All).
    pub before: u32,
    pub after: u32,
    /// Onion All: the markers span the whole timeline.
    pub all: bool,
    pub tint: bool,
    pub fade: bool,
    pub outlines: bool,
    pub keyframes_only: bool,
    /// The markers show on the frame ruler even while onion skin is off.
    pub always_markers: bool,
    /// The past and future colours the user picked (sRGB); `None`: the theme's.
    pub past: Option<[u8; 3]>,
    pub future: Option<[u8; 3]>,
}

/// Most frames a marker reaches from the playhead in the preferences (the timeline's own
/// limit is far beyond what anyone onion-skins).
pub const ONION_REACH_MAX: u32 = 999;

impl Default for OnionPrefs {
    fn default() -> Self {
        OnionPrefs { before: 2, after: 2, all: false, tint: true, fade: true, outlines: false, keyframes_only: false, always_markers: false, past: None, future: None }
    }
}

impl Default for Prefs {
    fn default() -> Self {
        Prefs {
            language: crate::i18n::AUTO.to_string(),
            ui_font: FontChoice::Bundled,
            data_font: FontChoice::Bundled,
            theme: crate::theme::Palette::Graphite,
            theme_file: None,
            theme_follows_system: None,
            ui_scale: 1.0,
            render_mode: RenderMode::Auto,
            stage_renderer: StageRenderer::Gpu,
            window_backend: WindowBackend::Auto,
            native_dialogs: true,
            timeline_start_gap: 0.0,
            timeline_short_rows: false,
            timeline_layer_w: LAYER_W_DEFAULT,
            timeline_parenting: false,
            stagger_hold_first: false,
            stagger_overwrite: false,
            stagger_stretch_tweens: false,
            stagger_padding: Default::default(),
            thumbnail_background: ThumbnailBackground::Stage,
            shortcuts: Default::default(),
            autosave: true,
            autosave_secs: 60,
            autosave_edits: 25,
            onion: OnionPrefs::default(),
            publish_presets: Default::default(),
            recent: Default::default(),
            start_screen: true,
            pieces_hint_shown: false,
            brushes: Default::default(),
            brush_tool: None,
            paint_brush_tool: None,
            filter_presets: Default::default(),
            filter_presets_hidden: Vec::new(),
            test_movie_window: true,
            test_movie_pos: None,
            workspaces: crate::dock::Workspaces::default(),
            tool_faces: Default::default(),
            aids: Default::default(),
            sound_volume: 1.0,
            sound_muted: false,
            audio_scrubbing: true,
            desktop_offered: false,
            run_only_look: RunOnlyLook::default(),
        }
    }
}

/// The recent files as written, skipping entries that aren't one (a hand-edited file): one bad
/// entry must not reset every preference.
fn lenient_recent<'de, D: serde::Deserializer<'de>>(d: D) -> Result<anicraft_engine::cmds_recent::RecentFiles, D::Error> {
    use anicraft_engine::cmds_recent::{RecentFile, RecentFiles};
    let v = serde_json::Value::deserialize(d)?;
    let list: Vec<serde_json::Value> = match v {
        serde_json::Value::Array(a) => a.into_iter().take(1000).collect(),
        _ => Vec::new(),
    };
    let good: Vec<RecentFile> = list.into_iter().filter_map(|x| serde_json::from_value::<RecentFile>(x).ok()).collect();
    Ok(serde_json::from_value::<RecentFiles>(serde_json::to_value(good).unwrap_or_default()).unwrap_or_default())
}

/// A tool's brush settings as written, values clamped; anything that isn't settings is none
/// (a hand-edited file), and the tool starts with its defaults.
fn lenient_brush<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<anicraft_engine::brush_library::BrushPreset>, D::Error> {
    let v = serde_json::Value::deserialize(d)?;
    Ok(serde_json::from_value::<anicraft_engine::brush_library::BrushPreset>(v).ok().map(anicraft_engine::brush_library::BrushPreset::sanitized))
}

/// Your brushes as written, skipping entries that aren't one (a hand-edited file).
fn lenient_brushes<'de, D: serde::Deserializer<'de>>(d: D) -> Result<anicraft_engine::brush_library::BrushLibrary, D::Error> {
    let v = serde_json::Value::deserialize(d)?;
    let list: Vec<serde_json::Value> = match v {
        serde_json::Value::Array(a) => a,
        _ => Vec::new(),
    };
    Ok(anicraft_engine::brush_library::BrushLibrary::from_values(list))
}

/// Your filter presets as written, skipping entries that aren't one (a hand-edited file).
fn lenient_filter_presets<'de, D: serde::Deserializer<'de>>(d: D) -> Result<anicraft_engine::filter_library::FilterLibrary, D::Error> {
    let v = serde_json::Value::deserialize(d)?;
    let list: Vec<serde_json::Value> = match v {
        serde_json::Value::Array(a) => a,
        _ => Vec::new(),
    };
    Ok(anicraft_engine::filter_library::FilterLibrary::from_values(list))
}

/// Autosave intervals offered in Preferences: `(seconds, label)`.
pub const AUTOSAVE_INTERVALS: [(u32, &str); 5] = [(30, tr_noop!("30 seconds")), (60, tr_noop!("1 minute")), (120, tr_noop!("2 minutes")), (300, tr_noop!("5 minutes")), (600, tr_noop!("10 minutes"))];
pub const AUTOSAVE_SECS_RANGE: std::ops::RangeInclusive<u32> = 15..=600;
pub const AUTOSAVE_EDITS_RANGE: std::ops::RangeInclusive<u32> = 0..=1000;

pub const SCALE_RANGE: std::ops::RangeInclusive<f32> = 0.75..=2.0;
pub const GAP_RANGE: std::ops::RangeInclusive<f32> = 0.0..=48.0;
/// The timeline's layer column: its width until dragged, and how narrow and wide it goes (the
/// toggles stay whole at the narrowest; names are cut short).
pub const LAYER_W_DEFAULT: f32 = 252.0;
pub const LAYER_W_RANGE: std::ops::RangeInclusive<f32> = 150.0..=600.0;

impl Prefs {
    /// Whether the theme follows the system ("Follow system", the default): its contrast setting
    /// (ADR 0064) and its light or dark mode (ADR 0077). A file that names a palette other than
    /// the default without saying whether it follows chose that palette.
    pub fn follows_system(&self) -> bool {
        self.theme_follows_system.unwrap_or(false)
    }

    /// Never chose a look: Dark (Graphite), with high contrast when the system asks for it.
    fn default_look(&self) -> bool {
        self.theme_follows_system.is_none() && self.theme == crate::theme::Palette::Graphite && self.theme_file.is_none()
    }

    /// The palette to draw with, given what the system says (each part `None` where it doesn't
    /// say, or hasn't yet). More contrast wins over light or dark; a system that says nothing gets
    /// Graphite.
    pub fn palette(&self, system: crate::platform::SystemLook) -> crate::theme::Palette {
        use crate::theme::Palette;
        if self.default_look() {
            return if system.high_contrast == Some(true) { Palette::HighContrast } else { Palette::Graphite };
        }
        if !self.follows_system() {
            return self.theme;
        }
        match (system.high_contrast, system.dark) {
            (Some(true), _) => Palette::HighContrast,
            (_, Some(false)) => Palette::Light,
            _ => Palette::Graphite,
        }
    }

    /// The theme of your own to draw with (ADR 0117), if one is chosen: its file's name. None
    /// while the theme follows the system.
    pub fn user_theme(&self) -> Option<&str> {
        self.theme_file.as_deref().filter(|_| !self.follows_system())
    }

    pub fn sanitized(mut self) -> Prefs {
        // A file name, not a path: nothing outside the themes folder is ever named here.
        self.theme_file = self.theme_file.take().filter(|f| !f.is_empty() && f.chars().count() <= 128 && !f.chars().any(|c| c.is_control() || matches!(c, '/' | '\\')));
        self.ui_scale = if self.ui_scale.is_finite() { self.ui_scale.clamp(*SCALE_RANGE.start(), *SCALE_RANGE.end()) } else { 1.0 };
        self.timeline_start_gap = if self.timeline_start_gap.is_finite() { self.timeline_start_gap.clamp(*GAP_RANGE.start(), *GAP_RANGE.end()) } else { 0.0 };
        self.timeline_layer_w = if self.timeline_layer_w.is_finite() { self.timeline_layer_w.clamp(*LAYER_W_RANGE.start(), *LAYER_W_RANGE.end()) } else { LAYER_W_DEFAULT };
        for f in [&mut self.ui_font, &mut self.data_font] {
            if let FontChoice::System(name) = f
                && (name.trim().is_empty() || name.len() > 256)
            {
                *f = FontChoice::Bundled;
            }
        }
        // A locale code is short ASCII (`sr-latn`, `zh-hant`); anything else follows the system.
        let lang = self.language.trim().to_ascii_lowercase();
        self.language = if lang.is_empty() || lang.len() > 35 || !lang.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_') { crate::i18n::AUTO.to_string() } else { lang };
        self.shortcuts = crate::keymap::sanitize(std::mem::take(&mut self.shortcuts));
        self.sound_volume = if self.sound_volume.is_finite() { self.sound_volume.clamp(0.0, 1.0) } else { 1.0 };
        self.autosave_secs = self.autosave_secs.clamp(*AUTOSAVE_SECS_RANGE.start(), *AUTOSAVE_SECS_RANGE.end());
        self.autosave_edits = self.autosave_edits.min(*AUTOSAVE_EDITS_RANGE.end());
        self.onion.before = self.onion.before.min(ONION_REACH_MAX);
        self.onion.after = self.onion.after.min(ONION_REACH_MAX);
        self.publish_presets = std::mem::take(&mut self.publish_presets)
            .into_iter()
            .filter(|(name, _)| !name.trim().is_empty() && name.chars().count() <= MAX_PRESET_NAME)
            .take(MAX_PUBLISH_PRESETS)
            .map(|(name, mut p)| {
                p.sanitize();
                (name, p)
            })
            .collect();
        self.recent = std::mem::take(&mut self.recent).sanitized();
        self.brushes = std::mem::take(&mut self.brushes).sanitized();
        self.filter_presets = std::mem::take(&mut self.filter_presets).sanitized();
        // The library carries which built-in presets are hidden; names that aren't one go.
        self.filter_presets.restore_hidden(&self.filter_presets_hidden);
        self.filter_presets_hidden = self.filter_presets.hidden().to_vec();
        self.test_movie_pos = self.test_movie_pos.filter(|[x, y]| x.is_finite() && y.is_finite() && x.abs() < 1e5 && y.abs() < 1e5);
        self
    }

    pub fn from_json(text: &str) -> Prefs {
        serde_json::from_str::<Prefs>(text).unwrap_or_default().sanitized()
    }

    pub fn load() -> Prefs {
        crate::platform::load_settings().map_or_else(Prefs::default, |t| Prefs::from_json(&t))
    }

    /// Remembers the current theme fields before a run-only `--theme` override replaces them,
    /// unless a persisted theme is already remembered for this run.
    pub fn preserve_theme_for_run(&mut self) {
        self.run_only_look.theme.get_or_insert_with(|| PersistedTheme {
            theme: self.theme,
            theme_file: self.theme_file.clone(),
            theme_follows_system: self.theme_follows_system,
        });
    }

    /// Remembers the current interface scale before a run-only `--scale` override replaces it,
    /// unless a persisted scale is already remembered for this run.
    pub fn preserve_scale_for_run(&mut self) {
        self.run_only_look.ui_scale.get_or_insert(self.ui_scale);
    }

    /// Drops any run-only theme override so the current theme choice will be saved.
    pub fn commit_theme(&mut self) {
        self.run_only_look.theme = None;
    }

    /// Drops any run-only scale override so the current interface scale will be saved.
    pub fn commit_scale(&mut self) {
        self.run_only_look.ui_scale = None;
    }

    /// The preferences to write to disk: the user's persisted theme or scale in place of any
    /// run-only `--theme` / `--scale` override still active for this run.
    fn to_persisted(&self) -> std::borrow::Cow<'_, Prefs> {
        if self.run_only_look.theme.is_none() && self.run_only_look.ui_scale.is_none() {
            return std::borrow::Cow::Borrowed(self);
        }
        let mut out = self.clone();
        if let Some(t) = &self.run_only_look.theme {
            out.theme = t.theme;
            out.theme_file = t.theme_file.clone();
            out.theme_follows_system = t.theme_follows_system;
        }
        if let Some(scale) = self.run_only_look.ui_scale {
            out.ui_scale = scale;
        }
        std::borrow::Cow::Owned(out)
    }

    /// Writes where the platform keeps settings (a file, atomically; or browser storage).
    pub fn save(&self) -> Result<(), String> {
        let json = serde_json::to_string_pretty(self.to_persisted().as_ref()).map_err(|e| e.to_string())?;
        crate::platform::save_settings(&json)
    }
}

// ----- system fonts -----------------------------------------------------------------------------

/// Font families installed on this computer (scanned once, off the UI thread).
pub struct SystemFonts {
    db: fontdb::Database,
    pub families: Vec<String>,
    pub monospace: Vec<String>,
}

impl SystemFonts {
    /// Scans the OS font folders (Windows Fonts, macOS Library/Fonts, fontconfig dirs on Linux).
    pub fn scan() -> SystemFonts {
        let mut db = fontdb::Database::new();
        db.load_system_fonts();
        let mut families = std::collections::BTreeSet::new();
        let mut monospace = std::collections::BTreeSet::new();
        for face in db.faces() {
            if let Some((name, _)) = face.families.first() {
                if name.starts_with('.') {
                    continue; // hidden system UI faces on macOS
                }
                families.insert(name.clone());
                if face.monospaced {
                    monospace.insert(name.clone());
                }
            }
        }
        SystemFonts { db, families: families.into_iter().collect(), monospace: monospace.into_iter().collect() }
    }

    /// Bytes and face index of the regular style of `family`.
    pub fn regular(&self, family: &str) -> Option<(Vec<u8>, u32)> {
        let q = fontdb::Query { families: &[fontdb::Family::Name(family)], weight: fontdb::Weight::NORMAL, stretch: fontdb::Stretch::Normal, style: fontdb::Style::Normal };
        let id = self.db.query(&q)?;
        self.db.with_face_data(id, |data, index| (data.to_vec(), index))
    }
}

#[cfg(all(test, not(target_arch = "wasm32")))]
pub(crate) use tests::TempProfile;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_theme_follows_the_system_unless_one_was_chosen() {
        use crate::platform::SystemLook;
        use crate::theme::Palette;
        let look = |high_contrast, dark| SystemLook { high_contrast, dark };
        // New installs, and files that kept the default: dark, but high contrast when the system
        // asks for more contrast; a light system doesn't turn the editor light (#266).
        for p in [Prefs::default(), Prefs::from_json(r#"{"theme": "Graphite"}"#)] {
            assert!(!p.follows_system());
            assert_eq!(p.palette(look(Some(true), None)), Palette::HighContrast);
            assert_eq!(p.palette(look(Some(true), Some(false))), Palette::HighContrast, "more contrast wins over light");
            assert_eq!(p.palette(look(Some(false), None)), Palette::Graphite);
            assert_eq!(p.palette(look(Some(false), Some(false))), Palette::Graphite, "a light system: still dark by default");
            assert_eq!(p.palette(look(None, Some(true))), Palette::Graphite);
            assert_eq!(p.palette(SystemLook::default()), Palette::Graphite, "a system that doesn't say: graphite");
        }
        // Follow system, chosen: light or dark as the system is (ADR 0077).
        let follow = Prefs { theme_follows_system: Some(true), ..Prefs::default() };
        assert!(follow.follows_system());
        assert_eq!(follow.palette(look(Some(false), Some(false))), Palette::Light, "a light system: light");
        assert_eq!(follow.palette(look(Some(true), Some(false))), Palette::HighContrast);
        // A file that chose high contrast keeps it whatever the system says.
        let hc = Prefs::from_json(r#"{"theme": "HighContrast"}"#);
        assert!(!hc.follows_system());
        assert_eq!(hc.palette(look(Some(false), Some(true))), Palette::HighContrast);
        // Light chosen by hand stays light on a dark system, through a round trip.
        let light = Prefs { theme: Palette::Light, theme_follows_system: Some(false), ..Prefs::default() };
        let json = serde_json::to_string(&light).unwrap_or_default();
        assert!(json.contains(r#""theme": "Light""#) || json.contains(r#""theme":"Light""#), "{json}");
        let back = Prefs::from_json(&json);
        assert_eq!((back.theme, back.palette(look(Some(false), Some(true)))), (Palette::Light, Palette::Light));
        assert_eq!(Prefs::from_json(r#"{"theme": "Light"}"#).palette(look(None, Some(true))), Palette::Light, "named without the flag: chosen");
        // A theme of your own (ADR 0117): kept through a round trip, over the palette it is
        // based on; not written until one is chosen; a path or junk in its place is dropped.
        let mine = Prefs { theme: Palette::Light, theme_file: Some("plum".into()), theme_follows_system: Some(false), ..Prefs::default() };
        let back = Prefs::from_json(&serde_json::to_string(&mine).unwrap_or_default());
        assert_eq!((back.user_theme(), back.palette(look(Some(true), Some(true)))), (Some("plum"), Palette::Light));
        assert_eq!(Prefs { theme_follows_system: Some(true), ..mine.clone() }.user_theme(), None, "following the system: not yours");
        assert!(!serde_json::to_string(&Prefs::default()).unwrap_or_default().contains("theme_file"));
        assert_eq!(Prefs::from_json(r#"{"theme_file": "../../etc/passwd"}"#).theme_file, None);
        assert_eq!(Prefs::from_json(r#"{"theme_file": "", "ui_scale": 1.5}"#).ui_scale, 1.5);
        let chosen = Prefs::from_json(r#"{"theme_file": "plum"}"#);
        assert_eq!((chosen.user_theme(), chosen.palette(look(Some(true), None))), (Some("plum"), Palette::Graphite), "a theme chosen by hand is not overridden");
        // A palette this build doesn't know (a newer file) falls back to the defaults, not a crash.
        let newer = Prefs::from_json(r#"{"theme": "Sepia", "ui_scale": 1.5}"#);
        assert_eq!((newer.theme, newer.ui_scale), (Palette::Graphite, 1.5), "the other preferences stay");
        // Graphite chosen by hand stays graphite; the choice survives a round trip.
        let manual = Prefs { theme_follows_system: Some(false), ..Prefs::default() };
        assert_eq!(manual.palette(look(Some(true), Some(false))), Palette::Graphite);
        let back = Prefs::from_json(&serde_json::to_string(&manual).unwrap_or_default());
        assert_eq!(back.theme_follows_system, Some(false));
        assert!(!serde_json::to_string(&Prefs::default()).unwrap_or_default().contains("theme_follows_system"), "nothing new written until chosen");
    }

    #[test]
    fn system_font_scan_is_safe_and_loads_a_face() {
        // Machine-dependent (CI containers may have no fonts); must never panic.
        let fonts = SystemFonts::scan();
        eprintln!("{} families, {} monospace", fonts.families.len(), fonts.monospace.len());
        assert!(fonts.monospace.iter().all(|m| fonts.families.contains(m)));
        if let Some(first) = fonts.families.first() {
            assert!(fonts.regular(first).is_some_and(|(bytes, _)| !bytes.is_empty()), "{first}");
        }
        assert!(fonts.regular("No Such Font Family 12345").is_none());
    }

    #[test]
    fn publish_presets_round_trip_and_hostile_ones_are_dropped() {
        let mut gif = anicraft_engine::doc::publish::PublishProfile::default();
        gif.gif.enabled = true;
        gif.gif.scale = 0.5;
        let mut p = Prefs::default();
        p.publish_presets.insert("Web small".into(), gif.clone());
        let back = Prefs::from_json(&serde_json::to_string(&p).unwrap());
        assert_eq!(back.publish_presets.get("Web small"), Some(&gif));
        let hostile = format!(r#"{{"publish_presets": {{"": {{}}, "{}": {{}}, "ok": {{"gif": {{"scale": 1e30}}, "audio": {{"bits": 3}}}}, "junk": 5}}}}"#, "n".repeat(100));
        let p = Prefs::from_json(&hostile);
        assert!(p.publish_presets.is_empty() || p.publish_presets.len() == 1, "{:?}", p.publish_presets.keys());
        if let Some(ok) = p.publish_presets.get("ok") {
            assert_eq!((ok.gif.scale, ok.audio.bits), (anicraft_engine::doc::publish::MAX_PUBLISH_SCALE, 16));
        }
        assert_eq!(Prefs::from_json(r#"{"publish_presets": {"": {}, "a": {"gif": {"enabled": true}}}}"#).publish_presets.len(), 1);
    }

    #[test]
    fn broken_or_hostile_files_fall_back_to_defaults() {
        assert_eq!(Prefs::from_json("not json"), Prefs::default());
        let p = Prefs::from_json(r#"{"ui_scale": 99, "ui_font": {"System": ""}, "unknown": 1}"#);
        assert_eq!(p.ui_scale, 2.0);
        assert_eq!(p.ui_font, FontChoice::Bundled);
        let p = Prefs::from_json(r#"{"render_mode": "Background", "data_font": {"System": "Consolas"}}"#);
        assert_eq!(p.render_mode, RenderMode::Background);
        assert_eq!(p.data_font, FontChoice::System("Consolas".into()));
        assert!(p.native_dialogs, "missing fields keep their defaults");
        assert_eq!(p.language, "auto", "older files follow the system's language");
        assert_eq!(Prefs::from_json(r#"{"language": " DE "}"#).language, "de");
        assert_eq!(Prefs::from_json(r#"{"language": "xx-new"}"#).language, "xx-new", "a code this build lacks is kept");
        assert_eq!(Prefs::from_json(r#"{"language": "<script>"}"#).language, "auto");
        assert_eq!(Prefs::from_json(&format!(r#"{{"language": "{}"}}"#, "a".repeat(100))).language, "auto");
        assert_eq!(p.stage_renderer, StageRenderer::Gpu, "the GPU draws the stage unless the CPU is chosen");
        assert_eq!(Prefs::from_json(r#"{"stage_renderer": "Cpu"}"#).stage_renderer, StageRenderer::Gpu, "the old default, written by every earlier build, is not a choice");
        assert_eq!(Prefs::from_json(r#"{"stage": "Cpu"}"#).stage_renderer, StageRenderer::Cpu);
        // The window's graphics: automatic unless chosen, and a value this build doesn't know
        // (a newer build's) leaves it automatic without resetting anything else.
        assert_eq!(p.window_backend, WindowBackend::Auto);
        assert_eq!(Prefs::from_json(r#"{"window_backend": "Dx12"}"#).window_backend, WindowBackend::Dx12);
        let newer = Prefs::from_json(r#"{"window_backend": "Hologram", "stage": "Cpu"}"#);
        assert_eq!((newer.window_backend, newer.stage_renderer), (WindowBackend::Auto, StageRenderer::Cpu));
        let chosen = Prefs { stage_renderer: StageRenderer::Cpu, ..Prefs::default() };
        assert_eq!(Prefs::from_json(&serde_json::to_string(&chosen).unwrap()).stage_renderer, StageRenderer::Cpu, "a choice survives saving");
        let p = Prefs::from_json(r#"{"shortcuts": {"tool.pen": ["F10", "Ctrl+K"], "nope": ["F2"]}}"#);
        assert_eq!(p.shortcuts.len(), 1);
        assert_eq!(p.shortcuts.get("tool.pen"), Some(&vec!["F10".to_string()]));
        // Older preference files have no autosave settings: autosave is on, every minute.
        let p = Prefs::from_json(r#"{"ui_scale": 1.25}"#);
        assert!(p.autosave);
        assert_eq!((p.autosave_secs, p.autosave_edits), (60, 25));
        let p = Prefs::from_json(r#"{"autosave": false, "autosave_secs": 1, "autosave_edits": 99999999}"#);
        assert!(!p.autosave);
        assert_eq!((p.autosave_secs, p.autosave_edits), (15, 1000));
        // Older files have no recent files and show the start screen (ADR 0059); a list
        // someone edited by hand is cleaned up.
        let p = Prefs::from_json(r#"{"ui_scale": 1.25}"#);
        assert!(p.recent.is_empty() && p.start_screen);
        let p = Prefs::from_json(r#"{"recent": [{"path": "a.anicraft"}, {"path": "a.anicraft"}, {"path": ""}, 7], "start_screen": false}"#);
        let paths: Vec<_> = p.recent.entries().iter().map(|e| e.path.display().to_string()).collect();
        assert_eq!(paths, ["a.anicraft"], "bad entries are skipped, the rest kept");
        assert!(!p.start_screen, "and the other preferences with them");
        // Your brushes (ADR 0068): none in older files; junk entries skipped, values clamped,
        // and they survive a save and load.
        assert!(Prefs::from_json(r#"{"ui_scale": 1.25}"#).brushes.is_empty());
        let p = Prefs::from_json(r#"{"brushes": [{"name": "Soft", "size": 99999, "curve": "x"}, 3, {"name": "Ink", "jitter": 12}, {"name": ""}], "start_screen": false}"#);
        let names: Vec<_> = p.brushes.user().iter().map(|b| (b.name.clone(), b.size)).collect();
        assert_eq!(names, [("Ink".to_string(), 10.0)], "a bad curve drops that brush, the rest stay");
        assert!(!p.start_screen);
        let back = Prefs::from_json(&serde_json::to_string(&p).unwrap());
        assert_eq!(back.brushes, p.brushes);
        // The built-in filter presets you have hidden (ADR 0099): none in older files; names
        // that aren't a built-in preset's are dropped; they survive a save and load beside
        // your own presets, whose list stays a plain list (what older builds read).
        let p = Prefs::from_json(r#"{"ui_scale": 1.25}"#);
        assert!(p.filter_presets_hidden.is_empty() && p.filter_presets.hidden().is_empty());
        let p = Prefs::from_json(r#"{"filter_presets": [{"name": "Mine", "filters": [{"type": "blur"}]}, {"name": "Emboss", "filters": [{"type": "glow"}]}], "filter_presets_hidden": ["emboss", "Mine", "nope", "Soft Shadow"]}"#);
        assert_eq!(p.filter_presets_hidden, ["Soft Shadow", "Emboss"]);
        assert_eq!(p.filter_presets.hidden(), ["Soft Shadow", "Emboss"]);
        let names: Vec<_> = p.filter_presets.presets().iter().map(|x| x.name.as_str()).collect();
        assert_eq!(names, ["Mine", "Emboss 2"], "a preset of yours named like a built-in one is numbered");
        let json = serde_json::to_value(&p).unwrap();
        assert!(json["filter_presets"].is_array() && json["filter_presets_hidden"] == serde_json::json!(["Soft Shadow", "Emboss"]));
        let back = Prefs::from_json(&json.to_string());
        assert_eq!((back.filter_presets, back.filter_presets_hidden), (p.filter_presets, p.filter_presets_hidden));
        // Older files open Test Movie in its own window, with no remembered place (ADR 0062);
        // a place someone broke by hand is forgotten, not used.
        let p = Prefs::from_json(r#"{"ui_scale": 1.25}"#);
        assert!(p.test_movie_window && p.test_movie_pos.is_none());
        let p = Prefs::from_json(r#"{"test_movie_window": false, "test_movie_pos": [120.5, 80]}"#);
        assert_eq!((p.test_movie_window, p.test_movie_pos), (false, Some([120.5, 80.0])));
        assert_eq!(Prefs::from_json(r#"{"test_movie_pos": [1e9, 0]}"#).test_movie_pos, None);
        assert_eq!(Prefs::from_json(&serde_json::to_string(&p).unwrap()), p, "both survive saving");
        let p = Prefs::from_json(r#"{"recent": [{"path": "b.anicraft"}, {"path": "a.anicraft", "pinned": true}, {"path": "b.anicraft"}]}"#);
        let paths: Vec<_> = p.recent.entries().iter().map(|e| (e.path.display().to_string(), e.pinned)).collect();
        assert_eq!(paths, [("a.anicraft".to_string(), true), ("b.anicraft".to_string(), false)]);
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) struct TempProfile {
        pub(crate) dir: std::path::PathBuf,
    }

    #[cfg(not(target_arch = "wasm32"))]
    impl TempProfile {
        pub(crate) fn new(label: &str) -> Self {
            static SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
            let n = SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            let dir = std::env::temp_dir().join(format!("anicraft-prefs-{label}-{}-{n}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).expect("temp profile dir");
            crate::platform::set_config_dir_for_tests(Some(dir.clone()));
            crate::platform::set_recovery_dir_for_tests(Some(dir.join("Recovery")));
            TempProfile { dir }
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    impl Drop for TempProfile {
        fn drop(&mut self) {
            crate::platform::set_config_dir_for_tests(None);
            crate::platform::set_recovery_dir_for_tests(None);
            let _ = std::fs::remove_dir_all(&self.dir);
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn run_only_look_is_not_saved_by_unrelated_preference_writes() {
        use crate::theme::Palette;
        let profile = TempProfile::new("run-only");
        let saved = Prefs { theme: Palette::Light, theme_file: None, theme_follows_system: Some(false), ui_scale: 1.25, ..Prefs::default() };
        saved.save().expect("initial prefs saved");

        let ctx = egui::Context::default();
        let mut app = crate::app::App::with_context(&ctx, anicraft_engine::Session::default(), None);
        app.preview_look(&ctx, Some(Palette::HighContrast), None, Some(1.75));
        assert_eq!((app.prefs.theme, app.prefs.ui_scale), (Palette::HighContrast, 1.75));

        // Saving Prefs directly
        // must save the unrelated change without overwriting the user's saved look.
        app.prefs.start_screen = false;
        app.prefs.save().expect("unrelated direct save");
        let reloaded = Prefs::load();
        assert!(!reloaded.start_screen);
        assert_eq!((reloaded.theme, reloaded.theme_file, reloaded.theme_follows_system, reloaded.ui_scale), (saved.theme, saved.theme_file.clone(), saved.theme_follows_system, saved.ui_scale));
        assert_eq!((app.prefs.theme, app.prefs.ui_scale), (Palette::HighContrast, 1.75), "run-only look stays active in this session");

        // An unrelated change through set_prefs also keeps the persisted look intact.
        let mut p = app.prefs.clone();
        p.autosave = false;
        app.set_prefs(&ctx, p);
        let reloaded = Prefs::load();
        assert!(!reloaded.autosave);
        assert_eq!((reloaded.theme, reloaded.theme_file, reloaded.theme_follows_system, reloaded.ui_scale), (saved.theme, saved.theme_file.clone(), saved.theme_follows_system, saved.ui_scale));

        // A run-only --theme <file>.json override is not saved by unrelated writes either.
        drop(app);
        let theme_path = profile.dir.join("preview-only.json");
        std::fs::write(&theme_path, r##"{"anicraft_theme": 1, "name": "Preview Only", "colors": {"accent": "#9a3ce0"}}"##).expect("theme file");
        let mut app2 = crate::app::App::with_context(&ctx, anicraft_engine::Session::default(), None);
        app2.preview_look(&ctx, None, Some(&theme_path), None);
        assert_eq!(app2.prefs.theme_file.as_deref(), Some("preview-only"));
        app2.prefs.sound_muted = true;
        app2.prefs.save().expect("unrelated save with run-only theme file");
        let reloaded = Prefs::load();
        assert!(reloaded.sound_muted);
        assert_eq!((reloaded.theme, reloaded.theme_file, reloaded.theme_follows_system), (saved.theme, saved.theme_file, saved.theme_follows_system));
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn deliberate_look_change_in_preferences_is_saved() {
        use crate::theme::Palette;
        let _profile = TempProfile::new("deliberate");
        let saved = Prefs { theme: Palette::Light, theme_file: None, theme_follows_system: Some(false), ui_scale: 1.0, ..Prefs::default() };
        saved.save().expect("initial prefs saved");

        let ctx = egui::Context::default();
        let mut app = crate::app::App::with_context(&ctx, anicraft_engine::Session::default(), None);
        app.preview_look(&ctx, Some(Palette::HighContrast), None, Some(1.75));

        // Changing scale through the Preferences apply path saves the new scale, while the
        // untouched run-only theme stays unsaved.
        let mut p = app.prefs.clone();
        p.ui_scale = 1.5;
        app.set_prefs(&ctx, p);
        let reloaded = Prefs::load();
        assert_eq!(reloaded.ui_scale, 1.5);
        assert_eq!((reloaded.theme, reloaded.theme_follows_system), (saved.theme, saved.theme_follows_system));

        // Subsequent unrelated saves keep the newly chosen scale and still protect the theme.
        app.prefs.start_screen = false;
        app.prefs.save().expect("unrelated save after deliberate scale choice");
        let reloaded = Prefs::load();
        assert!(!reloaded.start_screen);
        assert_eq!(reloaded.ui_scale, 1.5);
        assert_eq!((reloaded.theme, reloaded.theme_follows_system), (saved.theme, saved.theme_follows_system));

        // Changing theme through Preferences clears the run-only theme override and saves it.
        let mut p = app.prefs.clone();
        p.theme = Palette::Graphite;
        p.theme_file = None;
        p.theme_follows_system = Some(false);
        app.set_prefs(&ctx, p);
        let reloaded = Prefs::load();
        assert_eq!((reloaded.theme, reloaded.theme_file, reloaded.theme_follows_system, reloaded.ui_scale), (Palette::Graphite, None, Some(false), 1.5));
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn saves_without_run_only_override_behave_as_before() {
        use crate::theme::Palette;
        let _profile = TempProfile::new("normal");
        let initial = Prefs { theme: Palette::Graphite, theme_follows_system: Some(false), ui_scale: 1.0, ..Prefs::default() };
        initial.save().expect("initial save");

        let ctx = egui::Context::default();
        let mut app = crate::app::App::with_context(&ctx, anicraft_engine::Session::default(), None);
        app.preview_look(&ctx, None, None, None);

        let mut p = app.prefs.clone();
        p.theme = Palette::Light;
        p.theme_follows_system = Some(false);
        p.ui_scale = 1.25;
        app.set_prefs(&ctx, p);
        let reloaded = Prefs::load();
        assert_eq!((reloaded.theme, reloaded.theme_follows_system, reloaded.ui_scale), (Palette::Light, Some(false), 1.25));

        app.prefs.start_screen = false;
        app.prefs.save().expect("direct save");
        let reloaded = Prefs::load();
        assert!(!reloaded.start_screen);
        assert_eq!((reloaded.theme, reloaded.theme_follows_system, reloaded.ui_scale), (Palette::Light, Some(false), 1.25));
    }
}
