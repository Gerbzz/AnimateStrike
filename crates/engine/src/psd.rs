//! Adobe Photoshop `.psd` import for Import to Stage, backed by `craft-psd`.

use crate::{EngineError, Result, Session};
use anicraft_doc::{Bitmap, BitmapId, ElementKind, Paint, Shape};
use anicraft_geom::{Affine, FillRule, Path};
use anicraft_svg::ImportedElement;
use craft_psd::layer::{CHANNEL_REAL_USER_MASK, CHANNEL_TRANSPARENCY, CHANNEL_USER_MASK, LayerMask};
use craft_psd::{BlendMode, ColorMode, GrayImage, LayerNode, LayerRecord, PsdFile, RgbaImage, SectionType};
use std::sync::Arc;

/// Maximum group nesting depth traversed when importing a PSD.
const MAX_GROUP_DEPTH: usize = 32;

/// Maximum total decoded RGBA pixel bytes admitted per PSD import (512 MiB).
pub(crate) const MAX_DECODED_PSD_BYTES: u64 = 512 * 1024 * 1024;

/// One imported PSD layer in paint order (bottom first).
pub(crate) struct PsdLayer {
    pub name: String,
    pub visible: bool,
    pub element: ImportedElement,
}

/// Decoded PSD document ready to be placed onto the stage.
pub(crate) struct PsdImport {
    pub width: f32,
    pub height: f32,
    pub layers: Vec<PsdLayer>,
    pub last_bitmap: Option<u64>,
    pub skipped: usize,
    pub notes: Vec<String>,
}

impl PsdImport {
    pub fn report_summary(&self) -> String {
        let mut parts = Vec::new();
        if self.skipped == 1 {
            parts.push("1 layer could not be imported.".to_string());
        } else if self.skipped > 1 {
            parts.push(format!("{} layers could not be imported.", self.skipped));
        }
        parts.extend(self.notes.iter().cloned());
        parts.join(" ")
    }
}

/// Decodes a `.psd` file into bitmaps and positioned bitmap-filled shapes, one layer per PSD
/// raster layer (or one layer from the merged composite if the file has no layer records).
pub(crate) fn import(s: &mut Session, path: &std::path::Path, bytes: &[u8]) -> Result<PsdImport> {
    import_with_budget(s, path, bytes, MAX_DECODED_PSD_BYTES)
}

fn import_with_budget(s: &mut Session, path: &std::path::Path, bytes: &[u8], budget_bytes: u64) -> Result<PsdImport> {
    let psd = PsdFile::from_bytes(bytes).map_err(|e| EngineError::Format(format!("{}: {e}", path.display())))?;
    let (doc_w, doc_h) = (psd.header.width, psd.header.height);
    if doc_w == 0 || doc_h == 0 {
        return Err(EngineError::State(format!("{} has an empty canvas", path.display())));
    }

    let mut layers = Vec::new();
    let mut collector = Collector {
        s,
        path,
        bitmaps: Vec::new(),
        visited_non_empty: 0,
        skipped: 0,
        notes: Vec::new(),
        decoded_bytes: 0,
        budget_bytes,
    };

    if psd.layers().is_empty() {
        let composite_bytes = composite_decode_bytes(
            u64::from(doc_w),
            u64::from(doc_h),
            psd.header.depth,
            psd.header.channels,
            psd.header.color_mode,
            psd.merged_has_alpha(),
        )
        .ok_or_else(|| collector.budget_error())?;
        collector.admit_bytes(composite_bytes)?;
        let img = psd.composite_rgba8().map_err(|e| EngineError::Format(format!("{}: {e}", path.display())))?;
        let name: String = path.file_stem().map_or_else(|| "Background".into(), |n| n.to_string_lossy().chars().take(128).collect());
        if let Some((bmp, layer)) = build_layer(collector.s, name, true, 1.0, img) {
            collector.bitmaps.push(bmp);
            layers.push(layer);
            if let Some((block, err)) = psd.unreadable_layer_block() {
                collector.notes.push(format!(
                    "Source layers ({}) could not be read ({err}); imported the merged composite image instead.",
                    String::from_utf8_lossy(&block.key)
                ));
            }
        } else {
            collector.skipped += 1;
        }
    } else {
        let total_non_empty = psd
            .layers()
            .iter()
            .filter(|rec| {
                !matches!(
                    rec.section_type(),
                    SectionType::BoundingDivider | SectionType::OpenFolder | SectionType::ClosedFolder
                ) && rec.rect.width() > 0
                    && rec.rect.height() > 0
            })
            .count();
        let tree = psd.layer_tree_max_depth(MAX_GROUP_DEPTH);
        collector.visit(&psd, &tree, true, 1.0, &mut layers)?;
        collector.skipped += total_non_empty.saturating_sub(collector.visited_non_empty);
    }

    if layers.is_empty() {
        return Err(EngineError::State(format!("{} has no layers AnimateStrike can import.", path.display())));
    }

    let last_bitmap = collector.bitmaps.last().map(|b| b.id.0);
    collector.s.doc.bitmaps.extend(collector.bitmaps);
    Ok(PsdImport {
        width: doc_w as f32,
        height: doc_h as f32,
        layers,
        last_bitmap,
        skipped: collector.skipped,
        notes: collector.notes,
    })
}

fn layer_rgba_bytes(width: u64, height: u64) -> Option<u64> {
    width.checked_mul(height)?.checked_mul(4)
}

fn native_plane_bytes(w: u64, h: u64, depth: u16) -> Option<u64> {
    let pixels = w.checked_mul(h)?;
    match depth {
        1 => w.div_ceil(8).checked_mul(h),
        8 => Some(pixels),
        16 => pixels.checked_mul(2),
        32 => pixels.checked_mul(4),
        _ => None,
    }
}

/// Maximum scratch buffer retained by ZIP decompression during channel conversion (1 MiB).
const ZIP_SCRATCH_BYTES: u64 = 1024 * 1024;

fn color_channel_count(color_mode: ColorMode) -> Option<u64> {
    match color_mode {
        ColorMode::Rgb | ColorMode::Lab => Some(3),
        ColorMode::Cmyk => Some(4),
        ColorMode::Grayscale | ColorMode::Indexed | ColorMode::Bitmap | ColorMode::Duotone => Some(1),
        _ => None,
    }
}

/// Peak extra bytes held above the RGBA8 output by `Layer::rgba8`, taking the larger of
/// the conversion phase (converted planes + native channel + ZIP scratch, before output)
/// and the interleaving phase (converted planes + output, after native channels are freed).
fn layer_transient_decode_bytes(width: u64, height: u64, depth: u16, color_mode: ColorMode, record: &LayerRecord) -> Option<u64> {
    let pixels = width.checked_mul(height)?;
    let color_channels = color_channel_count(color_mode)?;
    let has_alpha = u64::from(record.channel(CHANNEL_TRANSPARENCY).is_some());
    let converted_planes = pixels.checked_mul(color_channels + has_alpha)?;
    if depth == 8 {
        return Some(converted_planes);
    }
    let conversion_extra = native_plane_bytes(width, height, depth)?.checked_add(ZIP_SCRATCH_BYTES)?;
    let output_bytes = layer_rgba_bytes(width, height)?;
    converted_planes.checked_add(conversion_extra.saturating_sub(output_bytes))
}

/// Peak decoded byte size held simultaneously by `PsdFile::composite_rgba8`:
/// all `channels` native planes at `depth`, converted 8-bit planes (color channels plus
/// merged alpha when `depth != 8`), plus the 8-bit RGBA output buffer.
fn composite_decode_bytes(
    width: u64,
    height: u64,
    depth: u16,
    channels: u16,
    color_mode: ColorMode,
    merged_has_alpha: bool,
) -> Option<u64> {
    let native_plane = native_plane_bytes(width, height, depth)?;
    let native_bytes = native_plane.checked_mul(u64::from(channels))?;
    let conversion_bytes = if depth == 8 {
        0
    } else {
        let converted_channels = color_channel_count(color_mode)
            .map_or(u64::from(channels), |cc| cc + u64::from(merged_has_alpha));
        width.checked_mul(height)?.checked_mul(converted_channels)?
    };
    let output_bytes = layer_rgba_bytes(width, height)?;
    native_bytes.checked_add(conversion_bytes)?.checked_add(output_bytes)
}

/// Peak decoded byte size held simultaneously by `Layer::user_mask`: the native channel plane at
/// `depth` (`ceil(w/8) * h` for 1-bit; `w * h * bytes_per_sample` for 8/16/32-bit) plus the
/// converted 8-bit `GrayImage` buffer (`w * h`).
fn user_mask_bytes(record: &LayerRecord, depth: u16) -> Option<std::result::Result<u64, ()>> {
    let id = if record.channel(CHANNEL_REAL_USER_MASK).is_some() {
        CHANNEL_REAL_USER_MASK
    } else if record.channel(CHANNEL_USER_MASK).is_some() {
        CHANNEL_USER_MASK
    } else {
        return None;
    };
    let rect = record.channel_rect(id);
    let (mw, mh) = (rect.width(), rect.height());
    if mw <= 0 || mh <= 0 {
        return Some(Ok(0));
    }
    let (w, h) = (mw as u64, mh as u64);
    let Some(gray_bytes) = w.checked_mul(h) else {
        return Some(Err(()));
    };
    let Some(native_bytes) = native_plane_bytes(w, h, depth) else {
        return Some(Err(()));
    };
    Some(native_bytes.checked_add(gray_bytes).ok_or(()))
}

struct Collector<'a> {
    s: &'a mut Session,
    path: &'a std::path::Path,
    bitmaps: Vec<Arc<Bitmap>>,
    visited_non_empty: usize,
    skipped: usize,
    notes: Vec<String>,
    decoded_bytes: u64,
    budget_bytes: u64,
}

