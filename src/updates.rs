//! Update policy for first-party AnimateStrike builds.
//!
//! Upstream ArtCraft / AniCraft network auto-update checks and self-update helpers are
//! intentionally disabled (`brand::disable_updates() == true`) so portable Windows releases
//! never make background network requests or attempt unsigned self-replacement.

/// Minimal update controller kept in `App` so platform hooks stay clean and zero dormant
/// update UI is exposed.
#[derive(Default)]
pub struct Updates;

impl Updates {
    /// Startup hook (no-op when updates are disabled).
    pub fn startup(&mut self) {}

    /// Frame hook: always returns `false` (never blocks editing) when updates are disabled.
    pub fn show(&mut self, _ctx: &egui::Context, _safe_to_install: bool) -> bool {
        false
    }

    /// Exit hook (no-op when updates are disabled).
    pub fn finish(&mut self) {}
}

/// Whether an update could safely close the editor without losing pending document work.
pub(crate) fn safe_to_install(app: &crate::app::App) -> bool {
    !crate::tabs::any_dirty(app)
        && !app.s.in_gesture()
        && !app.playing
        && app.text_edit.is_none()
        && app.pen.is_none()
        && app.pencil.is_empty()
        && app.brush_samples.is_empty()
        && app.ink.is_empty()
        && app.raw_touched.is_empty()
        && app.drag == crate::app::Drag::None
        && app.motion_drag.is_none()
        && app.tl_drag == crate::timeline::TlDrag::None
        && app.me_drag.is_none()
        && app.plugin_dialog.is_none()
        && app.audio_keys.is_none()
        && app.envelope.is_none()
}

/// Installation helper hook (always `None` in AnimateStrike builds).
pub fn finish_helper() -> Option<Result<(), String>> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn updates_remain_disabled_and_non_blocking_in_animatestrike() {
        assert!(crate::brand::disable_updates());
        let mut updates = Updates::default();
        updates.startup();
        assert!(!updates.show(&egui::Context::default(), true));
        updates.finish();
        assert!(finish_helper().is_none());
    }

    #[test]
    fn unsaved_or_active_edits_report_not_safe_to_install() {
        let ctx = egui::Context::default();
        let session = anicraft_engine::Session::new(anicraft_engine::doc::sample::demo());
        let mut app = crate::app::App::with_context(&ctx, session, Some(std::path::PathBuf::from("unused.png")));
        assert!(safe_to_install(&app));
        assert!(app.run("draw.rect", serde_json::json!({"x": 0, "y": 0, "w": 10, "h": 10})).is_some());
        assert!(!safe_to_install(&app));
    }
}
