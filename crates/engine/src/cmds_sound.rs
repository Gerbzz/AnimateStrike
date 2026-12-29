//! Sound commands (ADR 0020, ADR 0039, ADR 0140): import sounds into the library, put them on
//! keyframes, set their sync, repeats, in and out points and effect envelopes, split a stream
//! at a frame, set layer volumes and mutes, delete sounds, and mix the soundtrack to a WAV file.

use crate::cmds_timeline::{keyframe_mut, target};
use crate::params::*;
use crate::{CommandSpec, EngineError, MAX_FRAME, Result, Session};
use anicraft_doc::audio::{Voice, mix, wav};
use anicraft_doc::sound::{self, MAX_ENVELOPE_POINTS, MAX_ENVELOPE_SECONDS, MAX_REPEAT, clean_points, frame_start};
use anicraft_doc::{EnvelopePoint, FrameSound, LayerKind, Sound, SoundEffect, SoundId, SoundSync, Timeline};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::sync::Arc;

pub fn specs() -> Vec<CommandSpec> {
    let c = |id, label, menu, shortcut, params, mutates, run| CommandSpec { id, label, menu, shortcut, params, mutates, run };
    vec![
        c(
            "file.import_to_library",
            "Import to Library…",
            "File/Import",
            None,
            "{path (.wav, .ogg or .mp3 sound; .png, .jpg, .bmp, .webp or .gif image; .svg drawing: a graphic symbol named after the file holding its shapes), name?}",
            true,
            import_to_library as crate::RunFn,
        ),
        c(
            "file.export_audio",
            "Export Audio…",
            "File/Export",
            None,
            "{path (.wav), from?, to? (movie frames), rate? (Hz, default 44100), bits? (16, 24 or 32 = float; default 16), confirm?}",
            false,
            export_audio,
        ),
        c(
            "sound.place",
            "Place Sound",
            "",
            None,
            "{sound, layer?, frame? (a blank keyframe is made there if the frame is empty), sync?: event|start|stop|stream, repeat?, loop?, in_sec?, out_sec? (as sound.set takes them), effect?, envelope?, extend? (lengthen the layer's last span to the length of one play)}",
            true,
            place,
        ),
        c(
            "sound.set",
            "Sound Settings",
            "",
            None,
            "{layer?, frame?, sound?: id | null (null takes the sound off), sync?, repeat?, loop?, in_sec? (the in point: seconds into the sound where each play starts; null = its start), out_sec? (the out point: seconds into the sound where each play ends, after the in point; null = its end), effect?: none|left_channel|right_channel|fade_left_to_right|fade_right_to_left|fade_in|fade_out|custom (presets shape over the time the sound is heard; custom starts from the effect before), envelope?: [{at (seconds from where the sound is first heard), left (0–1), right (0–1)}…] (1–16 points; makes the effect custom)}",
            true,
            set,
        ),
        c(
            "sound.split",
            "Split Audio",
            "Modify/Timeline",
            None,
            "{layer?, frame?} (a Stream sound is cut at the frame: a keyframe is made there and the sound carries on from it, so each half can be moved, trimmed and faded on its own; a sound that repeats or loops keeps repeating after the cut, and an effect is divided between the halves)",
            true,
            split,
        ),
        c("layer.toggle_mute", "Mute/Unmute Layer", "", None, "{layer?} (its sounds, and those in the symbols on it, go silent in playback and every export)", true, toggle_mute),
        c("layer.set_volume", "Layer Volume", "", None, "{volume? (0–1: the layer's sounds and those in the symbols on it), muted?, layer?}", true, set_volume),
        c("sound.remove", "Remove Sound", "", None, "{layer?, frame?}", true, |s, p| set(s, &with_null_sound(p))),
        c("sound.delete", "Delete Sound", "", None, "{sound} (from the library and every keyframe that uses it)", true, delete),
        c("sound.rename", "Rename Sound", "", None, "{sound, name}", true, rename),
    ]
}

fn with_null_sound(p: &Value) -> Value {
    let mut q = match p {
        Value::Object(m) => m.clone(),
        _ => serde_json::Map::new(),
    };
    q.insert("sound".into(), Value::Null);
    Value::Object(q)
}

/// Largest sound file read.
const MAX_SOUND_BYTES: u64 = 256 * 1024 * 1024;

/// Whether `path` names a sound file AniCraft reads.
pub fn is_sound(path: &Path) -> bool {
    let ext = path.extension().and_then(|e| e.to_str()).map(str::to_ascii_lowercase);
    matches!(ext.as_deref(), Some("wav" | "wave" | "ogg" | "oga" | "mp3"))
}