impl Collector<'_> {
    fn admit_bytes(&mut self, bytes: u64) -> Result<()> {
        let next_total = self.decoded_bytes.checked_add(bytes).ok_or_else(|| self.budget_error())?;
        if next_total > self.budget_bytes {
            return Err(self.budget_error());
        }
        self.decoded_bytes = next_total;
        Ok(())
    }

    fn release_bytes(&mut self, bytes: u64) {
        self.decoded_bytes = self.decoded_bytes.saturating_sub(bytes);
    }

    fn admit_pixels(&mut self, width: u64, height: u64) -> Result<u64> {
        let layer_bytes = layer_rgba_bytes(width, height).ok_or_else(|| self.budget_error())?;
        self.admit_bytes(layer_bytes)?;
        Ok(layer_bytes)
    }

    fn admit_user_mask(&mut self, record: &LayerRecord, depth: u16) -> Result<Option<u64>> {
        if user_mask_is_disabled(record) {
            return Ok(None);
        }
        let Some(res) = user_mask_bytes(record, depth) else {
            return Ok(None);
        };
        let mask_bytes = res.map_err(|()| self.budget_error())?;
        self.admit_bytes(mask_bytes)?;
        Ok(Some(mask_bytes))
    }

    fn check_peak_bytes(&self, transient_bytes: u64) -> Result<()> {
        let Some(peak) = self.decoded_bytes.checked_add(transient_bytes) else {
            return Err(self.budget_error());
        };
        if peak > MAX_DECODED_PSD_BYTES {
            return Err(self.budget_error());
        }
        Ok(())
    }

    fn budget_error(&self) -> EngineError {
        let mib = self.budget_bytes / (1024 * 1024);
        if mib > 0 {
            EngineError::Format(format!("{} exceeds the {mib} MiB decoded pixel budget for PSD import", self.path.display()))
        } else {
            EngineError::Format(format!("{} exceeds the {} byte decoded pixel budget for PSD import", self.path.display(), self.budget_bytes))
        }
    }

    fn visit(&mut self, psd: &PsdFile, nodes: &[LayerNode], parent_visible: bool, parent_alpha: f32, out: &mut Vec<PsdLayer>) -> Result<()> {
        let has_clipped = nodes.iter().any(|n| {
            matches!(n, LayerNode::Layer { index } if psd.layers().get(*index).is_some_and(|r| r.clipping != 0))
        });
        let mut pending_clip: Option<PendingClipStack> = None;

        for node in nodes {
            match node {
                LayerNode::Group { index, children, .. } => {
                    self.flush_clip_stack(&mut pending_clip, out);
                    if let Some(rec) = psd.layers().get(*index)
                        && has_enabled_user_mask(rec)
                    {
                        let name = display_name(&rec.name(), "Group", *index);
                        self.notes.push(format!("Group '{name}' has a raster mask that was omitted."));
                    }
                    if let Some(rec) = psd.layers().get(*index)
                        && rec.blend_mode == BlendMode::Normal
                        && rec.opacity < 255
                    {
                        // Normal-mode groups with opacity < 255 composite their children at full
                        // group opacity first, then fade the combined result as one isolated unit.
                        let mut group_layers = Vec::new();
                        self.visit(psd, children, true, 1.0, &mut group_layers)?;
                        if !group_layers.is_empty() {
                            let name = display_name(&rec.name(), "Group", *index);
                            let member_layers: Vec<Arc<anicraft_doc::Layer>> = group_layers
                                .into_iter()
                                .rev()
                                .map(|gl| {
                                    let mut layer = anicraft_doc::Layer::new(anicraft_doc::LayerId(self.s.doc.alloc_id()), gl.name);
                                    layer.visible = gl.visible;
                                    let el_id = anicraft_doc::ElementId(self.s.doc.alloc_id());
                                    let el = Arc::new(anicraft_doc::Element {
                                        id: el_id,
                                        name: gl.element.name,
                                        transform: gl.element.transform,
                                        color: anicraft_doc::ColorEffect::opacity(gl.element.alpha),
                                        kind: gl.element.kind,
                                    });
                                    let mut kf = anicraft_doc::Keyframe::new(0, 1);
                                    kf.elements = vec![el];
                                    layer.keyframes = vec![Arc::new(kf)];
                                    Arc::new(layer)
                                })
                                .collect();
                            let group_alpha = (parent_alpha * (f32::from(rec.opacity) / 255.0)).clamp(0.0, 1.0);
                            let element = ImportedElement {
                                name: name.clone(),
                                transform: Affine::IDENTITY,
                                alpha: group_alpha,
                                kind: ElementKind::Group { members: anicraft_doc::Timeline { layers: member_layers } },
                            };
                            out.push(PsdLayer {
                                name,
                                visible: parent_visible && rec.is_visible(),
                                element,
                            });
                        }
                    } else {
                        let (vis, alpha) = match psd.layers().get(*index) {
                            Some(rec) => {
                                if !matches!(rec.blend_mode, BlendMode::Normal | BlendMode::PassThrough) {
                                    let name = display_name(&rec.name(), "Group", *index);
                                    self.notes.push(format!(
                                        "Group '{}' uses unsupported blend mode {:?}; imported as Normal.",
                                        name, rec.blend_mode
                                    ));
                                }
                                (parent_visible && rec.is_visible(), parent_alpha * (f32::from(rec.opacity) / 255.0))
                            }
                            None => (parent_visible, parent_alpha),
                        };
                        self.visit(psd, children, vis, alpha, out)?;
                    }
                }
                LayerNode::Layer { index } => {
                    let Some(layer) = psd.layer(*index) else {
                        continue;
                    };
                    let is_clipped = layer.record.clipping != 0;
                    if !is_clipped {
                        self.flush_clip_stack(&mut pending_clip, out);
                    }
                    let (rw, rh) = (layer.record.rect.width(), layer.record.rect.height());
                    if rw <= 0 || rh <= 0 {
                        continue;
                    }
                    self.visited_non_empty += 1;
                    if is_clipped {
                        let Some(stack) = &mut pending_clip else {
                            self.skipped += 1;
                            continue;
                        };
                        if !layer.record.is_visible() {
                            stack.hidden_clipped.push(display_name(&layer.name(), "Layer", *index));
                            continue;
                        }
                    }
                    let pixel_bytes = self.admit_pixels(rw as u64, rh as u64)?;
                    let mask_bytes = self.admit_user_mask(layer.record, psd.header.depth)?;
                    let layer_charge = pixel_bytes + mask_bytes.unwrap_or(0);
                    let Some(transient_bytes) = layer_transient_decode_bytes(
                        rw as u64,
                        rh as u64,
                        psd.header.depth,
                        psd.header.color_mode,
                        layer.record,
                    ) else {
                        self.release_bytes(layer_charge);
                        self.skipped += 1;
                        continue;
                    };
                    self.check_peak_bytes(transient_bytes)?;
                    let name = display_name(&layer.name(), "Layer", *index);
                    let Ok(mut img) = layer.rgba8() else {
                        self.release_bytes(layer_charge);
                        self.skipped += 1;
                        continue;
                    };
                    if mask_bytes.is_some() {
                        match layer.user_mask() {
                            Some(Ok(mask)) => apply_user_mask(
                                &mut img,
                                &mask,
                                user_mask_is_relative(layer.record),
                                user_mask_is_inverted(layer.record),
                            ),
                            Some(Err(err)) => {
                                self.release_bytes(layer_charge);
                                self.skipped += 1;
                                self.notes.push(format!("Skipped layer '{name}': failed to decode user mask ({err})."));
                                continue;
                            }
                            None => {}
                        }
                    }
                    let own_alpha = (f32::from(layer.record.opacity) / 255.0).clamp(0.0, 1.0);
                    let visible = parent_visible && layer.record.is_visible();
                    if layer.record.blend_mode != BlendMode::Normal && (!is_clipped || layer.record.is_visible()) {
                        self.notes.push(format!(
                            "Layer '{name}' uses unsupported blend mode {:?}; imported as Normal.",
                            layer.record.blend_mode
                        ));
                    }
                    if is_clipped {
                        if let Some(stack) = &mut pending_clip {
                            if layer.record.is_visible() {
                                composite_clipped_layer(&mut stack.img, &img, own_alpha);
                                stack.clipped_names.push(name);
                            } else {
                                stack.hidden_clipped.push(name);
                            }
                        } else {
                            self.skipped += 1;
                        }
                        self.release_bytes(layer_charge);
                        continue;
                    }
                    if has_clipped {
                        pending_clip = Some(PendingClipStack {
                            name,
                            visible,
                            parent_alpha,
                            base_own_alpha: own_alpha,
                            base_charge: layer_charge,
                            img,
                            clipped_names: Vec::new(),
                            hidden_clipped: Vec::new(),
                        });
                    } else {
                        let alpha = (parent_alpha * own_alpha).clamp(0.0, 1.0);
                        if let Some((bmp, psd_layer)) = build_layer(self.s, name, visible, alpha, img) {
                            self.bitmaps.push(bmp);
                            out.push(psd_layer);
                        } else {
                            self.release_bytes(layer_charge);
                            self.skipped += 1;
                        }
                    }
                }
            }
        }
        self.flush_clip_stack(&mut pending_clip, out);
        Ok(())
    }

    fn flush_clip_stack(&mut self, pending: &mut Option<PendingClipStack>, out: &mut Vec<PsdLayer>) {
        let Some(mut stack) = pending.take() else {
            return;
        };
        let has_composited = !stack.clipped_names.is_empty();
        let layer_alpha = if has_composited {
            if stack.base_own_alpha < 1.0 {
                for px in stack.img.data.as_chunks_mut::<4>().0 {
                    px[3] = (f32::from(px[3]) * stack.base_own_alpha).round().clamp(0.0, 255.0) as u8;
                }
            }
            stack.parent_alpha
        } else {
            (stack.parent_alpha * stack.base_own_alpha).clamp(0.0, 1.0)
        };
        if let Some((bmp, psd_layer)) = build_layer(self.s, stack.name.clone(), stack.visible, layer_alpha, stack.img) {
            self.bitmaps.push(bmp);
            out.push(psd_layer);
            if has_composited {
                let (noun, verb) = if stack.clipped_names.len() == 1 {
                    ("layer", "is")
                } else {
                    ("layers", "are")
                };
                self.notes.push(format!(
                    "Clipping stack \"{}\" was flattened into one bitmap. Clipped {} {} {} not independently editable in the imported timeline.",
                    stack.name,
                    noun,
                    format_quoted_list(&stack.clipped_names),
                    verb,
                ));
            }
        } else {
            self.release_bytes(stack.base_charge);
            self.skipped += 1 + stack.clipped_names.len();
        }
        if !stack.hidden_clipped.is_empty() {
            let (noun, verb) = if stack.hidden_clipped.len() == 1 {
                ("layer", "was")
            } else {
                ("layers", "were")
            };
            self.notes.push(format!(
                "Hidden clipped {} {} {} omitted from clipping stack \"{}\".",
                noun,
                format_quoted_list(&stack.hidden_clipped),
                verb,
                stack.name,
            ));
        }
    }
}

fn format_quoted_list(names: &[String]) -> String {
    match names {
        [] => String::new(),
        [a] => format!("\"{a}\""),
        [a, b] => format!("\"{a}\" and \"{b}\""),
        [head @ .., last] => {
            let head_str = head.iter().map(|n| format!("\"{n}\"")).collect::<Vec<_>>().join(", ");
            format!("{head_str}, and \"{last}\"")
        }
    }
}

fn display_name(raw_name: &str, fallback_prefix: &str, index: usize) -> String {
    if raw_name.trim().is_empty() {
        format!("{fallback_prefix} {}", index + 1)
    } else {
        raw_name.chars().take(128).collect()
    }
}

fn build_layer(s: &mut Session, name: String, visible: bool, alpha: f32, img: RgbaImage) -> Option<(Arc<Bitmap>, PsdLayer)> {
    let id = BitmapId(s.doc.alloc_id());
    let (w, h) = (img.width, img.height);
    let (left, top) = (img.left, img.top);
    let bitmap = Bitmap::from_rgba_stored(id, name.clone(), w, h, &img.data)?;
    let shape = Shape {
        path: Arc::new(Path::rect(0.0, 0.0, w as f32, h as f32)),
        fill: Some(Paint::Bitmap { bitmap: id, repeat: false, matrix: Affine::IDENTITY }),
        stroke: None,
        fill_rule: FillRule::NonZero,
        merge: false,
        warp: None,
        primitive: None,
    };
    let element = ImportedElement {
        name: name.clone(),
        transform: Affine::translate(left as f32, top as f32),
        alpha,
        kind: ElementKind::Shape(shape),
    };
    Some((Arc::new(bitmap), PsdLayer { name, visible, element }))
}

struct PendingClipStack {
    name: String,
    visible: bool,
    parent_alpha: f32,
    base_own_alpha: f32,
    base_charge: u64,
    img: RgbaImage,
    clipped_names: Vec<String>,
    hidden_clipped: Vec<String>,
}

/// Composites a clipped layer (`clipping != 0`) src-over onto the clipping stack's base image
/// while keeping the base image's alpha channel intact so base coverage/opacity applies once.
fn composite_clipped_layer(base: &mut RgbaImage, clipped: &RgbaImage, clipped_opacity: f32) {
    let (bw, bh) = (base.width as usize, base.height as usize);
    let (b_left, b_top) = (i64::from(base.left), i64::from(base.top));
    let (c_left, c_top) = (i64::from(clipped.left), i64::from(clipped.top));
    let (c_right, c_bottom) = (c_left + i64::from(clipped.width), c_top + i64::from(clipped.height));
    let cw = clipped.width as usize;

    let y_start = (c_top - b_top).max(0).min(bh as i64) as usize;
    let y_end = (c_bottom - b_top).max(0).min(bh as i64) as usize;
    let x_start = (c_left - b_left).max(0).min(bw as i64) as usize;
    let x_end = (c_right - b_left).max(0).min(bw as i64) as usize;
    if x_start >= x_end || y_start >= y_end {
        return;
    }

    for by in y_start..y_end {
        let doc_y = b_top + by as i64;
        let cy = (doc_y - c_top) as usize;
        for bx in x_start..x_end {
            let doc_x = b_left + bx as i64;
            let b_idx = (by * bw + bx) * 4;
            if base.data.get(b_idx + 3).copied().unwrap_or(0) == 0 {
                continue;
            }
            let cx = (doc_x - c_left) as usize;
            let c_idx = (cy * cw + cx) * 4;
            let Some(src) = clipped.data.get(c_idx..c_idx + 4) else { continue };
            let sa = (f32::from(src[3]) / 255.0) * clipped_opacity;
            if sa <= 0.0 {
                continue;
            }
            if let Some(dst) = base.data.get_mut(b_idx..b_idx + 3) {
                for (d, s) in dst.iter_mut().zip(src.iter().take(3)) {
                    let blended = f32::from(*s) * sa + f32::from(*d) * (1.0 - sa);
                    *d = blended.round().clamp(0.0, 255.0) as u8;
                }
            }
        }
    }
}

fn selected_user_mask_flags(record: &LayerRecord) -> Option<u8> {
    let m = record.layer_mask()?;
    if record.channel(CHANNEL_REAL_USER_MASK).is_some() {
        Some(m.real.map_or(m.flags, |r| r.flags))
    } else if record.channel(CHANNEL_USER_MASK).is_some() {
        Some(m.flags)
    } else {
        None
    }
}

fn user_mask_is_relative(record: &LayerRecord) -> bool {
    selected_user_mask_flags(record).is_some_and(|flags| flags & LayerMask::FLAG_RELATIVE != 0)
}

fn user_mask_is_disabled(record: &LayerRecord) -> bool {
    selected_user_mask_flags(record).is_some_and(|flags| flags & LayerMask::FLAG_DISABLED != 0)
}

fn has_enabled_user_mask(record: &LayerRecord) -> bool {
    selected_user_mask_flags(record).is_some_and(|flags| flags & LayerMask::FLAG_DISABLED == 0)
}

fn user_mask_is_inverted(record: &LayerRecord) -> bool {
    selected_user_mask_flags(record).is_some_and(|flags| flags & LayerMask::FLAG_INVERT != 0)
}

