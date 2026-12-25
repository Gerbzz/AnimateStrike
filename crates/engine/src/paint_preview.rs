//! A colour shown on the stage while the pointer rests on a swatch (#436, P-025).
//!
//! As in the reference app, pointing at a swatch in a picker shows that colour on what the
//! picker would change, before anything is chosen. The preview is the session's, never the
//! document's: it changes only the picture the stage draws ([`Session::stage_picture`]), so the
//! document, undo, saving and the automation interface never see it. The picker sets it while
//! the pointer is over a swatch and drops it when the pointer leaves; a click commits through
//! the command the picker always ran.

use std::hash::{Hash, Hasher};
use std::sync::Arc;

use anicraft_doc::{Document, ElementKind, Paint, Rgba};

use crate::Session;

/// What a swatch under the pointer would change, with its colour (the alpha the picker keeps).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum PaintPreview {
    /// The selected shapes' solid fills.
    Fill(Rgba),
    /// The selected shapes' strokes.
    Stroke(Rgba),
    /// The stage colour.
    Stage(Rgba),
}

impl PaintPreview {
    fn color(self) -> Rgba {
        match self {
            PaintPreview::Fill(c) | PaintPreview::Stroke(c) | PaintPreview::Stage(c) => c,
        }
    }

    /// A key for the picture it gives, apart from every other preview's.
    pub(crate) fn hash_into(self, h: &mut impl Hasher) {
        let tag: u8 = match self {
            PaintPreview::Fill(_) => 1,
            PaintPreview::Stroke(_) => 2,
            PaintPreview::Stage(_) => 3,
        };
        let c = self.color();
        (tag, [c.r, c.g, c.b, c.a].map(f32::to_bits)).hash(h);
    }
}

impl Session {
    /// `doc` (a copy of the session's document) as the stage shows it under `preview`: the
    /// selected shapes at the playhead with the colour on their fills or strokes, or the stage
    /// colour. What a click would leave alone stays: a shape without a fill or stroke, a gradient
    /// or bitmap fill (the swatches of a solid colour don't replace them in the picker either),
    /// and anything that isn't a shape.
    pub(crate) fn apply_paint_preview(&self, doc: &mut Document, preview: PaintPreview) {
        let color = preview.color();
        if let PaintPreview::Stage(c) = preview {
            doc.stage.background = c;
            return;
        }
        let Ok(tl) = crate::editing::edited_mut(doc, self.scene, &self.editing) else { return };
        for id in self.selected_layers() {
            let ids = self.selection.on(id);
            if ids.is_empty() {
                continue;
            }
            let Some(layer) = tl.layer_mut(id) else { continue };
            let Some(at) = layer.keyframes.iter().rposition(|k| k.start <= self.frame) else { continue };
            let Some(kf) = layer.keyframes.get_mut(at) else { continue };
            for e in Arc::make_mut(kf).elements_mut_where(|e| ids.contains(&e)) {
                let ElementKind::Shape(sh) = &mut e.kind else { continue };
                match preview {
                    PaintPreview::Fill(_) => {
                        if let Some(Paint::Solid(c)) = &mut sh.fill {
                            *c = color;
                        }
                    }
                    PaintPreview::Stroke(_) => {
                        if let Some(s) = &mut sh.stroke {
                            s.color = color;
                        }
                    }
                    PaintPreview::Stage(_) => {}
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn session() -> Session {
        let mut s = Session::new(Document::default());
        let p = json!({"x": 0, "y": 0, "w": 100, "h": 100, "fill": "#ff0000", "stroke": "#000000", "object": true});
        s.execute("draw.rect", &p).expect("drawn");
        s
    }

    fn fill_of(doc: &Document) -> Option<Paint> {
        let dl = anicraft_doc::evaluate(doc, 0);
        dl.items.first().and_then(|i| i.fill.clone())
    }

    #[test]
    fn a_preview_shows_on_the_stage_and_nowhere_else() {
        let mut s = session();
        let (doc, state, undo) = (s.doc.clone(), s.state, s.history().undo_len());
        let blue = Rgba::new(0.0, 0.0, 1.0, 1.0);
        s.paint_preview = Some(PaintPreview::Fill(blue));
        let pic = s.stage_picture();
        assert_eq!(fill_of(&pic.doc), Some(Paint::Solid(blue)), "the stage shows the swatch");
        assert_ne!(pic.state, state, "and its picture is keyed apart from the document's");
        assert!(s.doc == doc && s.state == state && s.history().undo_len() == undo, "the document, its state and undo are untouched");
        s.paint_preview = None;
        assert_ne!(fill_of(&s.stage_picture().doc), Some(Paint::Solid(blue)), "gone with the pointer");
    }

    #[test]
    fn a_preview_changes_only_what_is_selected() {
        let mut s = session();
        let red = fill_of(&s.doc);
        s.selection = crate::Selection::default();
        s.paint_preview = Some(PaintPreview::Fill(Rgba::new(0.0, 0.0, 1.0, 1.0)));
        assert_eq!(fill_of(&s.stage_picture().doc), red, "nothing selected: nothing changes");
    }
}