fn file_name(path: &Path, fallback: &str) -> String {
    path.file_name().map_or_else(|| fallback.into(), |n| n.to_string_lossy().chars().take(128).collect())
}

/// Reads a sound file into the library; its id.
pub(crate) fn add_sound(s: &mut Session, path: &Path, name: Option<&str>) -> Result<SoundId> {
    if crate::vfs::len(path)? > MAX_SOUND_BYTES {
        return Err(EngineError::Format(format!("{} is too large to import", path.display())));
    }
    let bytes = crate::vfs::read(path)?;
    let id = SoundId(s.doc.alloc_id());
    let name = name.map_or_else(|| file_name(path, "sound"), |n| n.chars().take(128).collect());
    let sound = Sound::from_data(id, name, bytes).map_err(|e| EngineError::Format(format!("{}: {e}", path.display())))?;
    s.doc.sounds.push(Arc::new(sound));
    Ok(id)
}

fn sound_json(s: &Sound) -> Value {
    json!({"sound": s.id.0, "name": s.name, "format": s.format.label(), "rate": s.rate, "channels": s.channels, "seconds": s.seconds()})
}

/// Import to Library: a sound (or an image) goes into the library without being placed.
pub(crate) fn import_to_library(s: &mut Session, p: &Value) -> Result<Value> {
    let path = PathBuf::from(str_req(p, "path")?);
    if is_sound(&path) {
        let id = add_sound(s, &path, opt_str(p, "name")?)?;
        let snd = s.doc.sound(id).ok_or_else(|| EngineError::State("the sound vanished".into()))?;
        return Ok(sound_json(snd));
    }
    if crate::cmds_file::is_image(&path) {
        if crate::vfs::len(&path)? > crate::cmds_file::MAX_IMPORT_BYTES {
            return Err(EngineError::Format(format!("{} is too large to import", path.display())));
        }
        let bytes = crate::vfs::read(&path)?;
        let id = anicraft_doc::BitmapId(s.doc.alloc_id());
        let bitmap = anicraft_doc::Bitmap::from_image(id, file_name(&path, "image"), bytes).map_err(|e| EngineError::Format(format!("{}: {e}", path.display())))?;
        let (w, h) = (bitmap.width, bitmap.height);
        s.doc.bitmaps.push(Arc::new(bitmap));
        return Ok(json!({"bitmap": id.0, "width": w, "height": h}));
    }
    let ext = path.extension().and_then(|e| e.to_str()).map(str::to_ascii_lowercase);
    if ext.as_deref() == Some("svg") {
        // A drawing becomes a graphic symbol holding its shapes (ADR 0065).
        return crate::cmds_file::import_svg_symbol(s, &path, opt_str(p, "name")?);
    }
    Err(EngineError::Param("Import to Library reads WAV, Ogg Vorbis and MP3 sounds, PNG, JPEG, BMP, WebP and GIF images, and SVG drawings (as a graphic symbol)".into()))
}

/// Import to Stage with a sound: into the library, and onto a new layer named after the file,
/// at the playhead, its span as long as the sound (so its waveform shows in full).
pub(crate) fn import_to_stage(s: &mut Session, path: &Path) -> Result<Value> {
    let id = add_sound(s, path, None)?;
    let name: String = path.file_stem().map_or_else(|| "Sound".into(), |n| n.to_string_lossy().chars().take(128).collect());
    crate::cmds_timeline::new_layer(s, &json!({"name": name}))?;
    let v = place(s, &json!({"sound": id.0, "frame": s.frame, "extend": true}))?;
    let snd = s.doc.sound(id).ok_or_else(|| EngineError::State("the sound vanished".into()))?;
    let mut out = sound_json(snd);
    out["layer"] = v["layer"].clone();
    out["frames"] = v["frames"].clone();
    Ok(out)
}

/// Custom envelope points from `[{at, left, right}…]` (or `[[at, left, right]…]`): seconds
/// from the sound's start, volumes `0..=1`.
fn envelope_param(v: &Value) -> Result<Vec<EnvelopePoint>> {
    let bad = || EngineError::Param(format!("param 'envelope' must be 1 to {MAX_ENVELOPE_POINTS} points [{{at (seconds, 0–{MAX_ENVELOPE_SECONDS}), left (0–1), right (0–1)}}…]"));
    let list = v.as_array().filter(|a| (1..=MAX_ENVELOPE_POINTS).contains(&a.len())).ok_or_else(bad)?;
    let mut out = Vec::with_capacity(list.len());
    for item in list {
        let field = |k: &str, i: usize| item.get(k).or_else(|| item.get(i)).and_then(Value::as_f64).filter(|x| x.is_finite());
        let (Some(at), Some(left), Some(right)) = (field("at", 0), field("left", 1), field("right", 2)) else { return Err(bad()) };
        if !(0.0..=MAX_ENVELOPE_SECONDS).contains(&at) || !(0.0..=1.0).contains(&left) || !(0.0..=1.0).contains(&right) {
            return Err(bad());
        }
        out.push(EnvelopePoint::new(at, left as f32, right as f32));
    }
    Ok(clean_points(&out))
}