fn apply_user_mask(img: &mut RgbaImage, mask: &GrayImage, relative: bool, inverted: bool) {
    let (iw, ih) = (img.width as usize, img.height as usize);
    let (m_left, m_top) = if relative {
        (i64::from(mask.left) + i64::from(img.left), i64::from(mask.top) + i64::from(img.top))
    } else {
        (i64::from(mask.left), i64::from(mask.top))
    };
    let (m_right, m_bottom) = (m_left + i64::from(mask.width), m_top + i64::from(mask.height));
    let mw = mask.width as usize;

    for ly in 0..ih {
        let doc_y = i64::from(img.top) + ly as i64;
        for lx in 0..iw {
            let doc_x = i64::from(img.left) + lx as i64;
            let m = if doc_x >= m_left && doc_x < m_right && doc_y >= m_top && doc_y < m_bottom {
                let mx = (doc_x - m_left) as usize;
                let my = (doc_y - m_top) as usize;
                mask.data.get(my * mw + mx).copied().unwrap_or(mask.default_value)
            } else {
                mask.default_value
            };
            let m = if inverted { 255 - m } else { m };
            let idx = (ly * iw + lx) * 4 + 3;
            if let Some(a) = img.data.get_mut(idx) {
                *a = ((u16::from(*a) * u16::from(m) + 127) / 255) as u8;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::Session;
    use anicraft_doc::LayerKind;
    use craft_psd::{GroupSpec, LayerSpec, MaskData, MaskSpec, PixelData, PsdBuilder};
    use serde_json::json;

    #[test]
    fn import_to_stage_reads_multilayer_psd_with_names_positions_and_visibility() {
        let mut b = PsdBuilder::new(20, 10);
        let mut bg = LayerSpec::new("Backdrop", 0, 0, 4, 2, PixelData::Rgba8([255, 0, 0, 255].repeat(8)));
        bg.visible = false;
        b.push_layer(bg);
        let mut fg = LayerSpec::new("Hero", 6, 3, 2, 2, PixelData::Rgba8([0, 255, 0, 255].repeat(4)));
        fg.opacity = 128;
        b.push_layer(fg);
        b.composite(PixelData::Rgba8([0, 0, 0, 0].repeat(200)));
        let bytes = b.to_bytes().unwrap_or_default();
        assert!(!bytes.is_empty());

        let path = std::env::temp_dir().join(format!("anicraft-psd-test-{}.psd", std::process::id()));
        let wrote = std::fs::write(&path, &bytes);
        assert!(wrote.is_ok());

        let mut s = Session::new(anicraft_doc::Document::default());
        let res = s.execute("file.import", &json!({"path": path.display().to_string()}));
        let _ = std::fs::remove_file(&path);

        assert!(res.is_ok());
        if let Ok(v) = res {
            assert_eq!(v["elements"], 2);
            assert_eq!(v["layers"], 3);
            assert_eq!(v["width"], 20.0);
            assert_eq!(v["height"], 10.0);
            assert_eq!(s.doc.bitmaps.len(), 2);

            let tl = s.timeline();
            let folder = tl.layers.iter().find(|l| l.kind == LayerKind::Folder);
            assert!(folder.is_some());
            let names: Vec<(&str, bool)> = tl.layers.iter().filter(|l| l.kind == LayerKind::Normal && l.parent == folder.map(|f| f.id)).map(|l| (l.name.as_str(), l.visible)).collect();
            assert_eq!(names, [("Hero", true), ("Backdrop", false)]);
        }
    }

    #[test]
    fn import_to_stage_reads_flattened_psd_via_composite() {
        let mut b = PsdBuilder::new(4, 3);
        b.composite(PixelData::Rgba8([10, 20, 30, 255].repeat(12)));
        let bytes = b.to_bytes().unwrap_or_default();

        let path = std::env::temp_dir().join(format!("anicraft-psd-flat-{}.psd", std::process::id()));
        let wrote = std::fs::write(&path, &bytes);
        assert!(wrote.is_ok());

        let mut s = Session::new(anicraft_doc::Document::default());
        let res = s.execute("file.import", &json!({"path": path.display().to_string()}));
        let _ = std::fs::remove_file(&path);

        assert!(res.is_ok());
        if let Ok(v) = res {
            assert_eq!(v["elements"], 1);
            assert_eq!(v["layers"], 1);
            assert_eq!(s.doc.bitmaps.len(), 1);
        }
    }

    #[test]
    fn import_to_stage_reports_layers_beyond_max_group_depth() {
        let mut b = PsdBuilder::new(8, 8);
        b.push_layer(LayerSpec::new("Shallow", 0, 0, 2, 2, PixelData::Rgba8([255, 0, 0, 255].repeat(4))));
        for i in 0..=super::MAX_GROUP_DEPTH {
            b.begin_group(GroupSpec::new(format!("G{i}")));
        }
        b.push_layer(LayerSpec::new("TooDeep", 0, 0, 2, 2, PixelData::Rgba8([0, 0, 255, 255].repeat(4))));
        for _ in 0..=super::MAX_GROUP_DEPTH {
            assert!(b.end_group().is_ok());
        }
        b.composite(PixelData::Rgba8([0, 0, 0, 0].repeat(64)));
        let bytes = b.to_bytes().unwrap_or_default();
        assert!(!bytes.is_empty());

        let path = std::env::temp_dir().join(format!("anicraft-psd-deep-{}.psd", std::process::id()));
        let wrote = std::fs::write(&path, &bytes);
        assert!(wrote.is_ok());

        let mut s = Session::new(anicraft_doc::Document::default());
        let res = s.execute("file.import", &json!({"path": path.display().to_string()}));
        let _ = std::fs::remove_file(&path);

        assert!(res.is_ok());
        if let Ok(v) = res {
            assert_eq!(v["elements"], 1);
            assert_eq!(v["skipped"]["layer"], 1);
            assert_eq!(v["report"], "1 layer could not be imported.");
        }
    }

    #[test]
    fn import_with_budget_accepts_within_limit_and_rejects_excess_without_partial_state() {
        let mut b = PsdBuilder::new(4, 4);
        b.push_layer(LayerSpec::new("First", 0, 0, 4, 4, PixelData::Rgba8([255, 0, 0, 255].repeat(16))));
        b.push_layer(LayerSpec::new("Second", 0, 0, 4, 4, PixelData::Rgba8([0, 255, 0, 255].repeat(16))));
        b.composite(PixelData::Rgba8([0, 0, 0, 0].repeat(16)));
        let bytes = b.to_bytes().unwrap_or_default();
        assert!(!bytes.is_empty());

        let path = std::path::Path::new("budget.psd");
        // Two 4x4 RGBA layers = 128 bytes total.
        let mut ok_session = Session::new(anicraft_doc::Document::default());
        let ok_res = super::import_with_budget(&mut ok_session, path, &bytes, 128);
        assert!(ok_res.is_ok());
        assert_eq!(ok_session.doc.bitmaps.len(), 2);

        // Budget of 100 bytes admits the first 64-byte layer, then rejects the second before decoding.
        let mut err_session = Session::new(anicraft_doc::Document::default());
        let before_layers = err_session.timeline().layers.len();
        let err_res = super::import_with_budget(&mut err_session, path, &bytes, 100);
        assert!(matches!(err_res, Err(crate::EngineError::Format(ref m)) if m.contains("decoded pixel budget")));
        assert_eq!(err_session.doc.bitmaps.len(), 0);
        assert_eq!(err_session.timeline().layers.len(), before_layers);
    }

    #[test]
    fn import_to_stage_rejects_over_512_mib_psd_before_decoding_layers_and_leaves_stage_clean() {
        let mut b = PsdBuilder::new(4, 4);
        b.push_layer(LayerSpec::new("Small", 0, 0, 2, 2, PixelData::Rgba8([255, 0, 0, 255].repeat(4))));
        b.push_layer(LayerSpec::new("Huge", 0, 0, 2, 2, PixelData::Rgba8([0, 255, 0, 255].repeat(4))));
        b.composite(PixelData::Rgba8([0, 0, 0, 0].repeat(16)));
        let built = b.build();
        assert!(built.is_ok());
        let Ok(mut psd) = built else {
            return;
        };
        // Mutate the second layer's rect to 12000x12000 (~549 MiB RGBA) without changing its
        // 2x2 channel payload: if rgba8() were called, it would fail with a channel-size error
        // instead of the 512 MiB budget error.
        if let Some(rec) = psd.layers_mut().get_mut(1) {
            rec.rect = craft_psd::Rect { top: 0, left: 0, bottom: 12000, right: 12000 };
        }
        let bytes = psd.to_bytes().unwrap_or_default();
        assert!(!bytes.is_empty());

        let path = std::env::temp_dir().join(format!("anicraft-psd-budget-{}.psd", std::process::id()));
        let wrote = std::fs::write(&path, &bytes);
        assert!(wrote.is_ok());

        let mut s = Session::new(anicraft_doc::Document::default());
        let before_layers = s.timeline().layers.len();
        let before_bitmaps = s.doc.bitmaps.len();
        let res = s.execute("file.import", &json!({"path": path.display().to_string()}));
        let _ = std::fs::remove_file(&path);

        assert!(matches!(res, Err(crate::EngineError::Format(ref m)) if m.contains("512 MiB decoded pixel budget")));
        assert_eq!(s.timeline().layers.len(), before_layers);
        assert_eq!(s.doc.bitmaps.len(), before_bitmaps);
    }

    #[test]
    fn import_with_budget_counts_real_and_standard_user_mask_channels() {
        let mut b = PsdBuilder::new(4, 4);
        let mut layer = LayerSpec::new("Masked", 0, 0, 2, 2, PixelData::Rgba8([255, 0, 0, 255].repeat(4)));
        layer.mask = Some(MaskSpec {
            rect: craft_psd::Rect { top: 0, left: 0, bottom: 2, right: 2 },
            data: vec![128, 128, 128, 128],
            default_color: 255,
            disabled: false,
        });
        b.push_layer(layer);
        b.composite(PixelData::Rgba8([0, 0, 0, 0].repeat(16)));
        let bytes = b.to_bytes().unwrap_or_default();
        assert!(!bytes.is_empty());

        let path = std::path::Path::new("masked-budget.psd");
        // 2x2 RGBA (16 bytes) + 2x2 8-bit user mask (4 native + 4 GrayImage = 8 bytes) = 24 bytes total.
        let mut ok_session = Session::new(anicraft_doc::Document::default());
        assert!(super::import_with_budget(&mut ok_session, path, &bytes, 24).is_ok());
        assert_eq!(ok_session.doc.bitmaps.len(), 1);

        // 23 bytes admits the 16-byte layer (and would have admitted a 4-byte 1-bpp-only count)
        // but rejects the 8-byte peak 8-bit mask allocation.
        let mut err_session = Session::new(anicraft_doc::Document::default());
        let before_layers = err_session.timeline().layers.len();
        let err_res = super::import_with_budget(&mut err_session, path, &bytes, 23);
        assert!(matches!(err_res, Err(crate::EngineError::Format(ref m)) if m.contains("decoded pixel budget")));
        assert_eq!(err_session.doc.bitmaps.len(), 0);
        assert_eq!(err_session.timeline().layers.len(), before_layers);

        // When CHANNEL_REAL_USER_MASK (-3) is also present, user_mask_bytes must select it over -2.
        let built = b.build();
        assert!(built.is_ok());
        if let Ok(mut psd) = built {
            if let Some(rec) = psd.layers_mut().get_mut(0) {
                rec.channels.push(craft_psd::ChannelData::new(super::CHANNEL_REAL_USER_MASK, Some(craft_psd::Compression::Raw), vec![255; 4]));
                if let MaskData::Mask(m) = &mut rec.mask {
                    m.real = Some(craft_psd::RealMask {
                        flags: 0,
                        background: 0,
                        rect: craft_psd::Rect { top: 0, left: 0, bottom: 10, right: 10 },
                    });
                }
            }
            assert_eq!(psd.layers().first().and_then(|r| super::user_mask_bytes(r, 8)), Some(Ok(200)));
        }
    }

    #[test]
    fn user_mask_bytes_accounts_for_native_and_gray_buffers_across_depths() {
        let mut b = PsdBuilder::new(16, 16);
        let mut layer = LayerSpec::new("L", 0, 0, 2, 2, PixelData::Rgba8([255, 0, 0, 255].repeat(4)));
        layer.mask = Some(MaskSpec {
            rect: craft_psd::Rect { top: 0, left: 0, bottom: 3, right: 10 },
            data: vec![255; 30],
            default_color: 255,
            disabled: false,
        });
        b.push_layer(layer);
        b.composite(PixelData::Rgba8([0, 0, 0, 0].repeat(256)));
        let built = b.build();
        assert!(built.is_ok());
        let Ok(psd) = built else {
            return;
        };
        let Some(rec) = psd.layers().first() else {
            return;
        };
        // 10x3 mask: ceil(10/8)*3 + 30 = 6 + 30 = 36 bytes at 1-bit; 2x, 3x, 5x at 8/16/32-bit.
        assert_eq!(super::user_mask_bytes(rec, 1), Some(Ok(36)));
        assert_eq!(super::user_mask_bytes(rec, 8), Some(Ok(60)));
        assert_eq!(super::user_mask_bytes(rec, 16), Some(Ok(90)));
        assert_eq!(super::user_mask_bytes(rec, 32), Some(Ok(150)));
        assert_eq!(super::user_mask_bytes(rec, 24), Some(Err(())));
    }

    #[test]
    fn import_to_stage_rejects_32bit_user_mask_whose_gray_output_alone_fits_in_512_mib() {
        let mut b = PsdBuilder::new(4, 4);
        let mut layer = LayerSpec::new("Small32BitWithMask", 0, 0, 2, 2, PixelData::Rgba8([255, 0, 0, 255].repeat(4)));
        layer.mask = Some(MaskSpec {
            rect: craft_psd::Rect { top: 0, left: 0, bottom: 2, right: 2 },
            data: vec![255; 4],
            default_color: 255,
            disabled: false,
        });
        b.push_layer(layer);
        b.composite(PixelData::Rgba8([0, 0, 0, 0].repeat(16)));
        let built = b.build();
        assert!(built.is_ok());
        let Ok(mut psd) = built else {
            return;
        };
        // 32-bit PSD with a 22000x22000 mask: GrayImage alone is 484,000,000 bytes (< 512 MiB),
        // but native (1,936,000,000) + GrayImage (484,000,000) = 2,420,000,000 bytes (> 512 MiB).
        psd.header.depth = 32;
        if let Some(rec) = psd.layers_mut().get_mut(0)
            && let MaskData::Mask(m) = &mut rec.mask
        {
            m.rect = craft_psd::Rect { top: 0, left: 0, bottom: 22000, right: 22000 };
        }
        let bytes = psd.to_bytes().unwrap_or_default();
        assert!(!bytes.is_empty());

        let path = std::env::temp_dir().join(format!("anicraft-psd-32bit-mask-{}.psd", std::process::id()));
        let wrote = std::fs::write(&path, &bytes);
        assert!(wrote.is_ok());

        let mut s = Session::new(anicraft_doc::Document::default());
        let before_layers = s.timeline().layers.len();
        let before_bitmaps = s.doc.bitmaps.len();
        let res = s.execute("file.import", &json!({"path": path.display().to_string()}));
        let _ = std::fs::remove_file(&path);

        assert!(matches!(res, Err(crate::EngineError::Format(ref m)) if m.contains("512 MiB decoded pixel budget")));
        assert_eq!(s.timeline().layers.len(), before_layers);
        assert_eq!(s.doc.bitmaps.len(), before_bitmaps);
    }

    #[test]
    fn import_to_stage_rejects_oversized_user_mask_before_decoding_and_leaves_stage_clean() {
        let mut b = PsdBuilder::new(4, 4);
        let mut layer = LayerSpec::new("SmallWithHugeMask", 0, 0, 2, 2, PixelData::Rgba8([255, 0, 0, 255].repeat(4)));
        layer.mask = Some(MaskSpec {
            rect: craft_psd::Rect { top: 0, left: 0, bottom: 2, right: 2 },
            data: vec![255; 4],
            default_color: 255,
            disabled: false,
        });
        b.push_layer(layer);
        b.composite(PixelData::Rgba8([0, 0, 0, 0].repeat(16)));
        let built = b.build();
        assert!(built.is_ok());
        let Ok(mut psd) = built else {
            return;
        };
        // Set the mask's stored rect to 25000x25000 (~596 MiB > 512 MiB) without changing the
        // 2x2 channel payload: layer.user_mask() is never reached because admit_user_mask rejects first.
        if let Some(rec) = psd.layers_mut().get_mut(0)
            && let MaskData::Mask(m) = &mut rec.mask
        {
            m.rect = craft_psd::Rect { top: 0, left: 0, bottom: 25000, right: 25000 };
        }
        let bytes = psd.to_bytes().unwrap_or_default();
        assert!(!bytes.is_empty());

        let path = std::env::temp_dir().join(format!("anicraft-psd-huge-mask-{}.psd", std::process::id()));
        let wrote = std::fs::write(&path, &bytes);
        assert!(wrote.is_ok());

        let mut s = Session::new(anicraft_doc::Document::default());
        let before_layers = s.timeline().layers.len();
        let before_bitmaps = s.doc.bitmaps.len();
        let res = s.execute("file.import", &json!({"path": path.display().to_string()}));
        let _ = std::fs::remove_file(&path);

        assert!(matches!(res, Err(crate::EngineError::Format(ref m)) if m.contains("512 MiB decoded pixel budget")));
        assert_eq!(s.timeline().layers.len(), before_layers);
        assert_eq!(s.doc.bitmaps.len(), before_bitmaps);
    }

    fn render_psd_pixel(bytes: &[u8]) -> [u8; 4] {
        use std::sync::atomic::{AtomicU64, Ordering};
        static SEQ: AtomicU64 = AtomicU64::new(0);
        let mut doc = anicraft_doc::Document::default();
        doc.stage.width = 4;
        doc.stage.height = 4;
        let path = std::env::temp_dir().join(format!(
            "anicraft-psd-render-{}-{}.psd",
            std::process::id(),
            SEQ.fetch_add(1, Ordering::Relaxed)
        ));
        let wrote = std::fs::write(&path, bytes);
        assert!(wrote.is_ok());

        let mut s = Session::new(doc);
        let res = s.execute("file.import", &json!({"path": path.display().to_string(), "x": 0.0, "y": 0.0}));
        let _ = std::fs::remove_file(&path);
        assert!(res.is_ok());

        let dl = anicraft_doc::evaluate(&s.doc, 0);
        let mut view = anicraft_render::View::stage(&s.doc, 1.0);
        view.background = None;
        let rendered = anicraft_render::render(&dl, &view);
        assert!(rendered.is_ok());
        let Ok((pm, _)) = rendered else {
            return [0; 4];
        };
        let rgba = pm.to_rgba8();
        [rgba[0], rgba[1], rgba[2], rgba[3]]
    }

    #[test]
    fn normal_group_opacity_fades_composited_children_as_one_unit() {
        let mut b = PsdBuilder::new(4, 4);
        b.begin_group(GroupSpec { name: "Group".into(), opacity: 128, blend_mode: super::BlendMode::Normal, visible: true, open: true });
        b.push_layer(LayerSpec::new("Red", 0, 0, 4, 4, PixelData::Rgba8([255, 0, 0, 255].repeat(16))));
        b.push_layer(LayerSpec::new("Blue", 0, 0, 4, 4, PixelData::Rgba8([0, 0, 255, 255].repeat(16))));
        assert!(b.end_group().is_ok());
        b.composite(PixelData::Rgba8([0, 0, 0, 0].repeat(16)));
        let bytes = b.to_bytes().unwrap_or_default();

        let [r, g, bl, a] = render_psd_pixel(&bytes);
        assert_eq!(r, 0, "lower red layer must not bleed through opaque blue layer");
        assert_eq!(g, 0);
        assert_eq!(bl, 255);
        assert!((126..=130).contains(&a), "expected ~50% alpha (128), got {a}");
    }

    #[test]
    fn full_opacity_and_child_opacity_groups_render_without_double_fading() {
        let mut full = PsdBuilder::new(4, 4);
        full.begin_group(GroupSpec { name: "Full".into(), opacity: 255, blend_mode: super::BlendMode::Normal, visible: true, open: true });
        full.push_layer(LayerSpec::new("Red", 0, 0, 4, 4, PixelData::Rgba8([255, 0, 0, 255].repeat(16))));
        full.push_layer(LayerSpec::new("Blue", 0, 0, 4, 4, PixelData::Rgba8([0, 0, 255, 255].repeat(16))));
        assert!(full.end_group().is_ok());
        full.composite(PixelData::Rgba8([0, 0, 0, 0].repeat(16)));
        assert_eq!(render_psd_pixel(&full.to_bytes().unwrap_or_default()), [0, 0, 255, 255]);

        let mut child_fade = PsdBuilder::new(4, 4);
        child_fade.begin_group(GroupSpec { name: "HalfGroup".into(), opacity: 128, blend_mode: super::BlendMode::Normal, visible: true, open: true });
        let mut green = LayerSpec::new("HalfGreen", 0, 0, 4, 4, PixelData::Rgba8([0, 255, 0, 255].repeat(16)));
        green.opacity = 128;
        child_fade.push_layer(green);
        assert!(child_fade.end_group().is_ok());
        child_fade.composite(PixelData::Rgba8([0, 0, 0, 0].repeat(16)));
        let [r, g, bl, a] = render_psd_pixel(&child_fade.to_bytes().unwrap_or_default());
        assert_eq!((r, bl), (0, 0));
        assert!(g >= 250, "expected green, got {g}");
        assert!((62..=66).contains(&a), "expected ~(128/255)^2 alpha (~64), got {a}");
    }

    #[test]
    fn nested_normal_groups_preserve_isolated_compositing_at_each_level() {
        let mut b = PsdBuilder::new(4, 4);
        b.begin_group(GroupSpec { name: "Outer".into(), opacity: 128, blend_mode: super::BlendMode::Normal, visible: true, open: true });
        b.begin_group(GroupSpec { name: "Inner".into(), opacity: 128, blend_mode: super::BlendMode::Normal, visible: true, open: true });
        b.push_layer(LayerSpec::new("Red", 0, 0, 4, 4, PixelData::Rgba8([255, 0, 0, 255].repeat(16))));
        b.push_layer(LayerSpec::new("Blue", 0, 0, 4, 4, PixelData::Rgba8([0, 0, 255, 255].repeat(16))));
        assert!(b.end_group().is_ok());
        assert!(b.end_group().is_ok());
        b.composite(PixelData::Rgba8([0, 0, 0, 0].repeat(16)));

        let [r, g, bl, a] = render_psd_pixel(&b.to_bytes().unwrap_or_default());
        assert_eq!(r, 0, "red must not bleed through inside nested isolated groups");
        assert_eq!(g, 0);
        assert_eq!(bl, 255);
        assert!((62..=66).contains(&a), "expected ~(128/255)^2 alpha (~64), got {a}");
    }

    #[test]
    fn pass_through_group_is_not_converted_to_isolated_normal_group() {
        let mut b = PsdBuilder::new(4, 4);
        b.begin_group(GroupSpec { name: "Pass".into(), opacity: 128, blend_mode: super::BlendMode::PassThrough, visible: true, open: true });
        b.push_layer(LayerSpec::new("Red", 0, 0, 4, 4, PixelData::Rgba8([255, 0, 0, 255].repeat(16))));
        b.push_layer(LayerSpec::new("Blue", 0, 0, 4, 4, PixelData::Rgba8([0, 0, 255, 255].repeat(16))));
        assert!(b.end_group().is_ok());
        b.composite(PixelData::Rgba8([0, 0, 0, 0].repeat(16)));

        let mut s = Session::new(anicraft_doc::Document::default());
        let res = super::import(&mut s, std::path::Path::new("pass.psd"), &b.to_bytes().unwrap_or_default());
        assert!(res.is_ok());
        if let Ok(psd) = res {
            assert_eq!(psd.layers.len(), 2);
            assert!(psd.layers.iter().all(|l| !matches!(l.element.kind, super::ElementKind::Group { .. })));
        }
    }

    #[test]
    fn normal_group_preserves_visibility_stacking_and_skips_empty_groups() {
        let mut b = PsdBuilder::new(4, 4);
        b.begin_group(GroupSpec { name: "Empty".into(), opacity: 128, blend_mode: super::BlendMode::Normal, visible: true, open: true });
        assert!(b.end_group().is_ok());
        b.begin_group(GroupSpec { name: "Visible".into(), opacity: 128, blend_mode: super::BlendMode::Normal, visible: true, open: true });
        b.push_layer(LayerSpec::new("Blue", 0, 0, 4, 4, PixelData::Rgba8([0, 0, 255, 255].repeat(16))));
        let mut hidden_red = LayerSpec::new("HiddenRed", 0, 0, 4, 4, PixelData::Rgba8([255, 0, 0, 255].repeat(16)));
        hidden_red.visible = false;
        b.push_layer(hidden_red);
        assert!(b.end_group().is_ok());
        b.composite(PixelData::Rgba8([0, 0, 0, 0].repeat(16)));

        let bytes = b.to_bytes().unwrap_or_default();
        let mut s = Session::new(anicraft_doc::Document::default());
        let res = super::import(&mut s, std::path::Path::new("vis.psd"), &bytes);
        assert!(res.is_ok());
        if let Ok(psd) = res {
            assert_eq!(psd.layers.len(), 1, "empty group must not emit a layer");
        }
        let [r, _, bl, a] = render_psd_pixel(&bytes);
        assert_eq!(r, 0, "hidden top red layer must remain hidden");
        assert_eq!(bl, 255);
        assert!((126..=130).contains(&a));
    }

    #[test]
    fn import_single_hidden_and_visible_psd_layer_onto_active_layer_preserves_visibility() {
        let mut doc = anicraft_doc::Document::default();
        doc.stage.width = 4;
        doc.stage.height = 4;
        let mut s = Session::new(doc);
        // Pre-existing visible green artwork on the active layer.
        let existing_id = anicraft_doc::ElementId(s.doc.alloc_id());
        let existing = std::sync::Arc::new(anicraft_doc::Element {
            id: existing_id,
            name: "ExistingGreen".into(),
            transform: anicraft_geom::Affine::IDENTITY,
            color: anicraft_doc::ColorEffect::default(),
            kind: anicraft_doc::ElementKind::Shape(anicraft_doc::Shape {
                path: std::sync::Arc::new(anicraft_geom::Path::rect(0.0, 0.0, 4.0, 4.0)),
                fill: Some(anicraft_doc::Paint::Solid(anicraft_doc::Rgba::new(0.0, 1.0, 0.0, 1.0))),
                stroke: None,
                fill_rule: anicraft_geom::FillRule::NonZero,
                merge: false,
                warp: None,
                primitive: None,
            }),
        });
        assert!(s.editable_keyframe().is_ok());
        if let Ok(kf) = s.editable_keyframe() {
            kf.elements.push(existing);
        }

        let make_single = |visible: bool| {
            let mut b = PsdBuilder::new(4, 4);
            let mut layer = LayerSpec::new("RedLayer", 0, 0, 4, 4, PixelData::Rgba8([255, 0, 0, 255].repeat(16)));
            layer.visible = visible;
            b.push_layer(layer);
            b.composite(PixelData::Rgba8([0, 0, 0, 0].repeat(16)));
            b.to_bytes().unwrap_or_default()
        };

        let hidden_path = std::env::temp_dir().join(format!("anicraft-psd-active-hidden-{}.psd", std::process::id()));
        assert!(std::fs::write(&hidden_path, make_single(false)).is_ok());
        let res = s.execute("file.import", &json!({"path": hidden_path.display().to_string(), "x": 0.0, "y": 0.0, "layer": "active"}));
        let _ = std::fs::remove_file(&hidden_path);
        assert!(res.is_ok());
        assert!(s.timeline().layers.iter().all(|l| l.visible), "active layer must stay visible");

        let dl = anicraft_doc::evaluate(&s.doc, 0);
        let mut view = anicraft_render::View::stage(&s.doc, 1.0);
        view.background = None;
        let rendered = anicraft_render::render(&dl, &view);
        assert!(rendered.is_ok());
        if let Ok((pm, _)) = rendered {
            let rgba = pm.to_rgba8();
            assert_eq!([rgba[0], rgba[1], rgba[2], rgba[3]], [0, 255, 0, 255], "hidden PSD layer must stay hidden while existing green artwork stays visible");
        }

        // Importing a visible single-layer PSD onto the active layer draws it normally.
        let visible_path = std::env::temp_dir().join(format!("anicraft-psd-active-visible-{}.psd", std::process::id()));
        assert!(std::fs::write(&visible_path, make_single(true)).is_ok());
        let res2 = s.execute("file.import", &json!({"path": visible_path.display().to_string(), "x": 0.0, "y": 0.0, "layer": "active"}));
        let _ = std::fs::remove_file(&visible_path);
        assert!(res2.is_ok());

        let dl2 = anicraft_doc::evaluate(&s.doc, 0);
        let rendered2 = anicraft_render::render(&dl2, &view);
        assert!(rendered2.is_ok());
        if let Ok((pm2, _)) = rendered2 {
            let rgba2 = pm2.to_rgba8();
            assert_eq!([rgba2[0], rgba2[1], rgba2[2], rgba2[3]], [255, 0, 0, 255], "visible PSD layer on active layer must render");
        }
    }

    fn render_psd_bytes(bytes: &[u8]) -> Vec<u8> {
        use std::sync::atomic::{AtomicU64, Ordering};
        static SEQ: AtomicU64 = AtomicU64::new(0);
        let mut doc = anicraft_doc::Document::default();
        doc.stage.width = 4;
        doc.stage.height = 4;
        let path = std::env::temp_dir().join(format!(
            "anicraft-psd-mask-pos-{}-{}.psd",
            std::process::id(),
            SEQ.fetch_add(1, Ordering::Relaxed)
        ));
        assert!(std::fs::write(&path, bytes).is_ok());
        let mut s = Session::new(doc);
        let res = s.execute("file.import", &json!({"path": path.display().to_string(), "x": 0.0, "y": 0.0}));
        let _ = std::fs::remove_file(&path);
        assert!(res.is_ok());

        let dl = anicraft_doc::evaluate(&s.doc, 0);
        let mut view = anicraft_render::View::stage(&s.doc, 1.0);
        view.background = None;
        let rendered = anicraft_render::render(&dl, &view);
        assert!(rendered.is_ok());
        rendered.map(|(pm, _)| pm.to_rgba8()).unwrap_or_default()
    }

    #[test]
    fn relative_and_absolute_user_masks_apply_in_document_coordinates() {
        let pixel = |rgba: &[u8], x: usize, y: usize| -> [u8; 4] {
            let i = (y * 4 + x) * 4;
            [rgba[i], rgba[i + 1], rgba[i + 2], rgba[i + 3]]
        };

        // Layer at (2, 1), 2x1 opaque red, with a 1x1 white relative mask at (0, 0) and black default (0).
        let mut rel = PsdBuilder::new(4, 4);
        let mut rel_layer = LayerSpec::new("Rel", 2, 1, 2, 1, PixelData::Rgba8([255, 0, 0, 255].repeat(2)));
        rel_layer.mask = Some(MaskSpec {
            rect: craft_psd::Rect { top: 0, left: 0, bottom: 1, right: 1 },
            data: vec![255],
            default_color: 0,
            disabled: false,
        });
        rel.push_layer(rel_layer);
        rel.composite(PixelData::Rgba8([0, 0, 0, 0].repeat(16)));
        let built_rel = rel.build();
        assert!(built_rel.is_ok());
        let Ok(mut psd_rel) = built_rel else {
            return;
        };
        if let Some(rec) = psd_rel.layers_mut().get_mut(0)
            && let MaskData::Mask(m) = &mut rec.mask
        {
            m.flags |= super::LayerMask::FLAG_RELATIVE;
        }
        let rgba_rel = render_psd_bytes(&psd_rel.to_bytes().unwrap_or_default());
        assert_eq!(pixel(&rgba_rel, 2, 1), [255, 0, 0, 255], "relative mask at (0,0) must reveal layer origin (2,1)");
        assert_eq!(pixel(&rgba_rel, 3, 1), [0, 0, 0, 0], "pixel outside relative mask must use black default");

        // Equivalent absolute mask at (2, 1) without FLAG_RELATIVE must not be offset again.
        let mut abs = PsdBuilder::new(4, 4);
        let mut abs_layer = LayerSpec::new("Abs", 2, 1, 2, 1, PixelData::Rgba8([255, 0, 0, 255].repeat(2)));
        abs_layer.mask = Some(MaskSpec {
            rect: craft_psd::Rect { top: 1, left: 2, bottom: 2, right: 3 },
            data: vec![255],
            default_color: 0,
            disabled: false,
        });
        abs.push_layer(abs_layer);
        abs.composite(PixelData::Rgba8([0, 0, 0, 0].repeat(16)));
        let rgba_abs = render_psd_bytes(&abs.to_bytes().unwrap_or_default());
        assert_eq!(pixel(&rgba_abs, 2, 1), [255, 0, 0, 255], "absolute mask at (2,1) must reveal (2,1)");
        assert_eq!(pixel(&rgba_abs, 3, 1), [0, 0, 0, 0], "pixel outside absolute mask must use black default");

        // When CHANNEL_REAL_USER_MASK (-3) is present, user_mask_is_relative must read real.flags.
        if let Some(rec) = psd_rel.layers_mut().get_mut(0) {
            rec.channels.push(craft_psd::ChannelData::new(super::CHANNEL_REAL_USER_MASK, Some(craft_psd::Compression::Raw), vec![255]));
            if let MaskData::Mask(m) = &mut rec.mask {
                m.flags = super::LayerMask::FLAG_RELATIVE;
                m.real = Some(craft_psd::RealMask {
                    flags: 0,
                    background: 0,
                    rect: craft_psd::Rect { top: 1, left: 2, bottom: 2, right: 3 },
                });
            }
            assert!(!super::user_mask_is_relative(rec), "real mask flags must take precedence when -3 is present");
        }
    }

    #[test]
    fn clipped_psd_layer_clips_to_base_layer_transparency_and_reports_orphans() {
        let pixel = |rgba: &[u8], x: usize, y: usize| -> [u8; 4] {
            let i = (y * 4 + x) * 4;
            [rgba[i], rgba[i + 1], rgba[i + 2], rgba[i + 3]]
        };

        // Base layer: 4x4, opaque green only in column x == 0, transparent elsewhere.
        let mut base_pixels = Vec::with_capacity(16 * 4);
        for _y in 0..4 {
            for x in 0..4 {
                if x == 0 {
                    base_pixels.extend_from_slice(&[0, 255, 0, 255]);
                } else {
                    base_pixels.extend_from_slice(&[0, 0, 0, 0]);
                }
            }
        }
        let mut b = PsdBuilder::new(4, 4);
        b.push_layer(LayerSpec::new("Base", 0, 0, 4, 4, PixelData::Rgba8(base_pixels)));
        let mut clipped = LayerSpec::new("ClippedRed", 0, 0, 4, 4, PixelData::Rgba8([255, 0, 0, 255].repeat(16)));
        clipped.clipping = true;
        b.push_layer(clipped);
        b.composite(PixelData::Rgba8([0, 0, 0, 0].repeat(16)));
        let rgba = render_psd_bytes(&b.to_bytes().unwrap_or_default());
        assert_eq!(pixel(&rgba, 0, 1), [255, 0, 0, 255], "clipped red must appear over opaque base column");
        assert_eq!(pixel(&rgba, 1, 1), [0, 0, 0, 0], "clipped red must stay hidden outside base opaque area");
        assert_eq!(pixel(&rgba, 3, 3), [0, 0, 0, 0], "clipped red must stay hidden at (3,3)");

        // Orphaned clipped layer with no base layer below it must be skipped and reported.
        let mut orphan = PsdBuilder::new(4, 4);
        orphan.push_layer(LayerSpec::new("VisibleBase", 0, 0, 2, 2, PixelData::Rgba8([0, 255, 0, 255].repeat(4))));
        orphan.begin_group(GroupSpec::new("G"));
        let mut orphan_clipped = LayerSpec::new("Orphan", 0, 0, 4, 4, PixelData::Rgba8([255, 0, 0, 255].repeat(16)));
        orphan_clipped.clipping = true;
        orphan.push_layer(orphan_clipped);
        assert!(orphan.end_group().is_ok());
        orphan.composite(PixelData::Rgba8([0, 0, 0, 0].repeat(16)));
        let bytes = orphan.to_bytes().unwrap_or_default();
        let path = std::env::temp_dir().join(format!("anicraft-psd-orphan-clip-{}.psd", std::process::id()));
        assert!(std::fs::write(&path, &bytes).is_ok());
        let mut s = Session::new(anicraft_doc::Document::default());
        let res = s.execute("file.import", &json!({"path": path.display().to_string()}));
        let _ = std::fs::remove_file(&path);
        assert!(res.is_ok());
        if let Ok(v) = res {
            assert_eq!(v["elements"], 1);
            assert_eq!(v["skipped"]["layer"], 1);
            assert_eq!(v["report"], "1 layer could not be imported.");
        }
    }

    #[test]
    fn clipped_psd_multiple_layers_partial_alpha_and_group_isolation() {
        let pixel = |rgba: &[u8], x: usize, y: usize| -> [u8; 4] {
            let i = (y * 4 + x) * 4;
            [rgba[i], rgba[i + 1], rgba[i + 2], rgba[i + 3]]
        };

        // Base at (0, 0) 2x1: pixel (0,0) has alpha 128, pixel (1,0) is transparent.
        // Two consecutive clipped layers above Base: green then red (both opaque).
        let mut b = PsdBuilder::new(4, 4);
        b.push_layer(LayerSpec::new("Base", 0, 0, 2, 1, PixelData::Rgba8(vec![0, 0, 255, 128, 0, 0, 0, 0])));
        let mut c1 = LayerSpec::new("ClippedGreen", 0, 0, 4, 4, PixelData::Rgba8([0, 255, 0, 255].repeat(16)));
        c1.clipping = true;
        b.push_layer(c1);
        let mut c2 = LayerSpec::new("ClippedRed", 0, 0, 4, 4, PixelData::Rgba8([255, 0, 0, 255].repeat(16)));
        c2.clipping = true;
        b.push_layer(c2);
        b.composite(PixelData::Rgba8([0, 0, 0, 0].repeat(16)));

        let rgba = render_psd_bytes(&b.to_bytes().unwrap_or_default());
        // Base (0,0,255,128) is covered by opaque ClippedGreen then opaque ClippedRed inside the
        // clipping stack; Base's 128 alpha is applied once to the combined result -> [255, 0, 0, 128].
        assert_eq!(pixel(&rgba, 0, 0), [255, 0, 0, 128], "opaque top clipped red must cover lower layers at base alpha 128");
        assert_eq!(pixel(&rgba, 1, 0), [0, 0, 0, 0], "both clipped layers must be hidden where Base is transparent");
        assert_eq!(pixel(&rgba, 2, 2), [0, 0, 0, 0], "both clipped layers must be hidden outside Base rect");

        // Group boundary isolation: a clipped layer inside a group must NOT clip to a Base outside it.
        let mut iso = PsdBuilder::new(4, 4);
        iso.push_layer(LayerSpec::new("OutsideBase", 0, 0, 4, 4, PixelData::Rgba8([0, 0, 255, 255].repeat(16))));
        iso.begin_group(GroupSpec::new("IsolatedGroup"));
        let mut inner_clipped = LayerSpec::new("InnerClipped", 0, 0, 4, 4, PixelData::Rgba8([255, 0, 0, 255].repeat(16)));
        inner_clipped.clipping = true;
        iso.push_layer(inner_clipped);
        assert!(iso.end_group().is_ok());
        iso.composite(PixelData::Rgba8([0, 0, 0, 0].repeat(16)));

        let iso_rgba = render_psd_bytes(&iso.to_bytes().unwrap_or_default());
        assert_eq!(pixel(&iso_rgba, 0, 0), [0, 0, 255, 255], "clipped layer inside group must not leak to outside base");
    }

    #[test]
    fn clipped_psd_respects_offsets_base_opacity_and_base_visibility() {
        let pixel = |rgba: &[u8], x: usize, y: usize| -> [u8; 4] {
            let i = (y * 4 + x) * 4;
            [rgba[i], rgba[i + 1], rgba[i + 2], rgba[i + 3]]
        };

        // Base at (1, 1) 2x2 with opacity 128; Clipped at (0, 0) 4x4 opaque red.
        let mut b = PsdBuilder::new(4, 4);
        let mut base = LayerSpec::new("OffsetBase", 1, 1, 2, 2, PixelData::Rgba8([0, 0, 255, 255].repeat(4)));
        base.opacity = 128;
        b.push_layer(base);
        let mut clipped = LayerSpec::new("FullClipped", 0, 0, 4, 4, PixelData::Rgba8([255, 0, 0, 255].repeat(16)));
        clipped.clipping = true;
        b.push_layer(clipped);
        b.composite(PixelData::Rgba8([0, 0, 0, 0].repeat(16)));

        let rgba = render_psd_bytes(&b.to_bytes().unwrap_or_default());
        assert_eq!(pixel(&rgba, 0, 0), [0, 0, 0, 0], "clipped pixel outside offset base must be hidden");
        // FullClipped (opaque red) covers OffsetBase (blue, opacity 128) inside the clipping stack,
        // and OffsetBase's 128 opacity is applied once to the combined result -> [255, 0, 0, 128].
        assert_eq!(pixel(&rgba, 1, 1), [255, 0, 0, 128], "opaque clipped red over 128-opacity base must render pure red at alpha 128");

        // Hidden base layer must also hide its clipped layer.
        let mut hidden = PsdBuilder::new(4, 4);
        let mut hidden_base = LayerSpec::new("HiddenBase", 1, 1, 2, 2, PixelData::Rgba8([0, 0, 255, 255].repeat(4)));
        hidden_base.visible = false;
        hidden.push_layer(hidden_base);
        let mut hidden_clipped = LayerSpec::new("ClippedOverHidden", 0, 0, 4, 4, PixelData::Rgba8([255, 0, 0, 255].repeat(16)));
        hidden_clipped.clipping = true;
        hidden.push_layer(hidden_clipped);
        hidden.composite(PixelData::Rgba8([0, 0, 0, 0].repeat(16)));

        let hidden_rgba = render_psd_bytes(&hidden.to_bytes().unwrap_or_default());
        assert_eq!(pixel(&hidden_rgba, 1, 1), [0, 0, 0, 0], "hidden base must hide clipped layer");
    }

    #[test]
    fn clipped_psd_partially_transparent_stack_matches_exact_rgba() {
        let pixel = |rgba: &[u8], x: usize, y: usize| -> [u8; 4] {
            let i = (y * 4 + x) * 4;
            [rgba[i], rgba[i + 1], rgba[i + 2], rgba[i + 3]]
        };

        // Base (0,0) = [0,0,255,128], transparent at (1,0).
        // Lower clipped = [0,255,0,128] (opacity 255), upper clipped = [255,0,0,128] (opacity 128).
        // Straight-alpha src-over inside base silhouette:
        //   after lower green (sa = 128/255): (0, 128, 127)
        //   after upper red (sa = (128/255)^2 ≈ 0.25196): (64, 96, 95), output alpha = 128.
        let mut b = PsdBuilder::new(4, 4);
        b.push_layer(LayerSpec::new("Base", 0, 0, 2, 1, PixelData::Rgba8(vec![0, 0, 255, 128, 0, 0, 0, 0])));
        let mut c1 = LayerSpec::new("ClippedGreen", 0, 0, 4, 4, PixelData::Rgba8([0, 255, 0, 128].repeat(16)));
        c1.clipping = true;
        b.push_layer(c1);
        let mut c2 = LayerSpec::new("ClippedRed", 0, 0, 4, 4, PixelData::Rgba8([255, 0, 0, 128].repeat(16)));
        c2.opacity = 128;
        c2.clipping = true;
        b.push_layer(c2);
        b.composite(PixelData::Rgba8([0, 0, 0, 0].repeat(16)));

        let rgba = render_psd_bytes(&b.to_bytes().unwrap_or_default());
        assert_eq!(pixel(&rgba, 0, 0), [64, 96, 95, 128]);
        assert_eq!(pixel(&rgba, 1, 0), [0, 0, 0, 0]);
    }

    #[test]
    fn clipped_psd_horizontal_non_overlap_partial_and_contained_layers() {
        let pixel = |rgba: &[u8], x: usize, y: usize| -> [u8; 4] {
            let i = (y * 4 + x) * 4;
            [rgba[i], rgba[i + 1], rgba[i + 2], rgba[i + 3]]
        };

        // Base at (1, 0) 2x2 opaque blue; clipped layers:
        // - Disjoint left at (0, 0) 1x2 opaque yellow (no horizontal overlap)
        // - Partial overlap at (2, 0) 2x2 opaque red (overlaps x=2 only)
        // - Contained at (1, 1) 1x1 opaque green (fully inside base)
        let mut b = PsdBuilder::new(4, 4);
        b.push_layer(LayerSpec::new("Base", 1, 0, 2, 2, PixelData::Rgba8([0, 0, 255, 255].repeat(4))));
        let mut disjoint = LayerSpec::new("Disjoint", 0, 0, 1, 2, PixelData::Rgba8([255, 255, 0, 255].repeat(2)));
        disjoint.clipping = true;
        b.push_layer(disjoint);
        let mut partial = LayerSpec::new("Partial", 2, 0, 2, 2, PixelData::Rgba8([255, 0, 0, 255].repeat(4)));
        partial.clipping = true;
        b.push_layer(partial);
        let mut contained = LayerSpec::new("Contained", 1, 1, 1, 1, PixelData::Rgba8(vec![0, 255, 0, 255]));
        contained.clipping = true;
        b.push_layer(contained);
        b.composite(PixelData::Rgba8([0, 0, 0, 0].repeat(16)));

        let rgba = render_psd_bytes(&b.to_bytes().unwrap_or_default());
        assert_eq!(pixel(&rgba, 0, 0), [0, 0, 0, 0], "disjoint clipped layer must not appear");
        assert_eq!(pixel(&rgba, 1, 0), [0, 0, 255, 255], "uncovered base pixel stays blue");
        assert_eq!(pixel(&rgba, 2, 0), [255, 0, 0, 255], "partially overlapping clipped red covers (2,0)");
        assert_eq!(pixel(&rgba, 3, 0), [0, 0, 0, 0], "clipped red outside base rect stays hidden");
        assert_eq!(pixel(&rgba, 1, 1), [0, 255, 0, 255], "contained clipped green covers (1,1)");
    }

    #[test]
    fn clipped_psd_reports_flattened_stack_and_hidden_clipped_layers() {
        // Ordinary non-clipped layers produce an empty file.import report.
        let mut ordinary = PsdBuilder::new(4, 4);
        ordinary.push_layer(LayerSpec::new("LayerA", 0, 0, 2, 2, PixelData::Rgba8([255, 0, 0, 255].repeat(4))));
        ordinary.push_layer(LayerSpec::new("LayerB", 1, 1, 2, 2, PixelData::Rgba8([0, 255, 0, 255].repeat(4))));
        ordinary.composite(PixelData::Rgba8([0, 0, 0, 0].repeat(16)));
        let ordinary_path = std::env::temp_dir().join(format!("anicraft-psd-ordinary-{}.psd", std::process::id()));
        assert!(std::fs::write(&ordinary_path, ordinary.to_bytes().unwrap_or_default()).is_ok());
        let mut s_ord = Session::new(anicraft_doc::Document::default());
        let res_ord = s_ord.execute("file.import", &json!({"path": ordinary_path.display().to_string(), "x": 0.0, "y": 0.0}));
        let _ = std::fs::remove_file(&ordinary_path);
        assert!(res_ord.is_ok());
        if let Ok(v) = res_ord {
            assert_eq!(v["report"], "", "ordinary layers should not report notes: {v}");
        }

        // Named base + two visible clipped layers + hidden clipped layer + ordinary sibling
        // tested end-to-end through file.import.
        let mut b = PsdBuilder::new(4, 4);
        b.push_layer(LayerSpec::new("Body", 0, 0, 2, 2, PixelData::Rgba8([0, 0, 255, 255].repeat(4))));
        let mut clip1 = LayerSpec::new("Stripes", 0, 0, 2, 2, PixelData::Rgba8([255, 0, 0, 255].repeat(4)));
        clip1.clipping = true;
        b.push_layer(clip1);
        let mut clip2 = LayerSpec::new("Highlight", 0, 0, 2, 2, PixelData::Rgba8([255, 255, 255, 128].repeat(4)));
        clip2.clipping = true;
        b.push_layer(clip2);
        let mut hid_clip = LayerSpec::new("HiddenShade", 0, 0, 2, 2, PixelData::Rgba8([0, 255, 0, 255].repeat(4)));
        hid_clip.clipping = true;
        hid_clip.visible = false;
        b.push_layer(hid_clip);
        b.push_layer(LayerSpec::new("TopSibling", 2, 2, 1, 1, PixelData::Rgba8(vec![255, 255, 0, 255])));
        b.composite(PixelData::Rgba8([0, 0, 0, 0].repeat(16)));

        let clipped_path = std::env::temp_dir().join(format!("anicraft-psd-clipped-report-{}.psd", std::process::id()));
        assert!(std::fs::write(&clipped_path, b.to_bytes().unwrap_or_default()).is_ok());
        let mut s = Session::new(anicraft_doc::Document::default());
        let res = s.execute("file.import", &json!({"path": clipped_path.display().to_string(), "x": 0.0, "y": 0.0}));
        let _ = std::fs::remove_file(&clipped_path);
        assert!(res.is_ok());
        if let Ok(v) = res {
            let names: Vec<&str> = s.timeline().layers.iter().map(|l| l.name.as_str()).collect();
            assert!(names.contains(&"Body"), "flattened base layer should be in timeline: {names:?}");
            assert!(names.contains(&"TopSibling"), "ordinary sibling should be in timeline: {names:?}");
            assert!(!names.contains(&"Stripes"), "clipped child should not be an independent timeline layer: {names:?}");
            assert!(!names.contains(&"Highlight"), "clipped child should not be an independent timeline layer: {names:?}");
            assert!(!names.contains(&"HiddenShade"), "hidden clipped child should not be in timeline: {names:?}");

            let report = v["report"].as_str().unwrap_or("");
            assert!(report.contains("\"Body\""), "report should identify base stack: {report}");
            assert!(report.contains("flattened into one bitmap"), "report should state one-bitmap flattening: {report}");
            assert!(report.contains("not independently editable"), "report should disclose loss of editability: {report}");
            assert!(report.contains("\"Stripes\""), "report should name first clipped child: {report}");
            assert!(report.contains("\"Highlight\""), "report should name second clipped child: {report}");
            assert!(report.contains("Hidden clipped layer \"HiddenShade\" was omitted"), "report should disclose omitted hidden clipped artwork: {report}");
            assert!(!report.contains("TopSibling"), "ordinary sibling should not be reported: {report}");
        }
    }

    #[test]
    fn disabled_user_mask_is_ignored_while_enabled_mask_applies() {
        let pixel = |rgba: &[u8], x: usize, y: usize| -> [u8; 4] {
            let i = (y * 4 + x) * 4;
            [rgba[i], rgba[i + 1], rgba[i + 2], rgba[i + 3]]
        };

        // Disabled standard user mask (-2) must not hide pixels.
        let mut dis = PsdBuilder::new(4, 4);
        let mut dis_layer = LayerSpec::new("DisabledMask", 0, 0, 2, 2, PixelData::Rgba8([255, 0, 0, 255].repeat(4)));
        dis_layer.mask = Some(MaskSpec {
            rect: craft_psd::Rect { top: 0, left: 0, bottom: 2, right: 2 },
            data: vec![0; 4],
            default_color: 0,
            disabled: true,
        });
        dis.push_layer(dis_layer);
        dis.composite(PixelData::Rgba8([0, 0, 0, 0].repeat(16)));
        let rgba_dis = render_psd_bytes(&dis.to_bytes().unwrap_or_default());
        assert_eq!(pixel(&rgba_dis, 0, 0), [255, 0, 0, 255], "disabled standard user mask must be ignored");

        // Enabled user mask with identical black data hides the layer.
        let mut en = PsdBuilder::new(4, 4);
        let mut en_layer = LayerSpec::new("EnabledMask", 0, 0, 2, 2, PixelData::Rgba8([255, 0, 0, 255].repeat(4)));
        en_layer.mask = Some(MaskSpec {
            rect: craft_psd::Rect { top: 0, left: 0, bottom: 2, right: 2 },
            data: vec![0; 4],
            default_color: 0,
            disabled: false,
        });
        en.push_layer(en_layer);
        en.composite(PixelData::Rgba8([0, 0, 0, 0].repeat(16)));
        let rgba_en = render_psd_bytes(&en.to_bytes().unwrap_or_default());
        assert_eq!(pixel(&rgba_en, 0, 0), [0, 0, 0, 0], "enabled black user mask must hide pixels");

        // Real user mask (-3) disabled flag also disables the mask.
        let mut real_dis = PsdBuilder::new(4, 4);
        let mut real_layer = LayerSpec::new("DisabledReal", 0, 0, 2, 2, PixelData::Rgba8([0, 255, 0, 255].repeat(4)));
        real_layer.mask = Some(MaskSpec {
            rect: craft_psd::Rect { top: 0, left: 0, bottom: 2, right: 2 },
            data: vec![0; 4],
            default_color: 0,
            disabled: false,
        });
        real_dis.push_layer(real_layer);
        real_dis.composite(PixelData::Rgba8([0, 0, 0, 0].repeat(16)));
        let built = real_dis.build();
        assert!(built.is_ok());
        if let Ok(mut psd_real) = built {
            if let Some(rec) = psd_real.layers_mut().get_mut(0) {
                for ch in &mut rec.channels {
                    if ch.id == super::CHANNEL_USER_MASK {
                        ch.id = super::CHANNEL_REAL_USER_MASK;
                    }
                }
                if let MaskData::Mask(m) = &mut rec.mask {
                    m.real = Some(craft_psd::RealMask {
                        flags: super::LayerMask::FLAG_DISABLED,
                        background: 0,
                        rect: craft_psd::Rect { top: 0, left: 0, bottom: 2, right: 2 },
                    });
                }
            }
            let rgba_real = render_psd_bytes(&psd_real.to_bytes().unwrap_or_default());
            assert_eq!(pixel(&rgba_real, 0, 0), [0, 255, 0, 255], "disabled real user mask (-3) must be ignored");
        }
    }

    #[test]
    fn corrupt_user_mask_skips_layer_and_reports_diagnostic() {
        let mut b = PsdBuilder::new(4, 4);
        b.push_layer(LayerSpec::new("Good", 0, 0, 2, 2, PixelData::Rgba8([0, 255, 0, 255].repeat(4))));
        let mut bad = LayerSpec::new("CorruptMaskLayer", 0, 0, 2, 2, PixelData::Rgba8([255, 0, 0, 255].repeat(4)));
        bad.mask = Some(MaskSpec {
            rect: craft_psd::Rect { top: 0, left: 0, bottom: 2, right: 2 },
            data: vec![255; 4],
            default_color: 0,
            disabled: false,
        });
        b.push_layer(bad);
        b.composite(PixelData::Rgba8([0, 0, 0, 0].repeat(16)));

        let built = b.build();
        assert!(built.is_ok());
        let Ok(mut psd) = built else {
            return;
        };
        if let Some(rec) = psd.layers_mut().get_mut(1) {
            for ch in &mut rec.channels {
                if ch.id == super::CHANNEL_USER_MASK {
                    ch.compression = Some(craft_psd::Compression::Rle);
                    ch.data = vec![0xFF];
                }
            }
        }

        let bytes = psd.to_bytes().unwrap_or_default();
        let mut s = Session::new(anicraft_doc::Document::default());
        let res = super::import(&mut s, std::path::Path::new("corrupt_mask.psd"), &bytes);
        assert!(res.is_ok());
        if let Ok(imp) = res {
            assert_eq!(imp.layers.len(), 1);
            assert_eq!(imp.layers[0].name, "Good");
            assert_eq!(imp.skipped, 1);
            let summary = imp.report_summary();
            assert!(summary.contains("1 layer could not be imported."), "unexpected summary: {summary}");
            assert!(summary.contains("CorruptMaskLayer"), "summary should name skipped layer: {summary}");
        }
    }

    #[test]
    fn non_normal_group_blend_mode_reports_unsupported_diagnostic() {
        let mut b = PsdBuilder::new(4, 4);
        b.begin_group(GroupSpec {
            name: "MultiplyGroup".into(),
            opacity: 128,
            blend_mode: super::BlendMode::Multiply,
            visible: true,
            open: true,
        });
        b.push_layer(LayerSpec::new("Child", 0, 0, 2, 2, PixelData::Rgba8([255, 0, 0, 255].repeat(4))));
        assert!(b.end_group().is_ok());
        b.begin_group(GroupSpec {
            name: "NormalGroup".into(),
            opacity: 128,
            blend_mode: super::BlendMode::Normal,
            visible: true,
            open: true,
        });
        b.push_layer(LayerSpec::new("NormalChild", 2, 2, 2, 2, PixelData::Rgba8([0, 255, 0, 255].repeat(4))));
        assert!(b.end_group().is_ok());
        b.composite(PixelData::Rgba8([0, 0, 0, 0].repeat(16)));

        let bytes = b.to_bytes().unwrap_or_default();
        let mut s = Session::new(anicraft_doc::Document::default());
        let res = super::import(&mut s, std::path::Path::new("group_blend.psd"), &bytes);
        assert!(res.is_ok());
        if let Ok(imp) = res {
            assert_eq!(imp.layers.len(), 2);
            let summary = imp.report_summary();
            assert!(summary.contains("MultiplyGroup"), "summary should name non-Normal group: {summary}");
            assert!(summary.contains("Multiply"), "summary should mention unsupported blend mode: {summary}");
            assert!(!summary.contains("NormalGroup"), "Normal group should not be reported: {summary}");
        }
    }

    #[test]
    fn single_layer_psd_uses_psd_layer_name_with_filename_fallback() {
        let mut b = PsdBuilder::new(4, 4);
        b.push_layer(LayerSpec::new("HeroArt", 0, 0, 2, 2, PixelData::Rgba8([255, 0, 0, 255].repeat(4))));
        b.composite(PixelData::Rgba8([0, 0, 0, 0].repeat(16)));
        let named_bytes = b.to_bytes().unwrap_or_default();

        let named_path = std::env::temp_dir().join(format!("ignored_filename_{}.psd", std::process::id()));
        assert!(std::fs::write(&named_path, &named_bytes).is_ok());
        let mut s = Session::new(anicraft_doc::Document::default());
        let res = s.execute("file.import", &json!({"path": named_path.display().to_string(), "x": 0.0, "y": 0.0}));
        let _ = std::fs::remove_file(&named_path);
        assert!(res.is_ok());
        assert!(s.timeline().layers.iter().any(|l| l.name == "HeroArt"), "single-layer PSD should keep its PSD layer name");

        // Flattened PSD (no layer records) falls back to the filename stem.
        let mut flat = PsdBuilder::new(4, 4);
        flat.composite(PixelData::Rgba8([0, 255, 0, 255].repeat(16)));
        let flat_bytes = flat.to_bytes().unwrap_or_default();
        let flat_stem = format!("flat_canvas_{}", std::process::id());
        let flat_path = std::env::temp_dir().join(format!("{flat_stem}.psd"));
        assert!(std::fs::write(&flat_path, &flat_bytes).is_ok());
        let mut s_flat = Session::new(anicraft_doc::Document::default());
        let res_flat = s_flat.execute("file.import", &json!({"path": flat_path.display().to_string(), "x": 0.0, "y": 0.0}));
        let _ = std::fs::remove_file(&flat_path);
        assert!(res_flat.is_ok());
        assert!(s_flat.timeline().layers.iter().any(|l| l.name == flat_stem), "flattened PSD should fall back to filename stem");
    }

    fn attach_group_user_mask(psd: &mut craft_psd::PsdFile, group_name: &str, disabled: bool) {
        let mut donor = PsdBuilder::new(4, 4);
        let mut donor_layer = LayerSpec::new("Donor", 0, 0, 2, 2, PixelData::Rgba8([0, 0, 0, 255].repeat(4)));
        donor_layer.mask = Some(MaskSpec {
            rect: craft_psd::Rect { top: 0, left: 0, bottom: 2, right: 2 },
            data: vec![0; 4],
            default_color: 0,
            disabled,
        });
        donor.push_layer(donor_layer);
        donor.composite(PixelData::Rgba8([0, 0, 0, 0].repeat(16)));
        let Ok(mut donor_psd) = donor.build() else {
            return;
        };
        let Some(donor_rec) = donor_psd.layers_mut().pop() else {
            return;
        };
        let mask_ch = donor_rec.channels.into_iter().find(|c| c.id == super::CHANNEL_USER_MASK);
        if let Some(group_rec) = psd.layers_mut().iter_mut().find(|r| r.name() == group_name) {
            group_rec.mask = donor_rec.mask;
            if let Some(ch) = mask_ch {
                group_rec.channels.push(ch);
            }
        }
    }

    #[test]
    fn group_with_enabled_raster_mask_reports_omitted_note_and_imports_child() {
        let mut b = PsdBuilder::new(4, 4);
        b.begin_group(GroupSpec {
            name: "MaskedGroup".into(),
            opacity: 255,
            blend_mode: super::BlendMode::Normal,
            visible: true,
            open: true,
        });
        b.push_layer(LayerSpec::new("RedChild", 0, 0, 2, 2, PixelData::Rgba8([255, 0, 0, 255].repeat(4))));
        assert!(b.end_group().is_ok());
        b.composite(PixelData::Rgba8([0, 0, 0, 0].repeat(16)));

        let built = b.build();
        assert!(built.is_ok());
        let Ok(mut psd) = built else {
            return;
        };
        attach_group_user_mask(&mut psd, "MaskedGroup", false);

        let path = std::env::temp_dir().join(format!("anicraft-psd-group-mask-{}.psd", std::process::id()));
        assert!(std::fs::write(&path, psd.to_bytes().unwrap_or_default()).is_ok());
        let mut s = Session::new(anicraft_doc::Document::default());
        let res = s.execute("file.import", &json!({"path": path.display().to_string(), "x": 0.0, "y": 0.0}));
        let _ = std::fs::remove_file(&path);
        assert!(res.is_ok());
        if let Ok(v) = res {
            assert!(s.timeline().layers.iter().any(|l| l.name == "RedChild"), "child layer should still import");
            let report = v["report"].as_str().unwrap_or("");
            assert!(report.contains("MaskedGroup"), "report should name the group: {report}");
            assert!(report.contains("raster mask") && report.contains("omitted"), "report should state the group raster mask was omitted: {report}");
        }
    }

    #[test]
    fn group_with_disabled_or_no_raster_mask_produces_no_note() {
        // Disabled mask on group produces no note.
        let mut b_dis = PsdBuilder::new(4, 4);
        b_dis.begin_group(GroupSpec {
            name: "DisabledMaskGroup".into(),
            opacity: 255,
            blend_mode: super::BlendMode::Normal,
            visible: true,
            open: true,
        });
        b_dis.push_layer(LayerSpec::new("RedChild", 0, 0, 2, 2, PixelData::Rgba8([255, 0, 0, 255].repeat(4))));
        assert!(b_dis.end_group().is_ok());
        b_dis.composite(PixelData::Rgba8([0, 0, 0, 0].repeat(16)));

        let built_dis = b_dis.build();
        assert!(built_dis.is_ok());
        if let Ok(mut psd_dis) = built_dis {
            attach_group_user_mask(&mut psd_dis, "DisabledMaskGroup", true);
            let path = std::env::temp_dir().join(format!("anicraft-psd-group-dis-mask-{}.psd", std::process::id()));
            assert!(std::fs::write(&path, psd_dis.to_bytes().unwrap_or_default()).is_ok());
            let mut s = Session::new(anicraft_doc::Document::default());
            let res = s.execute("file.import", &json!({"path": path.display().to_string(), "x": 0.0, "y": 0.0}));
            let _ = std::fs::remove_file(&path);
            assert!(res.is_ok());
            if let Ok(v) = res {
                assert_eq!(v["report"], "", "disabled group mask should produce no note: {v}");
            }
        }

        // Unmasked group produces no note.
        let mut b_none = PsdBuilder::new(4, 4);
        b_none.begin_group(GroupSpec {
            name: "UnmaskedGroup".into(),
            opacity: 255,
            blend_mode: super::BlendMode::Normal,
            visible: true,
            open: true,
        });
        b_none.push_layer(LayerSpec::new("RedChild", 0, 0, 2, 2, PixelData::Rgba8([255, 0, 0, 255].repeat(4))));
        assert!(b_none.end_group().is_ok());
        b_none.composite(PixelData::Rgba8([0, 0, 0, 0].repeat(16)));

        let path = std::env::temp_dir().join(format!("anicraft-psd-group-no-mask-{}.psd", std::process::id()));
        assert!(std::fs::write(&path, b_none.to_bytes().unwrap_or_default()).is_ok());
        let mut s = Session::new(anicraft_doc::Document::default());
        let res = s.execute("file.import", &json!({"path": path.display().to_string(), "x": 0.0, "y": 0.0}));
        let _ = std::fs::remove_file(&path);
        assert!(res.is_ok());
        if let Ok(v) = res {
            assert_eq!(v["report"], "", "unmasked group should produce no note: {v}");
        }
    }

    #[test]
    fn composite_budget_includes_native_and_conversion_planes() {
        // 8192x8192 32-bit RGBA: 1 GiB native + 256 MiB converted + 256 MiB RGBA8 = 1.5 GiB > 512 MiB.
        let big = super::composite_decode_bytes(8192, 8192, 32, 4, super::ColorMode::Rgb, true);
        assert_eq!(big, Some(1_610_612_736));
        assert!(big.is_some_and(|b| b > super::MAX_DECODED_PSD_BYTES));
        assert_eq!(
            super::composite_decode_bytes(u64::from(u32::MAX), u64::from(u32::MAX), 32, 4, super::ColorMode::Rgb, true),
            None
        );

        // 4096x4096 16-bit RGB with 10 channels (3 color + 1 alpha + 6 spot):
        // native = 10 * 32 MiB = 320 MiB, converted = 4 * 16 MiB = 64 MiB, output = 64 MiB -> 448 MiB <= 512 MiB.
        let ten_ch = super::composite_decode_bytes(4096, 4096, 16, 10, super::ColorMode::Rgb, true);
        assert_eq!(ten_ch, Some(448 * 1024 * 1024));
        assert!(ten_ch.is_some_and(|b| b <= super::MAX_DECODED_PSD_BYTES));

        // 4x4 16-bit flattened PSD: output is 64 B, native is 128 B, converted is 64 B (256 B total).
        let mut b = PsdBuilder::new(4, 4).depth(16);
        b.composite(PixelData::Rgba16(vec![65535; 4 * 4 * 4]));
        let bytes = b.to_bytes().unwrap_or_default();

        // Budget that fits the 64 B RGBA8 output alone (128 B) must reject before decoding.
        let mut s_small = Session::new(anicraft_doc::Document::default());
        let err = super::import_with_budget(&mut s_small, std::path::Path::new("flat16.psd"), &bytes, 128);
        assert!(err.is_err(), "flattened 16-bit PSD whose native planes exceed budget must be rejected");
        assert!(s_small.doc.bitmaps.is_empty(), "rejected composite import must not leave bitmaps behind");

        // Budget that covers native + conversion + output (256 B) succeeds.
        let mut s_ok = Session::new(anicraft_doc::Document::default());
        let ok = super::import_with_budget(&mut s_ok, std::path::Path::new("flat16.psd"), &bytes, 256);
        assert!(ok.is_ok(), "flattened 16-bit PSD within full composite budget should import");
    }

    #[test]
    fn import_to_stage_rejects_layer_whose_transient_decode_peak_exceeds_512_mib() {
        // 11000x11000 RGBA8 output is ~462 MiB (< 512 MiB), but rgba8() retains 4 channel planes
        // alongside the RGBA output (~923 MiB peak > 512 MiB) and must be rejected before decoding.
        let mut b = PsdBuilder::new(4, 4);
        b.push_layer(LayerSpec::new("TransientHuge", 0, 0, 2, 2, PixelData::Rgba8([255, 0, 0, 255].repeat(4))));
        b.composite(PixelData::Rgba8([0, 0, 0, 0].repeat(16)));
        let built = b.build();
        assert!(built.is_ok());
        let Ok(mut psd) = built else {
            return;
        };
        if let Some(rec) = psd.layers_mut().get_mut(0) {
            rec.rect = craft_psd::Rect { top: 0, left: 0, bottom: 11000, right: 11000 };
        }
        let bytes = psd.to_bytes().unwrap_or_default();
        assert!(!bytes.is_empty());

        let path = std::env::temp_dir().join(format!("anicraft-psd-transient-peak-{}.psd", std::process::id()));
        assert!(std::fs::write(&path, &bytes).is_ok());

        let mut s = Session::new(anicraft_doc::Document::default());
        let before_layers = s.timeline().layers.len();
        let res = s.execute("file.import", &json!({"path": path.display().to_string()}));
        let _ = std::fs::remove_file(&path);

        assert!(matches!(res, Err(crate::EngineError::Format(ref m)) if m.contains("512 MiB decoded pixel budget")));
        assert_eq!(s.timeline().layers.len(), before_layers);
        assert!(s.doc.bitmaps.is_empty());
    }

    #[test]
    fn layer_transient_decode_peak_uses_max_of_conversion_and_interleave_phases() {
        let mut b16 = PsdBuilder::new(4, 4).depth(16);
        b16.push_layer(LayerSpec::new("Rgb16A", 0, 0, 2, 2, PixelData::Rgba16(vec![65535; 2 * 2 * 4])));
        b16.composite(PixelData::Rgba16(vec![0; 4 * 4 * 4]));
        let Ok(psd16) = b16.build() else {
            return;
        };
        if let Some(rec16) = psd16.layers().first() {
            // 7500x7500 16-bit RGB + alpha:
            // output = 225 MB, converted = 225 MB, native = 112.5 MB (+1 MiB ZIP).
            // Real peak is 450 MB (interleave) < 512 MiB, NOT 562.5 MB.
            let out16 = super::layer_rgba_bytes(7500, 7500).unwrap_or(u64::MAX);
            let extra16 = super::layer_transient_decode_bytes(7500, 7500, 16, super::ColorMode::Rgb, rec16).unwrap_or(u64::MAX);
            assert_eq!(out16 + extra16, 450_000_000);
            assert!(out16 + extra16 <= super::MAX_DECODED_PSD_BYTES);

            // 7500x7500 32-bit RGB + alpha:
            // conversion holds 225 MB + 225 MB + 1 MiB = 451,048,576 B <= 512 MiB.
            let extra32 = super::layer_transient_decode_bytes(7500, 7500, 32, super::ColorMode::Rgb, rec16).unwrap_or(u64::MAX);
            assert_eq!(out16 + extra32, 450_000_000 + super::ZIP_SCRATCH_BYTES);
            assert!(out16 + extra32 <= super::MAX_DECODED_PSD_BYTES);
        }
    }

    #[test]
    fn unreadable_layer_block_reports_note_while_genuinely_flattened_stays_silent() {
        // Genuinely flattened PSD produces an empty report.
        let mut flat = PsdBuilder::new(4, 4);
        flat.composite(PixelData::Rgba8([10, 20, 30, 255].repeat(16)));
        let flat_path = std::env::temp_dir().join(format!("anicraft-psd-gen-flat-{}.psd", std::process::id()));
        assert!(std::fs::write(&flat_path, flat.to_bytes().unwrap_or_default()).is_ok());
        let mut s_flat = Session::new(anicraft_doc::Document::default());
        let res_flat = s_flat.execute("file.import", &json!({"path": flat_path.display().to_string()}));
        let _ = std::fs::remove_file(&flat_path);
        assert!(res_flat.is_ok());
        if let Ok(v) = res_flat {
            assert_eq!(v["report"], "", "genuinely flattened PSD should have an empty report: {v}");
        }

        // Flattened-looking PSD with an unreadable Lr16 block discloses that source layers were unreadable.
        let mut b = PsdBuilder::new(4, 4);
        b.composite(PixelData::Rgba8([10, 20, 30, 255].repeat(16)));
        let Ok(mut psd) = b.build() else {
            return;
        };
        psd.global_blocks.push(craft_psd::TaggedBlock {
            signature: *b"8BIM",
            key: *b"Lr16",
            data: vec![0, 1],
            padding: None,
            stored: None,
        });
        let lr16_path = std::env::temp_dir().join(format!("anicraft-psd-unreadable-lr16-{}.psd", std::process::id()));
        assert!(std::fs::write(&lr16_path, psd.to_bytes().unwrap_or_default()).is_ok());
        let mut s = Session::new(anicraft_doc::Document::default());
        let res = s.execute("file.import", &json!({"path": lr16_path.display().to_string()}));
        let _ = std::fs::remove_file(&lr16_path);
        assert!(res.is_ok());
        if let Ok(v) = res {
            assert_eq!(s.doc.bitmaps.len(), 1);
            let report = v["report"].as_str().unwrap_or("");
            assert!(report.contains("Lr16"), "report should identify unreadable block key: {report}");
            assert!(report.contains("could not be read") && report.contains("merged composite"), "report should disclose fallback to merged composite: {report}");
        }
    }

    #[test]
    fn orphan_clipped_layer_with_oversized_mask_is_skipped_without_failing_import() {
        let mut b = PsdBuilder::new(4, 4);
        b.push_layer(LayerSpec::new("Root", 0, 0, 2, 2, PixelData::Rgba8([0, 0, 255, 255].repeat(4))));
        b.begin_group(GroupSpec::new("Folder"));
        let mut orphan = LayerSpec::new("HugeOrphan", 0, 0, 2, 2, PixelData::Rgba8([255, 0, 0, 255].repeat(4)));
        orphan.clipping = true;
        orphan.mask = Some(MaskSpec {
            rect: craft_psd::Rect { top: 0, left: 0, bottom: 2, right: 2 },
            data: vec![255; 4],
            default_color: 0,
            disabled: false,
        });
        b.push_layer(orphan);
        assert!(b.end_group().is_ok());
        b.composite(PixelData::Rgba8([0, 0, 0, 0].repeat(16)));

        let Ok(mut psd) = b.build() else {
            return;
        };
        if let Some(rec) = psd.layers_mut().iter_mut().find(|r| r.name() == "HugeOrphan")
            && let MaskData::Mask(m) = &mut rec.mask
        {
            m.rect = craft_psd::Rect { top: 0, left: 0, bottom: 25000, right: 25000 };
        }

        let path = std::env::temp_dir().join(format!("anicraft-psd-orphan-mask-{}.psd", std::process::id()));
        assert!(std::fs::write(&path, psd.to_bytes().unwrap_or_default()).is_ok());
        let mut s = Session::new(anicraft_doc::Document::default());
        let res = s.execute("file.import", &json!({"path": path.display().to_string()}));
        let _ = std::fs::remove_file(&path);

        assert!(res.is_ok(), "orphan clipped layer with oversized mask must be skipped, not fail the import");
        if let Ok(v) = res {
            assert!(s.timeline().layers.iter().any(|l| l.name == "Root"), "root layer should import");
            assert_eq!(v["skipped"]["layer"], 1);
            assert_eq!(v["report"], "1 layer could not be imported.");
        }
    }

    #[test]
    fn non_normal_raster_layer_blend_mode_reports_unsupported_diagnostic() {
        let mut b = PsdBuilder::new(4, 4);
        b.push_layer(LayerSpec::new("BlueBase", 0, 0, 2, 2, PixelData::Rgba8([0, 0, 255, 255].repeat(4))));
        let mut mul = LayerSpec::new("RedMultiply", 0, 0, 2, 2, PixelData::Rgba8([255, 0, 0, 255].repeat(4)));
        mul.blend_mode = super::BlendMode::Multiply;
        b.push_layer(mul);
        b.composite(PixelData::Rgba8([0, 0, 0, 0].repeat(16)));

        let path = std::env::temp_dir().join(format!("anicraft-psd-layer-blend-{}.psd", std::process::id()));
        assert!(std::fs::write(&path, b.to_bytes().unwrap_or_default()).is_ok());
        let mut s = Session::new(anicraft_doc::Document::default());
        let res = s.execute("file.import", &json!({"path": path.display().to_string()}));
        let _ = std::fs::remove_file(&path);

        assert!(res.is_ok());
        if let Ok(v) = res {
            let report = v["report"].as_str().unwrap_or("");
            assert!(report.contains("RedMultiply"), "report should name the non-Normal layer: {report}");
            assert!(report.contains("Multiply"), "report should name the unsupported blend mode: {report}");
            assert!(!report.contains("BlueBase"), "Normal layer should not be reported: {report}");
        }
    }

    #[test]
    fn hidden_clipped_layer_with_oversized_mask_is_omitted_without_failing_import() {
        let mut b = PsdBuilder::new(4, 4);
        b.push_layer(LayerSpec::new("Base", 0, 0, 2, 2, PixelData::Rgba8([0, 0, 255, 255].repeat(4))));
        let mut hidden_clip = LayerSpec::new("HugeHidden", 0, 0, 2, 2, PixelData::Rgba8([255, 0, 0, 255].repeat(4)));
        hidden_clip.clipping = true;
        hidden_clip.visible = false;
        hidden_clip.mask = Some(MaskSpec {
            rect: craft_psd::Rect { top: 0, left: 0, bottom: 2, right: 2 },
            data: vec![255; 4],
            default_color: 0,
            disabled: false,
        });
        b.push_layer(hidden_clip);
        b.composite(PixelData::Rgba8([0, 0, 0, 0].repeat(16)));

        let Ok(mut psd) = b.build() else {
            return;
        };
        if let Some(rec) = psd.layers_mut().iter_mut().find(|r| r.name() == "HugeHidden")
            && let MaskData::Mask(m) = &mut rec.mask
        {
            m.rect = craft_psd::Rect { top: 0, left: 0, bottom: 25000, right: 25000 };
        }

        let path = std::env::temp_dir().join(format!("anicraft-psd-hidden-clip-mask-{}.psd", std::process::id()));
        assert!(std::fs::write(&path, psd.to_bytes().unwrap_or_default()).is_ok());
        let mut s = Session::new(anicraft_doc::Document::default());
        let res = s.execute("file.import", &json!({"path": path.display().to_string()}));
        let _ = std::fs::remove_file(&path);

        assert!(res.is_ok(), "hidden clipped layer with oversized mask must be omitted, not fail the import");
        if let Ok(v) = res {
            assert!(s.timeline().layers.iter().any(|l| l.name == "Base"), "base layer should import");
            let report = v["report"].as_str().unwrap_or("");
            assert!(report.contains("Hidden clipped layer \"HugeHidden\" was omitted"), "report should disclose omitted hidden clipped layer: {report}");
        }
    }

    #[test]
    fn inverted_user_mask_inverts_samples_and_default_value_while_disabled_stays_ignored() {
        let pixel = |rgba: &[u8], x: usize, y: usize| -> [u8; 4] {
            let i = (y * 4 + x) * 4;
            [rgba[i], rgba[i + 1], rgba[i + 2], rgba[i + 3]]
        };

        // Enabled 1x1 white mask (255) at (0,0) with black default (0) and FLAG_INVERT on 2x1 opaque red:
        // (0,0) becomes 0 (transparent), (1,0) becomes 255 (opaque red).
        let mut b = PsdBuilder::new(4, 4);
        let mut layer = LayerSpec::new("Inverted", 0, 0, 2, 1, PixelData::Rgba8([255, 0, 0, 255].repeat(2)));
        layer.mask = Some(MaskSpec {
            rect: craft_psd::Rect { top: 0, left: 0, bottom: 1, right: 1 },
            data: vec![255],
            default_color: 0,
            disabled: false,
        });
        b.push_layer(layer);
        b.composite(PixelData::Rgba8([0, 0, 0, 0].repeat(16)));
        let Ok(mut psd) = b.build() else {
            return;
        };
        if let Some(rec) = psd.layers_mut().get_mut(0)
            && let MaskData::Mask(m) = &mut rec.mask
        {
            m.flags |= super::LayerMask::FLAG_INVERT;
        }
        let rgba = render_psd_bytes(&psd.to_bytes().unwrap_or_default());
        assert_eq!(pixel(&rgba, 0, 0), [0, 0, 0, 0], "inverted white mask sample must hide pixel");
        assert_eq!(pixel(&rgba, 1, 0), [255, 0, 0, 255], "inverted black default must reveal outside pixel");

        // Disabled + inverted white mask stays ignored (both pixels remain opaque red).
        if let Some(rec) = psd.layers_mut().get_mut(0)
            && let MaskData::Mask(m) = &mut rec.mask
        {
            m.flags |= super::LayerMask::FLAG_DISABLED;
        }
        let rgba_dis = render_psd_bytes(&psd.to_bytes().unwrap_or_default());
        assert_eq!(pixel(&rgba_dis, 0, 0), [255, 0, 0, 255], "disabled inverted mask must stay ignored");
        assert_eq!(pixel(&rgba_dis, 1, 0), [255, 0, 0, 255]);
    }

    #[test]
    fn non_clipped_zero_opacity_sibling_retains_opaque_bitmap_and_editable_alpha() {
        // Unrelated sibling at opacity 0 in a document that also has a clipping stack
        // must keep its stored bitmap pixels opaque and put opacity on element.color.
        let mut b = PsdBuilder::new(4, 4);
        let mut zero_sibling = LayerSpec::new("ZeroSibling", 0, 0, 2, 2, PixelData::Rgba8([255, 0, 0, 255].repeat(4)));
        zero_sibling.opacity = 0;
        b.push_layer(zero_sibling);
        b.push_layer(LayerSpec::new("Base", 2, 2, 2, 2, PixelData::Rgba8([0, 0, 255, 255].repeat(4))));
        let mut clipped = LayerSpec::new("Clipped", 2, 2, 2, 2, PixelData::Rgba8([0, 255, 0, 255].repeat(4)));
        clipped.clipping = true;
        b.push_layer(clipped);
        b.composite(PixelData::Rgba8([0, 0, 0, 0].repeat(16)));

        let mut s = Session::new(anicraft_doc::Document::default());
        let imp = super::import(&mut s, std::path::Path::new("sibling_zero.psd"), &b.to_bytes().unwrap_or_default());
        assert!(imp.is_ok());
        if let Ok(imp) = imp {
            assert_eq!(imp.layers[0].name, "ZeroSibling");
            assert_eq!(imp.layers[0].element.alpha, 0.0, "element opacity should preserve 0.0");
            let bmp = &s.doc.bitmaps[0];
            assert_eq!(bmp.pixels().and_then(|p| p.rgba.get(3).copied()), Some(255), "stored bitmap alpha must remain opaque so opacity stays editable");
        }
    }

    #[test]
    fn unwritable_clip_stack_bitmap_skips_base_and_clipped_children_without_flattening_note() {
        // 9000x1 base fits decode budget but exceeds Bitmap::MAX_EDGE (8192).
        // Neither base nor clipped child can be stored; skipped must count base + visible clipped (2),
        // hidden clipped child must still be disclosed, and no false flattening note should appear.
        let mut b = PsdBuilder::new(9000, 4);
        b.push_layer(LayerSpec::new("TooWideBase", 0, 0, 9000, 1, PixelData::Rgba8([0, 0, 255, 255].repeat(9000))));
        let mut clipped = LayerSpec::new("WideClipped", 0, 0, 4, 1, PixelData::Rgba8([255, 0, 0, 255].repeat(4)));
        clipped.clipping = true;
        b.push_layer(clipped);
        let mut hidden_clipped = LayerSpec::new("WideHidden", 0, 0, 4, 1, PixelData::Rgba8([255, 255, 0, 255].repeat(4)));
        hidden_clipped.clipping = true;
        hidden_clipped.visible = false;
        b.push_layer(hidden_clipped);
        b.push_layer(LayerSpec::new("ValidSibling", 0, 1, 2, 2, PixelData::Rgba8([0, 255, 0, 255].repeat(4))));
        b.composite(PixelData::Rgba8([0, 0, 0, 0].repeat(9000 * 4)));

        let mut s = Session::new(anicraft_doc::Document::default());
        let imp = super::import(&mut s, std::path::Path::new("wide_stack.psd"), &b.to_bytes().unwrap_or_default());
        assert!(imp.is_ok());
        if let Ok(imp) = imp {
            assert_eq!(imp.layers.len(), 1);
            assert_eq!(imp.layers[0].name, "ValidSibling");
            assert_eq!(imp.skipped, 2, "must count both base and composited clipped child as skipped");
            let summary = imp.report_summary();
            assert!(summary.contains("2 layers could not be imported."), "unexpected skipped summary: {summary}");
            assert!(summary.contains("Hidden clipped layer \"WideHidden\" was omitted"), "must disclose omitted hidden clipped child on failure: {summary}");
            assert!(!summary.contains("flattened into one bitmap"), "must not emit false flattening note: {summary}");
        }
    }

    #[test]
    fn many_visible_clipped_layers_release_budget_after_compositing() {
        // Base 4x4 RGBA (64 B) + 5 visible clipped 4x4 RGBA layers (64 B each, 320 B cumulative).
        // Retained peak at any moment is at most base (64 B) + one clipped layer (64 B) = 128 B
        // (plus 24 B for a 4x4 8-bit user mask = 152 B), so a 160 B budget must succeed.
        let mut b = PsdBuilder::new(4, 4);
        b.push_layer(LayerSpec::new("Base", 0, 0, 4, 4, PixelData::Rgba8([0, 0, 255, 255].repeat(16))));
        for i in 0..5 {
            let mut clipped = LayerSpec::new(format!("Clip{i}"), 0, 0, 4, 4, PixelData::Rgba8([255, 0, 0, 128].repeat(16)));
            clipped.clipping = true;
            clipped.mask = Some(MaskSpec {
                rect: craft_psd::Rect { top: 0, left: 0, bottom: 4, right: 4 },
                data: vec![255; 16],
                default_color: 0,
                disabled: false,
            });
            b.push_layer(clipped);
        }
        b.composite(PixelData::Rgba8([0, 0, 0, 0].repeat(16)));

        let bytes = b.to_bytes().unwrap_or_default();
        let mut s = Session::new(anicraft_doc::Document::default());
        let res = super::import_with_budget(&mut s, std::path::Path::new("many_clipped.psd"), &bytes, 160);
        assert!(res.is_ok(), "clipped layers should release their budget charge after compositing into the stack");
        if let Ok(imp) = res {
            assert_eq!(imp.layers.len(), 1);
            assert_eq!(imp.layers[0].name, "Base");
        }
    }

    #[test]
    fn failed_bitmap_storage_releases_budget_for_subsequent_layers() {
        // Standalone 9000x1 layer (36,000 B) fails Bitmap::from_rgba_stored (> 8192) and must
        // release its 36,000 B charge so a subsequent 4x4 layer (64 B) fits inside a 36,020 B budget.
        let mut b1 = PsdBuilder::new(9000, 4);
        b1.push_layer(LayerSpec::new("TooWide", 0, 0, 9000, 1, PixelData::Rgba8([255, 0, 0, 255].repeat(9000))));
        b1.push_layer(LayerSpec::new("ValidAfter", 0, 1, 4, 4, PixelData::Rgba8([0, 255, 0, 255].repeat(16))));
        b1.composite(PixelData::Rgba8([0, 0, 0, 0].repeat(9000 * 4)));
        let bytes1 = b1.to_bytes().unwrap_or_default();

        let mut s1 = Session::new(anicraft_doc::Document::default());
        let res1 = super::import_with_budget(&mut s1, std::path::Path::new("standalone_release.psd"), &bytes1, 36_020);
        assert!(res1.is_ok(), "standalone storage failure must release its budget charge");
        if let Ok(imp) = res1 {
            assert_eq!(imp.layers.len(), 1);
            assert_eq!(imp.layers[0].name, "ValidAfter");
            assert_eq!(imp.skipped, 1);
        }

        // Clipping-stack 9000x1 base (36,000 B) + 4x1 clipped child (16 B) fails flush_clip_stack
        // storage and must release the base charge so a subsequent 4x4 layer (64 B) fits in 36,020 B.
        let mut b2 = PsdBuilder::new(9000, 4);
        b2.push_layer(LayerSpec::new("TooWideBase", 0, 0, 9000, 1, PixelData::Rgba8([0, 0, 255, 255].repeat(9000))));
        let mut clipped = LayerSpec::new("WideClipped", 0, 0, 4, 1, PixelData::Rgba8([255, 0, 0, 255].repeat(4)));
        clipped.clipping = true;
        b2.push_layer(clipped);
        b2.push_layer(LayerSpec::new("ValidAfterStack", 0, 1, 4, 4, PixelData::Rgba8([0, 255, 0, 255].repeat(16))));
        b2.composite(PixelData::Rgba8([0, 0, 0, 0].repeat(9000 * 4)));
        let bytes2 = b2.to_bytes().unwrap_or_default();

        let mut s2 = Session::new(anicraft_doc::Document::default());
        let res2 = super::import_with_budget(&mut s2, std::path::Path::new("stack_release.psd"), &bytes2, 36_020);
        assert!(res2.is_ok(), "clipping stack storage failure must release its base budget charge");
        if let Ok(imp) = res2 {
            assert_eq!(imp.layers.len(), 1);
            assert_eq!(imp.layers[0].name, "ValidAfterStack");
            assert_eq!(imp.skipped, 2);
        }
    }
}