/// `sync`, `repeat`, `loop`, `in_sec`, `out_sec`, `effect` and `envelope` from params over
/// `fs`, the keyframe's sound being `snd`. `heard` is how long the sound would be heard, in
/// seconds (Custom starts from the effect's shape over it).
fn apply_settings(p: &Value, fs: FrameSound, snd: Option<&Sound>, heard: &dyn Fn(&FrameSound) -> f64) -> Result<FrameSound> {
    let mut fs = apply_trim(p, apply_timing(p, fs)?, snd)?;
    if let Some(e) = opt_str(p, "effect")? {
        let want = SoundEffect::from_key(e).ok_or_else(|| EngineError::Param("param 'effect' must be none, left_channel, right_channel, fade_left_to_right, fade_right_to_left, fade_in, fade_out or custom".into()))?;
        fs.effect = match want {
            // Custom keeps the points it has, or starts from the effect chosen before (full
            // volume: a point at each end, to drag).
            SoundEffect::Custom(_) if matches!(fs.effect, SoundEffect::Custom(_)) => fs.effect,
            SoundEffect::Custom(_) => {
                let t = heard(&fs);
                let pts = if fs.effect.is_none() { vec![EnvelopePoint::new(0.0, 1.0, 1.0), EnvelopePoint::new(t, 1.0, 1.0)] } else { fs.effect.points(t) };
                SoundEffect::Custom(clean_points(&pts))
            }
            preset => preset,
        };
    }
    if let Some(v) = p.get("envelope") {
        fs.effect = SoundEffect::Custom(envelope_param(v)?);
    }
    Ok(fs)
}

/// `sync`, `repeat` and `loop` from params over `fs`.
fn apply_timing(p: &Value, mut fs: FrameSound) -> Result<FrameSound> {
    if let Some(x) = opt_str(p, "sync")? {
        fs.sync = SoundSync::from_key(x).ok_or_else(|| EngineError::Param("param 'sync' must be event, start, stop or stream".into()))?;
    }
    if let Some(n) = opt_u32(p, "repeat")? {
        if !(1..=MAX_REPEAT).contains(&n) {
            return Err(EngineError::Param(format!("param 'repeat' must be between 1 and {MAX_REPEAT}")));
        }
        // Choosing a count is choosing Repeat over Loop (one menu in Properties).
        fs.repeat = n;
        fs.looping = false;
    }
    if let Some(b) = opt_bool(p, "loop")? {
        fs.looping = b;
    }
    Ok(fs)
}

/// The in and out points (`in_sec`, `out_sec`: seconds into the sound; `null` puts one back at
/// the sound's start or end) from params over `fs` (ADR 0140). They are kept as frames of the
/// sound, so a point lands on a sample.
fn apply_trim(p: &Value, mut fs: FrameSound, snd: Option<&Sound>) -> Result<FrameSound> {
    if p.get("in_sec").is_none() && p.get("out_sec").is_none() {
        return Ok(fs);
    }
    let snd = snd.ok_or_else(|| EngineError::State("the keyframe's sound is no longer in the library: its in and out points can't be set".into()))?;
    let rate = f64::from(snd.rate.max(1));
    let started = fs.window(snd.frames).0 + fs.offset(snd.frames);
    let seconds = |key: &str, v: &Value| -> Result<u64> {
        let x = v.as_f64().filter(|x| x.is_finite() && (0.0..=MAX_ENVELOPE_SECONDS).contains(x)).ok_or_else(|| EngineError::Param(format!("param '{key}' must be seconds into the sound (0 to {MAX_ENVELOPE_SECONDS}), or null")))?;
        Ok((x * rate).round() as u64)
    };
    match p.get("in_sec") {
        None => {}
        Some(Value::Null) => fs.in_frames = 0,
        Some(v) => fs.in_frames = seconds("in_sec", v)?,
    }
    match p.get("out_sec") {
        None => {}
        Some(Value::Null) => fs.out_frames = None,
        // At or past the sound's end is its end.
        Some(v) => fs.out_frames = Some(seconds("out_sec", v)?).filter(|o| *o < snd.frames),
    }
    if fs.window(snd.frames).1 == 0 {
        return Err(EngineError::Param(format!("the in point must come before the out point and the sound's end ('{}' is {:.3} s long)", snd.name, snd.seconds())));
    }
    // A custom envelope's times count from where the sound is first heard. When that moves,
    // the points move the other way, so each stays on the audio it was drawn over.
    let starts = fs.window(snd.frames).0 + fs.offset(snd.frames);
    if let SoundEffect::Custom(pts) = &fs.effect
        && starts != started
        && !pts.is_empty()
    {
        let by = (starts as f64 - started as f64) / rate;
        let moved = if by > 0.0 { split_points(pts, by).1 } else { clean_points(&pts.iter().map(|p| EnvelopePoint::new(p.at - by, p.left, p.right)).collect::<Vec<_>>()) };
        fs.effect = SoundEffect::Custom(moved);
    }
    Ok(fs)
}

/// The in and out points and the offset of `fs` on `snd`, in seconds, for results.
fn trim_json(fs: &FrameSound, snd: Option<&Sound>) -> (Value, Value, Value) {
    let Some(snd) = snd else { return (Value::Null, Value::Null, Value::Null) };
    let rate = f64::from(snd.rate.max(1));
    let (first, len) = fs.window(snd.frames);
    (json!(first as f64 / rate), json!((first + len) as f64 / rate), json!(fs.offset(snd.frames) as f64 / rate))
}

fn sound_param(s: &Session, p: &Value) -> Result<SoundId> {
    let id = SoundId(opt_u64(p, "sound")?.ok_or_else(|| EngineError::Param("param 'sound' is required (a sound id from the library)".into()))?);
    s.doc.sound(id).map(|_| id).ok_or_else(|| EngineError::State(format!("no sound with id {} in the library", id.0)))
}

/// Place Sound: the sound goes on the keyframe covering the frame (a blank keyframe is made
/// on an empty frame), Animate-style. With `extend`, the layer's last span grows to the sound's
/// length so its waveform shows in full.
pub(crate) fn place(s: &mut Session, p: &Value) -> Result<Value> {
    let id = sound_param(s, p)?;
    let fps = s.doc.stage.fps;
    let whole = s.doc.sound(id).map_or(1, |x| x.movie_frames(fps));
    let snd = s.doc.sound(id).cloned();
    let fs = apply_settings(p, FrameSound::new(id), snd.as_ref(), &|fs| snd.as_ref().map_or(0.0, |x| fs.heard_seconds(x, whole, whole, fps)))?;
    // One play of the part between its in and out points.
    let want = snd.as_ref().map_or(1, |x| fs.movie_frames(x, fps));
    let (in_sec, out_sec, _) = trim_json(&fs, snd.as_ref());
    let (lid, frame) = target(s, p)?;
    let extend = opt_bool(p, "extend")?.unwrap_or(false);
    let layer = s.layer_mut(lid)?;
    if layer.kind == LayerKind::Folder {
        return Err(EngineError::State(format!("'{}' is a folder; sounds go on a layer's keyframes", layer.name)));
    }
    if layer.keyframe_index_at(frame).is_none() {
        crate::cmds_timeline::insert_keyframe_at(layer, frame, false)?;
    }
    let i = layer.keyframe_index_at(frame).ok_or_else(|| EngineError::State("no keyframe there".into()))?;
    let last = i + 1 == layer.keyframes.len();
    let layer_id = layer.id;
    let k = layer.keyframe_mut(i).ok_or_else(|| EngineError::State("no keyframe there".into()))?;
    if extend && last && k.duration < want {
        k.duration = want.min(MAX_FRAME.saturating_sub(k.start).saturating_add(1)).max(1);
    }
    let out = json!({"layer": layer_id.0, "keyframe": k.start, "duration": k.duration, "sound": id.0, "sync": fs.sync.key(), "effect": fs.effect.key(), "frames": want, "in_sec": in_sec, "out_sec": out_sec});
    k.sound = Some(fs);
    Ok(out)
}

/// Sound Settings: changes the keyframe's sound (keeping its settings), its sync, repeats or
/// loop; `sound: null` takes it off.
fn set(s: &mut Session, p: &Value) -> Result<Value> {
    let new_id = match p.get("sound") {
        Some(Value::Null) => None,
        None => Some(None),
        Some(_) => Some(Some(sound_param(s, p)?)),
    };
    // The keyframe's span and the frames from it to the movie's end: the time a preset is
    // shaped over, which Custom starts from.
    let (lid, frame) = target(s, p)?;
    let fps = s.doc.stage.fps;
    let tl = s.timeline();
    let place = tl.layer(lid.unwrap_or(s.layer)).and_then(|l| l.keyframe_at(frame)).map(|k| (k.duration, s.doc.frame_count().saturating_sub(s.doc.scene_start(s.scene).saturating_add(k.start))));
    let sounds = s.doc.sounds.clone();
    let find = sounds.clone();
    let heard = move |fs: &FrameSound| match (find.iter().find(|x| x.id == fs.sound), place) {
        (Some(x), Some((span, rest))) => fs.heard_seconds(x, span, rest, fps),
        _ => 0.0,
    };
    let k = keyframe_mut(s, p)?;
    let Some(change) = new_id else {
        let had = k.sound.take().is_some();
        return Ok(json!({"keyframe": k.start, "removed": had}));
    };
    let base = match (change, k.sound.clone()) {
        // Another sound starts whole: the points belonged to the one before.
        (Some(id), Some(cur)) if id != cur.sound => FrameSound { sound: id, in_frames: 0, out_frames: None, offset_frames: 0, ..cur },
        (Some(_), Some(cur)) => cur,
        (Some(id), None) => FrameSound::new(id),
        (None, Some(cur)) => cur,
        (None, None) => return Err(EngineError::State(format!("the keyframe at frame {} has no sound; pass \"sound\"", k.start + 1))),
    };
    let snd = sounds.iter().find(|x| x.id == base.sound).map(|x| &**x);
    let fs = apply_settings(p, base, snd, &heard)?;
    let (in_sec, out_sec, offset_sec) = trim_json(&fs, snd);
    let out = json!({"keyframe": k.start, "sound": fs.sound.0, "sync": fs.sync.key(), "repeat": fs.repeat, "loop": fs.looping, "in_sec": in_sec, "out_sec": out_sec, "offset_sec": offset_sec, "effect": fs.effect.key(), "envelope": envelope_json(&fs.effect)});
    k.sound = Some(fs);
    Ok(out)
}

/// The volumes (left, right) an envelope of `pts` (in time order, not empty) has at `t`:
/// straight lines between its points, level outside them, as the mixer plays it.
fn level_at(pts: &[EnvelopePoint], t: f64) -> (f32, f32) {
    let i = pts.partition_point(|p| p.at <= t);
    match (i.checked_sub(1).and_then(|j| pts.get(j)), pts.get(i)) {
        (Some(a), Some(b)) if b.at > a.at => {
            let x = (t - a.at) / (b.at - a.at);
            (anicraft_doc::audio::mix::lerp(a.left, b.left, x), anicraft_doc::audio::mix::lerp(a.right, b.right, x))
        }
        (Some(a), _) => (a.left, a.right),
        (None, Some(b)) => (b.left, b.right),
        (None, None) => (1.0, 1.0),
    }
}

/// An envelope cut at `t` seconds: the points up to the cut, and the points after it counted
/// from the cut. Each half gets a point at the cut holding the volume there, unless nothing
/// lies beyond it (an envelope is level outside its points), so neither grows past
/// [`MAX_ENVELOPE_POINTS`].
fn split_points(pts: &[EnvelopePoint], t: f64) -> (Vec<EnvelopePoint>, Vec<EnvelopePoint>) {
    let (l, r) = level_at(pts, t);
    let mut before: Vec<EnvelopePoint> = pts.iter().filter(|p| p.at < t).copied().collect();
    let mut after: Vec<EnvelopePoint> = pts.iter().filter(|p| p.at > t).map(|p| EnvelopePoint::new(p.at - t, p.left, p.right)).collect();
    if before.is_empty() || before.len() < pts.len() {
        before.push(EnvelopePoint::new(t, l, r));
    }
    if after.is_empty() || after.len() < pts.len() {
        after.insert(0, EnvelopePoint::new(0.0, l, r));
    }
    (clean_points(&before), clean_points(&after))
}

/// Split Audio (ADR 0140, #502): the Stream sound playing at the frame is cut there. A
/// keyframe is made at the frame (holding what the frame showed, as F6 does), and its sound
/// carries on from where the first half stops, so the movie sounds as before and each half can
/// then be moved, trimmed or faded alone.
///
/// A sound played once is cut by its points: the first half's out point and the second half's
/// in point are the cut. A sound that repeats or loops can't end part-way through a play by
/// its points, so the first half stays as it is (its span ends it at the cut) and the second
/// half starts part-way into a play ([`FrameSound::offset_frames`]) with the repeats that were
/// left. An effect is divided: each half gets the points of its own stretch.
fn split(s: &mut Session, p: &Value) -> Result<Value> {
    let (lid, frame) = target(s, p)?;
    let lid = lid.unwrap_or(s.layer);
    let fps = s.doc.stage.fps;
    let rest = s.doc.frame_count().saturating_sub(s.doc.scene_start(s.scene));
    let layer = s.timeline().layer(lid).ok_or_else(|| EngineError::State(format!("no layer with id {}", lid.0)))?;
    let k = layer.keyframe_at(frame).ok_or_else(|| EngineError::State(format!("frame {} is empty on this layer", frame + 1)))?;
    let fs = k.sound.clone().filter(|f| f.sync != SoundSync::Stop).ok_or_else(|| EngineError::State(format!("the keyframe at frame {} has no sound to split: put the playhead on a layer's sound", k.start + 1)))?;
    if fs.sync != SoundSync::Stream {
        return Err(EngineError::State(format!("Split Audio cuts Stream sounds: this one's Sync is {}, so it plays on whatever its frames do. Set Sync to Stream first", fs.sync.label())));
    }
    if frame == k.start {
        return Err(EngineError::State("the sound starts on this frame: move the playhead to where it should be cut".into()));
    }
    let snd = s.doc.sound(fs.sound).cloned().ok_or_else(|| EngineError::State("the keyframe's sound is no longer in the library".into()))?;
    let (start, duration) = (k.start, k.duration);
    let rate = snd.rate.max(1);
    let (first, len) = fs.window(snd.frames);
    if len == 0 {
        return Err(EngineError::State("the sound's in and out points leave nothing to split".into()));
    }
    // Where the cut falls: frames of the sound from where it is first heard, and seconds.
    let cut = frame_start(u64::from(frame - start), fps, rate);
    let cut_sec = cut as f64 / f64::from(rate);
    let at = fs.offset(snd.frames).saturating_add(cut);
    let plays = if fs.looping { u64::MAX } else { u64::from(fs.repeat.clamp(1, MAX_REPEAT)) };
    if at / len >= plays {
        return Err(EngineError::State(format!("the sound has ended by frame {}: there is nothing to split there", frame + 1)));
    }
    let (mut a, mut b) = (fs.clone(), fs.clone());
    if fs.looping {
        b.offset_frames = at % len;
    } else if plays == 1 {
        a.out_frames = Some(first + at);
        (b.in_frames, b.offset_frames) = (first + at, 0);
    } else {
        b.repeat = u32::try_from(plays - at / len).unwrap_or(1);
        b.offset_frames = at % len;
    }
    // The effect over the time the sound was heard, as points; one point is a level that both
    // halves keep as it is.
    let pts = fs.effect.points(fs.heard_seconds(&snd, duration, rest.saturating_sub(start), fps));
    if pts.len() > 1 {
        let (before, after) = split_points(&pts, cut_sec);
        (a.effect, b.effect) = (SoundEffect::Custom(before), SoundEffect::Custom(after));
    }
    let layer = s.layer_mut(Some(lid))?;
    crate::cmds_timeline::insert_keyframe_at(layer, frame, true)?;
    for (at, fs) in [(start, a), (frame, b.clone())] {
        if let Some(k) = layer.keyframe_starting_at(at).and_then(|i| layer.keyframe_mut(i)) {
            k.sound = Some(fs);
        }
    }
    let (in_sec, out_sec, offset_sec) = trim_json(&b, Some(&snd));
    Ok(json!({"layer": lid.0, "first": {"keyframe": start, "duration": frame - start}, "second": {"keyframe": frame, "duration": start + duration - frame, "repeat": b.repeat, "loop": b.looping, "in_sec": in_sec, "out_sec": out_sec, "offset_sec": offset_sec}, "cut_sec": cut_sec}))
}

/// A custom effect's points as `[{at, left, right}…]` (`null` for the presets).
fn envelope_json(e: &SoundEffect) -> Value {
    match e {
        SoundEffect::Custom(p) => Value::Array(p.iter().map(|p| json!({"at": p.at, "left": p.left, "right": p.right})).collect()),
        _ => Value::Null,
    }
}

/// Mute or unmute a layer's sounds (and those in the symbols on it).
fn toggle_mute(s: &mut Session, p: &Value) -> Result<Value> {
    let layer = s.layer_mut(opt_u64(p, "layer")?.map(anicraft_doc::LayerId))?;
    layer.muted = !layer.muted;
    Ok(json!({"layer": layer.id.0, "muted": layer.muted, "volume": layer.volume}))
}

/// Layer Volume: the volume of a layer's sounds, and whether they are muted.
fn set_volume(s: &mut Session, p: &Value) -> Result<Value> {
    let volume = opt_f32(p, "volume")?;
    if volume.is_some_and(|v| !(0.0..=1.0).contains(&v)) {
        return Err(EngineError::Param("param 'volume' must be between 0 and 1".into()));
    }
    let muted = opt_bool(p, "muted")?;
    if volume.is_none() && muted.is_none() {
        return Err(EngineError::Param("pass 'volume' (0–1), 'muted' or both".into()));
    }
    let layer = s.layer_mut(opt_u64(p, "layer")?.map(anicraft_doc::LayerId))?;
    if layer.kind == LayerKind::Folder {
        return Err(EngineError::State(format!("'{}' is a folder; set the volume of the layers in it", layer.name)));
    }
    if let Some(v) = volume {
        layer.volume = v;
    }
    if let Some(m) = muted {
        layer.muted = m;
    }
    Ok(json!({"layer": layer.id.0, "volume": layer.volume, "muted": layer.muted}))
}

/// Keyframes in `tl` that use sound `id`.
pub fn uses_in(tl: &Timeline, id: SoundId) -> usize {
    tl.layers.iter().map(|l| l.keyframes.iter().filter(|k| k.sound.as_ref().is_some_and(|f| f.sound == id)).count()).sum()
}

/// Takes sound `id` off every keyframe of `tl`, touching (un-sharing) only those keyframes.
fn strip(tl: &mut Timeline, id: SoundId) {
    for l in tl.layers.iter_mut().filter(|l| l.keyframes.iter().any(|k| k.sound.as_ref().is_some_and(|f| f.sound == id))) {
        let l = Arc::make_mut(l);
        for k in l.keyframes.iter_mut().filter(|k| k.sound.as_ref().is_some_and(|f| f.sound == id)) {
            Arc::make_mut(k).sound = None;
        }
    }
}

fn delete(s: &mut Session, p: &Value) -> Result<Value> {
    let id = sound_param(s, p)?;
    let mut used = 0;
    for scene in &mut s.doc.scenes {
        let n = uses_in(&scene.timeline, id);
        if n > 0 {
            used += n;
            strip(&mut Arc::make_mut(scene).timeline, id);
        }
    }
    for sym in &mut s.doc.library {
        if uses_in(&sym.timeline, id) > 0 {
            strip(&mut Arc::make_mut(sym).timeline, id);
        }
    }
    s.doc.sounds.retain(|x| x.id != id);
    Ok(json!({"deleted": id.0, "keyframes": used}))
}

fn rename(s: &mut Session, p: &Value) -> Result<Value> {
    let id = sound_param(s, p)?;
    let name: String = str_req(p, "name")?.trim().chars().take(128).collect();
    if name.is_empty() {
        return Err(EngineError::Param("a sound needs a name".into()));
    }
    if let Some(snd) = s.doc.sounds.iter_mut().find(|x| x.id == id) {
        Arc::make_mut(snd).name = name.clone();
    }
    Ok(json!({"sound": id.0, "name": name}))
}

/// Mix a stretch of output frames to a WAV file in blocks (memory stays bounded however long
/// the movie is). Written beside the target, then renamed. Returns the bytes written.
pub(crate) fn write_mix(path: &Path, voices: &[Voice], rate: u32, from: u64, to: u64, bits: wav::Bits) -> Result<u64> {
    use std::io::Write;
    let frames = to.saturating_sub(from);
    let header = wav::header(rate, 2, bits, frames).ok_or_else(|| EngineError::Param("that much audio does not fit in a WAV file (4 GB); lower 'rate' or the frame range".into()))?;
    let tmp = path.with_extension(format!("{}.wav.tmp", crate::vfs::random_suffix()));
    // Registered while it may exist, so an interrupted process removes the staging
    // file too, not only the file it was staging for (#1097).
    let _staged_registered = crate::temp_files::register(&tmp);
    // Staging for one of AniCraft's own temporary files is its own too (ADR 0124).
    let _own = crate::access::is_own(path).then(|| crate::access::own(&tmp));
    let result = (|| -> Result<u64> {
        let mut f = crate::vfs::Writer::create_new(&tmp)?;
        f.write_all(&header)?;
        const BLOCK: u64 = 65_536;
        let mut buf = vec![0f32; BLOCK as usize * 2];
        let mut bytes = Vec::new();
        let mut at = from;
        while at < to {
            let n = (to - at).min(BLOCK) as usize;
            let out = buf.get_mut(..n * 2).unwrap_or_default();
            mix(voices, rate, anicraft_doc::audio::MixOptions::default(), at, out);
            bytes.clear();
            wav::append(&mut bytes, out, bits);
            f.write_all(&bytes)?;
            at += n as u64;
        }
        f.finish()?;
        Ok(header.len() as u64 + frames * 2 * u64::from(match bits {
            wav::Bits::Int16 => 2u8,
            wav::Bits::Int24 => 3,
            wav::Bits::Float32 => 4,
        }))
    })();
    match result {
        Ok(n) => {
            crate::vfs::rename(&tmp, path)?;
            Ok(n)
        }
        Err(e) => {
            let _ = crate::vfs::remove_file(&tmp);
            Err(e)
        }
    }
}

/// Output frames `from..to` of movie frames `first..=last` at `rate`.
pub(crate) fn movie_span(s: &Session, first: u32, last: u32, rate: u32) -> (u64, u64) {
    let fps = s.doc.stage.fps;
    (frame_start(u64::from(first), fps, rate), frame_start(u64::from(last) + 1, fps, rate))
}

/// The voices of movie frames `first..=last` as heard playing from `first` (event sounds that
/// began earlier are left out; stream sounds join mid-way), and their output frame span.
pub(crate) fn soundtrack(s: &Session, first: u32, last: u32, rate: u32) -> (Vec<Voice>, u64, u64) {
    let mut voices = sound::voices(&s.doc, rate);
    let (a, b) = movie_span(s, first, last, rate);
    voices.retain(|v| (v.kind == anicraft_doc::audio::VoiceKind::Stream || v.at >= a) && v.at < b && v.end > a);
    (voices, a, b)
}

/// A soundtrack WAV in the temp folder (for ffmpeg), removed when dropped.
pub(crate) struct TempTrack {
    pub path: PathBuf,
    own: crate::access::Own,
    _registered: crate::temp_files::Registered,
}

impl Drop for TempTrack {
    fn drop(&mut self) {
        let _ = crate::vfs::remove_file(self.own.path());
    }
}

/// The soundtrack of movie frames `first..=last` as a 48 kHz 16-bit WAV in the temp folder.
pub(crate) fn temp_track(s: &Session, first: u32, last: u32) -> Result<TempTrack> {
    const RATE: u32 = 48_000;
    let file = std::env::temp_dir().join(format!("anicraft-track-{}-{}.wav", std::process::id(), crate::vfs::random_suffix()));
    // AniCraft's own file: allowed whatever the automation roots are (ADR 0124).
    let own = crate::access::own(&file);
    let track = TempTrack { path: file.clone(), own, _registered: crate::temp_files::register(&file) };
    let (voices, a, b) = soundtrack(s, first, last, RATE);
    write_mix(&track.path, &voices, RATE, a, b, wav::Bits::Int16)?;
    Ok(track)
}

/// Export Audio: the movie's soundtrack, as heard playing it from the first frame of the range
/// (event sounds that started earlier are not included), as a stereo WAV.
fn export_audio(s: &mut Session, p: &Value) -> Result<Value> {
    let path = PathBuf::from(str_req(p, "path")?);
    let ext = path.extension().and_then(|e| e.to_str()).map(str::to_ascii_lowercase);
    if !matches!(ext.as_deref(), Some("wav" | "wave")) {
        return Err(EngineError::Param("audio goes to a .wav file".into()));
    }
    let rate = opt_u32(p, "rate")?.unwrap_or(44_100);
    if !(8_000..=192_000).contains(&rate) {
        return Err(EngineError::Param("param 'rate' must be between 8000 and 192000".into()));
    }
    let bits = match opt_u32(p, "bits")?.unwrap_or(16) {
        16 => wav::Bits::Int16,
        24 => wav::Bits::Int24,
        32 => wav::Bits::Float32,
        _ => return Err(EngineError::Param("param 'bits' must be 16, 24 or 32 (float)".into())),
    };
    let last = s.doc.frame_count().saturating_sub(1);
    let first = opt_u32(p, "from")?.unwrap_or(0).min(last);
    let to = opt_u32(p, "to")?.unwrap_or(last).min(last);
    if to < first {
        return Err(EngineError::Param("'to' must not be before 'from'".into()));
    }
    let (voices, a, b) = soundtrack(s, first, to, rate);
    let bytes = write_mix(&path, &voices, rate, a, b, bits)?;
    Ok(json!({"written": path.display().to_string(), "bytes": bytes, "rate": rate, "seconds": (b - a) as f64 / f64::from(rate), "frames": to - first + 1, "sounds": voices.len()}))
}

#[cfg(test)]
pub(crate) fn test_wav(rate: u32, samples: &[f32]) -> Vec<u8> {
    wav::encode(rate, 1, samples, wav::Bits::Int16)
}
