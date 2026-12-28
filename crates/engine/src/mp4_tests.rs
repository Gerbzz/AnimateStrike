//! Export Video's MP4 routes (ADR 0149), read back from the files they write.

use super::*;
use serde_json::json;

fn run(s: &mut Session, id: &str, p: Value) -> Value {
    match s.execute(id, &p) {
        Ok(v) => v,
        Err(e) => panic!("{id} {p}: {e}"),
    }
}

/// A scratch folder for video tests, removed when dropped.
struct VideoDir(std::path::PathBuf);

impl VideoDir {
    fn new(tag: &str) -> VideoDir {
        let dir = std::env::temp_dir().join(format!("anicraft-mp4-{tag}-{}-{}", std::process::id(), crate::vfs::random_suffix()));
        std::fs::create_dir_all(&dir).unwrap();
        VideoDir(dir)
    }
    fn path(&self, name: &str) -> String {
        self.0.join(name).display().to_string()
    }
    fn names(&self) -> Vec<String> {
        std::fs::read_dir(&self.0).unwrap().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect()
    }
}

impl Drop for VideoDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Export Video on a computer with no ffmpeg at all.
fn export_without_ffmpeg(s: &mut Session, dir: &VideoDir, p: Value) -> crate::Result<Value> {
    crate::cmds_file::export_video_with(s, &p, dir.0.join("no-such-ffmpeg").as_os_str())
}

/// A movie with an odd stage, `frames` frames long, with a one-second tone when `sound`.
fn video_movie(dir: &VideoDir, fps: f32, frames: u32, sound: bool) -> Session {
    let mut s = Session::default();
    run(&mut s, "file.new", json!({"width": 63, "height": 47, "fps": fps}));
    if sound {
        let tone: Vec<f32> = (0..8_000).map(|i| (i as f32 * 0.4).sin() * 0.5).collect();
        std::fs::write(dir.0.join("tone.wav"), crate::cmds_sound::test_wav(8_000, &tone)).unwrap();
        let v = run(&mut s, "file.import_to_library", json!({"path": dir.path("tone.wav")}));
        run(&mut s, "sound.place", json!({"sound": v["sound"], "frame": 0, "sync": "stream"}));
    }
    if frames > 1 {
        run(&mut s, "timeline.insert_frame", json!({"frame": frames - 1}));
    }
    assert_eq!(s.doc.frame_count(), frames);
    s
}

#[test]
fn mp4_export_needs_no_ffmpeg_and_reads_back() {
    use craft_media::isobmff::{ColorInfo, TrackKind, open};
    let dir = VideoDir::new("read");
    for (name, fps, frames, sound) in [("a.mp4", 24.0, 30, true), ("b.m4v", 29.97, 11, false), ("c.mov", 12.0, 1, true)] {
        let mut s = video_movie(&dir, fps, frames, sound);
        let v = export_without_ffmpeg(&mut s, &dir, json!({"path": dir.path(name)})).unwrap();
        assert_eq!((v["encoder"].as_str(), v["audio"].as_bool(), v["frames"].as_u64()), (Some("built-in"), Some(sound), Some(u64::from(frames))), "{name}");
        let bytes = std::fs::read(dir.0.join(name)).unwrap();
        let file = open(bytes.as_slice()).unwrap();
        assert_eq!(file.tracks.len(), 1 + usize::from(sound), "{name}");
        let video = file.tracks.iter().find(|t| t.kind == TrackKind::Video).unwrap();
        assert_eq!(video.samples.len() as u32, frames, "{name}");
        let params = video.entries[0].video.as_ref().unwrap();
        assert_eq!((params.width, params.height), (64, 48), "{name}: odd sizes are padded to even");
        assert_eq!(params.color, Some(ColorInfo::Nclx { primaries: 1, transfer: 1, matrix: 1, full_range: false }), "{name}");
        let seconds = f64::from(frames) / f64::from(fps);
        for t in &file.tracks {
            let played: u64 = t.edits.iter().map(|e| e.segment_duration).sum();
            assert!((played as f64 / f64::from(file.timescale) - seconds).abs() < 0.001, "{name}: every track lasts {seconds} s, not {played}");
        }
        // The brand names the container: QuickTime for .mov.
        assert_eq!(&bytes[8..12] == b"qt  ", name.ends_with(".mov"), "{name}: {:?}", &bytes[4..12]);
        // AAC needs the packet before each one, which the track says.
        if let Some(a) = file.tracks.iter().find(|t| t.kind == TrackKind::Audio) {
            let roll = a.sample_groups.iter().find(|g| g.grouping_type.0 == *b"roll");
            assert!(roll.is_some_and(|g| g.descriptions.first().is_some_and(|d| d == &(-1i16).to_be_bytes())), "{name}: {:?}", a.sample_groups);
        }
        // The index is ahead of the pictures and sound.
        let at = |b: &[u8; 4]| bytes.windows(4).position(|w| w == b).unwrap();
        assert!(at(b"moov") < at(b"mdat"), "{name}");
    }
    // `audio` off leaves the sound out.
    let mut s = video_movie(&dir, 24.0, 4, true);
    let v = export_without_ffmpeg(&mut s, &dir, json!({"path": dir.path("quiet.mp4"), "audio": false})).unwrap();
    let file = open(std::fs::read(dir.0.join("quiet.mp4")).unwrap().as_slice()).unwrap();
    assert_eq!((v["audio"].as_bool(), file.tracks.len()), (Some(false), 1));
}

#[test]
fn mp4_sound_is_stored_beside_its_pictures() {
    let dir = VideoDir::new("interleave");
    let mut s = video_movie(&dir, 24.0, 72, true);
    export_without_ffmpeg(&mut s, &dir, json!({"path": dir.path("i.mp4")})).unwrap();
    let file = craft_media::isobmff::open(std::fs::read(dir.0.join("i.mp4")).unwrap().as_slice()).unwrap();
    // Every sample in the order it is stored, with the second of the movie it belongs to.
    let mut samples: Vec<(u64, usize, f64)> = Vec::new();
    for (track, t) in file.tracks.iter().enumerate() {
        let mut ticks = 0u64;
        for x in &t.samples {
            samples.push((x.offset, track, ticks as f64 / f64::from(t.timescale)));
            ticks += u64::from(x.duration);
        }
    }
    samples.sort_by_key(|x| x.0);
    let mut latest = [0f64; 2];
    for (_, track, at) in samples {
        latest[track] = at;
        assert!((latest[0] - latest[1]).abs() < 0.5, "the tracks are {latest:?} seconds in at one place in the file");
    }
}

#[test]
fn mp4_keyframes_are_at_most_two_seconds_apart() {
    let dir = VideoDir::new("keys");
    let (fps, frames) = (6.0, 40);
    let mut s = video_movie(&dir, fps, frames, false);
    export_without_ffmpeg(&mut s, &dir, json!({"path": dir.path("k.mp4")})).unwrap();
    let file = craft_media::isobmff::open(std::fs::read(dir.0.join("k.mp4")).unwrap().as_slice()).unwrap();
    let samples = &file.tracks[0].samples;
    let mut keys: Vec<usize> = samples.iter().enumerate().filter(|(_, s)| s.is_sync).map(|(i, _)| i).collect();
    assert_eq!(keys.first(), Some(&0));
    keys.push(samples.len());
    assert!(keys.windows(2).all(|k| (k[1] - k[0]) as f32 / fps <= 2.0), "{keys:?}");
}

#[test]
fn mp4_export_cancelled_leaves_the_existing_file() {
    let dir = VideoDir::new("cancel");
    let mut s = video_movie(&dir, 24.0, 20, true);
    std::fs::write(dir.0.join("kept.mp4"), b"keep-me-intact").unwrap();
    let before = dir.names().len();
    let stop = std::sync::Arc::new(crate::publish::Control::default());
    stop.cancel();
    s.job = Some(stop);
    let e = export_without_ffmpeg(&mut s, &dir, json!({"path": dir.path("kept.mp4"), "confirm": true}));
    assert!(matches!(e, Err(EngineError::Cancelled)), "{e:?}");
    assert_eq!(std::fs::read(dir.0.join("kept.mp4")).unwrap(), b"keep-me-intact");
    assert_eq!(dir.names().len(), before, "no temporary file: {:?}", dir.names());
}

#[test]
fn mp4_cancelled_partway_keeps_the_file_and_a_finished_one_replaces_it() {
    let dir = VideoDir::new("partway");
    let mut s = video_movie(&dir, 24.0, 40, true);
    std::fs::write(dir.0.join("kept.mp4"), b"keep-me-intact").unwrap();
    // A second name for the same file: writing into it, not replacing it, would change both.
    std::fs::hard_link(dir.0.join("kept.mp4"), dir.0.join("link.mp4")).unwrap();
    let before = dir.names().len();
    let stop = std::sync::Arc::new(crate::publish::Control::default());
    stop.cancel_at(9);
    s.job = Some(stop.clone());
    let p = json!({"path": dir.path("kept.mp4"), "confirm": true});
    let e = export_without_ffmpeg(&mut s, &dir, p.clone());
    assert!(matches!(e, Err(EngineError::Cancelled)), "{e:?}");
    let done = stop.progress().0;
    assert!(done > 8 && done < 40, "cancelled partway, after {done} frames");
    assert_eq!(std::fs::read(dir.0.join("kept.mp4")).unwrap(), b"keep-me-intact");
    assert_eq!(dir.names().len(), before, "no temporary file: {:?}", dir.names());
    s.job = None;
    export_without_ffmpeg(&mut s, &dir, p).unwrap();
    assert_ne!(std::fs::read(dir.0.join("kept.mp4")).unwrap(), b"keep-me-intact");
    assert_eq!(std::fs::read(dir.0.join("link.mp4")).unwrap(), b"keep-me-intact", "the old file was replaced, not written over");
}

#[test]
fn oversized_mp4_without_ffmpeg_is_refused_and_writes_nothing() {
    let dir = VideoDir::new("big");
    let mut s = Session::default();
    run(&mut s, "file.new", json!({"width": 1280, "height": 720, "fps": 240}));
    let e = export_without_ffmpeg(&mut s, &dir, json!({"path": dir.path("big.mp4"), "scale": 4})).unwrap_err().to_string();
    assert!(e.contains("lower 'scale'") && e.contains("built-in encoder takes"), "{e}");
    assert!(dir.names().is_empty(), "{:?}", dir.names());
}

/// Past the renderer's largest frame, or H.264's longest side, no ffmpeg can help, so none is
/// promised.
#[test]
fn a_frame_no_route_can_make_is_refused_without_mentioning_ffmpeg() {
    let dir = VideoDir::new("never");
    for (w, h, scale, name) in [(1280, 720, 8, "8k.mp4"), (1280, 720, 8, "8k.webm"), (16_384, 100, 2, "wide.mp4")] {
        let mut s = Session::default();
        run(&mut s, "file.new", json!({"width": w, "height": h}));
        let e = export_without_ffmpeg(&mut s, &dir, json!({"path": dir.path(name), "scale": scale})).unwrap_err().to_string();
        assert!(e.contains("lower 'scale'") && !e.contains("ffmpeg"), "{name}: {e}");
    }
    assert!(dir.names().is_empty(), "{:?}", dir.names());
}

/// Where there is an ffmpeg: a video more than the built-in encoder takes goes to it. Two frames
/// of 1080p at 240 fps and crf 1 are over the encoder's bitrate guess, and quick to make.
#[test]
fn an_mp4_beyond_the_built_in_encoder_is_made_by_ffmpeg() {
    let program = std::env::var("ANICRAFT_FFMPEG").unwrap_or_else(|_| "ffmpeg".into());
    if !std::process::Command::new(&program).arg("-version").output().is_ok_and(|o| o.status.success()) {
        eprintln!("no ffmpeg here: the fallback for a large video is not checked");
        return;
    }
    let dir = VideoDir::new("beyond");
    let mut s = Session::default();
    run(&mut s, "file.new", json!({"width": 1920, "height": 1080, "fps": 240}));
    run(&mut s, "timeline.insert_frame", json!({"frame": 1}));
    let v = run(&mut s, "file.export_video", json!({"path": dir.path("big.mp4"), "crf": 1}));
    assert_eq!((v["encoder"].as_str(), v["frames"].as_u64()), (Some("ffmpeg"), Some(2)));
    assert!(v["bytes"].as_u64().is_some_and(|b| b > 0));
}

/// A movie whose every frame is new noise: no encoder settings can make it cheap.
fn busy_movie(frames: u32) -> Session {
    let mut s = Session::default();
    run(&mut s, "file.new", json!({"width": 128, "height": 96, "fps": 12}));
    let mut seed = 7u32;
    let mut next = |n: u32| {
        seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12_345);
        (seed >> 16) % n
    };
    for frame in 0..frames {
        if frame > 0 {
            run(&mut s, "timeline.insert_blank_keyframe", json!({"frame": frame}));
        }
        run(&mut s, "timeline.goto", json!({"frame": frame}));
        for _ in 0..150 {
            let fill = format!("#{:06x}", next(1 << 16) * 251);
            run(&mut s, "draw.rect", json!({"x": next(120), "y": next(88), "w": 4 + next(8), "h": 4 + next(8), "fill": fill, "stroke": null}));
        }
    }
    assert_eq!(s.doc.frame_count(), frames);
    s
}

#[test]
fn encoder_settings_reach_the_built_in_mp4() {
    use craft_media::isobmff::{CodecConfig, open};
    let dir = VideoDir::new("settings");
    let mut s = busy_movie(18);
    let mut export = |name: &str, extra: Value| -> (Value, Vec<u8>) {
        let mut p = json!({"path": dir.path(name)});
        p.as_object_mut().unwrap().extend(extra.as_object().unwrap().clone());
        let v = export_without_ffmpeg(&mut s, &dir, p).unwrap();
        assert_eq!(v["encoder"], "built-in", "{name}");
        (v, std::fs::read(dir.0.join(name)).unwrap())
    };
    let profile = |file: &[u8]| match &open(file).unwrap().tracks[0].entries[0].codec {
        CodecConfig::Avc(c) => c.profile,
        other => panic!("{other:?}"),
    };
    let (plain, default) = export("plain.mp4", json!({}));
    let crf = plain["encoding"]["crf"].as_u64().unwrap();
    assert_eq!((plain["encoding"]["h264_profile"].as_str(), plain["encoding"]["keyframe_interval"].as_u64()), (Some("high"), Some(24)), "two seconds at 12 fps");
    // The H.264 numbers for Baseline, Main and High.
    for (name, idc) in [("baseline", 66), ("main", 77), ("high", 100)] {
        let (v, file) = export(&format!("{name}.mp4"), json!({"h264_profile": name}));
        assert_eq!((profile(&file), v["encoding"]["h264_profile"].as_str()), (idc, Some(name)));
    }
    assert_eq!(profile(&default), 100);
    let (v, file) = export("often.mp4", json!({"keyframe_interval": 5}));
    assert_eq!(v["encoding"]["keyframe_interval"], 5);
    let samples = &open(file.as_slice()).unwrap().tracks[0].samples;
    let mut keys: Vec<usize> = samples.iter().enumerate().filter(|(_, s)| s.is_sync).map(|(i, _)| i).collect();
    keys.push(samples.len());
    assert!(keys.windows(2).all(|k| k[1] - k[0] <= 5), "{keys:?}");
    let (v, fine) = export("fine.mp4", json!({"crf": crf - 10}));
    assert_eq!(v["encoding"]["crf"], crf - 10);
    assert!(fine.len() > default.len(), "{} {}", fine.len(), default.len());
    let (v, limited) = export("limited.mp4", json!({"max_bitrate": 100}));
    assert_eq!((&v["encoding"]["crf"], v["encoding"]["max_bitrate"].as_u64()), (&Value::Null, Some(100)));
    assert!(limited.len() < default.len() / 2, "{} {}", limited.len(), default.len());
}

#[test]
fn settings_the_built_in_encoder_lacks_need_ffmpeg() {
    let dir = VideoDir::new("lacks");
    let mut s = video_movie(&dir, 24.0, 2, false);
    for (extra, says) in [
        (json!({"crf": 0}), "crf"),
        (json!({"crf": 20, "max_bitrate": 800}), "max_bitrate"),
        (json!({"h264_profile": "high422"}), "high422"),
        (json!({"h264_profile": "high444"}), "high444"),
        (json!({"pixel_format": "yuv422p"}), "yuv422p"),
        (json!({"pixel_format": "yuv444p"}), "yuv444p"),
    ] {
        let mut p = json!({"path": dir.path("a.mp4")});
        p.as_object_mut().unwrap().extend(extra.as_object().unwrap().clone());
        let e = export_without_ffmpeg(&mut s, &dir, p).unwrap_err().to_string();
        assert!(e.contains(says) && e.contains("built-in") && e.contains("Setting up ffmpeg"), "{extra}: {e}");
        assert!(dir.names().is_empty(), "{extra}: {:?}", dir.names());
    }
}

/// Where there is an ffmpeg: its MP4 keeps the colour detail asked for, converted and tagged.
#[test]
fn ffmpeg_mp4_keeps_the_pixel_format_and_colour_tags() {
    use craft_media::isobmff::{ColorInfo, open};
    let program = std::env::var("ANICRAFT_FFMPEG").unwrap_or_else(|_| "ffmpeg".into());
    if !std::process::Command::new(&program).arg("-version").output().is_ok_and(|o| o.status.success()) {
        eprintln!("no ffmpeg here: the fallback's pixel formats are not checked");
        return;
    }
    let dir = VideoDir::new("pf");
    let mut s = video_movie(&dir, 24.0, 2, false);
    // The H.264 numbers for the High 4:2:2 and High 4:4:4 Predictive profiles.
    for (pixel_format, idc) in [("yuv422p", 122), ("yuv444p", 244)] {
        let name = format!("{pixel_format}.mp4");
        let v = run(&mut s, "file.export_video", json!({"path": dir.path(&name), "pixel_format": pixel_format}));
        assert_eq!((v["encoder"].as_str(), v["encoding"]["pixel_format"].as_str()), (Some("ffmpeg"), Some(pixel_format)));
        let bytes = std::fs::read(dir.0.join(&name)).unwrap();
        let file = open(bytes.as_slice()).unwrap();
        let entry = &file.tracks[0].entries[0];
        assert!(matches!(&entry.codec, craft_media::isobmff::CodecConfig::Avc(c) if c.profile == idc), "{pixel_format}: {:?}", entry.codec);
        assert_eq!(entry.video.as_ref().unwrap().color, Some(ColorInfo::Nclx { primaries: 1, transfer: 1, matrix: 1, full_range: false }), "{pixel_format}");
    }
}

#[test]
fn a_missing_ffmpeg_is_explained_for_the_way_it_was_wanted() {
    let dir = VideoDir::new("why");
    let mut s = video_movie(&dir, 24.0, 2, false);
    let webm = export_without_ffmpeg(&mut s, &dir, json!({"path": dir.path("a.webm")})).unwrap_err().to_string();
    assert!(webm.contains("export .mp4") && webm.contains("Setting up ffmpeg"), "{webm}");
    let named = s.execute("file.export_video", &json!({"path": dir.path("a.mp4"), "ffmpeg": dir.path("gone")})).unwrap_err().to_string();
    assert!(named.contains("built-in") && named.contains("Setting up ffmpeg"), "{named}");
    assert!(dir.names().is_empty(), "{:?}", dir.names());
}

#[test]
fn publish_keeps_a_saved_webm_name() {
    let mut s = Session::default();
    run(&mut s, "publish.settings_set", json!({"format": "video", "output": "old.webm"}));
    let v = run(&mut s, "publish.settings_get", json!({}));
    assert!(v.to_string().contains("old.webm"), "{v}");
}

/// Where there is an ffmpeg: the built-in encoder's file and ffmpeg's own both decode cleanly,
/// with the colours of the rendered frame up to the padded edge.
#[test]
fn mp4_colours_survive_both_routes() {
    let program = std::env::var("ANICRAFT_FFMPEG").unwrap_or_else(|_| "ffmpeg".into());
    if !std::process::Command::new(&program).arg("-version").output().is_ok_and(|o| o.status.success()) {
        eprintln!("no ffmpeg here: colours not compared");
        return;
    }
    let dir = VideoDir::new("colour");
    let mut s = video_movie(&dir, 24.0, 3, false);
    // Red, green, blue and grey quarters, out to the right and bottom edges.
    let areas = [(0, 0, "#ff0000"), (32, 0, "#00ff00"), (0, 24, "#0000ff"), (32, 24, "#808080")];
    for (x, y, fill) in areas {
        run(&mut s, "draw.rect", json!({"x": x, "y": y, "w": 32, "h": 24, "fill": fill, "stroke": null}));
    }
    let frame = anicraft_render::render_frame(&s.doc, 0, 1.0).unwrap().to_rgba8();
    for (name, route) in [("own.mp4", None), ("x264.mp4", Some(program.clone()))] {
        let mut p = json!({"path": dir.path(name)});
        if let Some(route) = &route {
            p["ffmpeg"] = json!(route);
        }
        let v = run(&mut s, "file.export_video", p);
        assert_eq!(v["encoder"], if route.is_some() { "ffmpeg" } else { "built-in" });
        let out = std::process::Command::new(&program)
            .args(["-v", "error", "-i", &dir.path(name), "-frames:v", "1", "-vf", "scale=in_color_matrix=bt709:in_range=tv", "-pix_fmt", "rgb24", "-f", "rawvideo", "-"])
            .output()
            .unwrap();
        assert!(out.status.success() && out.stderr.is_empty(), "{name}: {}", String::from_utf8_lossy(&out.stderr));
        assert_eq!(out.stdout.len(), 64 * 48 * 3, "{name}");
        // The middle of each area, and for our own file the last column and row of the picture as
        // rendered (ffmpeg pads with black, as it did before, which bleeds into the edge).
        let edges: &[(usize, usize)] = if route.is_none() { &[(62, 12), (16, 46)] } else { &[] };
        for &(x, y) in [(16, 12), (48, 12), (16, 36), (48, 36)].iter().chain(edges) {
            let want = &frame[(y * 63 + x) * 4..][..3];
            let got = &out.stdout[(y * 64 + x) * 3..][..3];
            assert!(want.iter().zip(got).all(|(a, b)| a.abs_diff(*b) <= 8), "{name} at {x},{y}: {got:?} is not {want:?}");
        }
        if route.is_none() {
            // The padded column and row repeat the edge.
            for (x, y, from) in [(63, 12, (62, 12)), (16, 47, (16, 46))] {
                let got = &out.stdout[(y * 64 + x) * 3..][..3];
                let edge = &out.stdout[(from.1 * 64 + from.0) * 3..][..3];
                assert!(got.iter().zip(edge).all(|(a, b)| a.abs_diff(*b) <= 8), "padding at {x},{y}: {got:?} is not {edge:?}");
            }
        }
    }
}

/// Where there is an ffmpeg: a range that starts partway through, longer than one batch of
/// frames, has each frame's own picture and both channels of the sound from that point.
#[test]
fn mp4_range_has_its_own_frames_and_stereo_sound() {
    let program = std::env::var("ANICRAFT_FFMPEG").unwrap_or_else(|_| "ffmpeg".into());
    if !std::process::Command::new(&program).arg("-version").output().is_ok_and(|o| o.status.success()) {
        eprintln!("no ffmpeg here: frames and sound not decoded");
        return;
    }
    let dir = VideoDir::new("range");
    let mut s = Session::default();
    run(&mut s, "file.new", json!({"width": 64, "height": 48, "fps": 12}));
    // Two different rising tones, so a shifted, swapped or missing channel shows.
    let tone = |i: usize, hz: f32| {
        let t = i as f32 / 48_000.0;
        (std::f32::consts::TAU * (hz + 120.0 * t) * t).sin() * 0.4
    };
    let stereo: Vec<f32> = (0..96_000).flat_map(|i| [tone(i, 330.0), tone(i, 550.0)]).collect();
    std::fs::write(dir.0.join("lr.wav"), anicraft_doc::audio::wav::encode(48_000, 2, &stereo, anicraft_doc::audio::wav::Bits::Int16)).unwrap();
    for frame in 0..24u32 {
        if frame > 0 {
            run(&mut s, "timeline.insert_blank_keyframe", json!({"frame": frame}));
        }
        run(&mut s, "timeline.goto", json!({"frame": frame}));
        let g = 8 + frame * 10;
        run(&mut s, "draw.rect", json!({"x": 0, "y": 0, "w": 64, "h": 48, "fill": format!("#{g:02x}{g:02x}{g:02x}"), "stroke": null}));
    }
    // The sound on a layer of its own: a picture's keyframe would end a stream sound.
    run(&mut s, "timeline.goto", json!({"frame": 0}));
    run(&mut s, "layer.new", json!({"name": "Sound"}));
    let v = run(&mut s, "file.import_to_library", json!({"path": dir.path("lr.wav")}));
    run(&mut s, "sound.place", json!({"sound": v["sound"], "frame": 0, "sync": "stream"}));
    assert_eq!(s.doc.frame_count(), 24);
    let (from, to) = (3, 21);
    run(&mut s, "file.export_video", json!({"path": dir.path("r.mp4"), "from": from, "to": to}));
    run(&mut s, "file.export_audio", json!({"path": dir.path("truth.wav"), "from": from, "to": to, "rate": 48_000}));
    let decode = |name: &str, args: &[&str]| -> Vec<u8> {
        let out = std::process::Command::new(&program).args(["-v", "error", "-i", &dir.path(name)]).args(args).arg("-").output().unwrap();
        assert!(out.status.success(), "{name}: {}", String::from_utf8_lossy(&out.stderr));
        out.stdout
    };
    let pictures = decode("r.mp4", &["-map", "0:v", "-vf", "scale=in_color_matrix=bt709:in_range=tv", "-pix_fmt", "rgb24", "-f", "rawvideo"]);
    let pictures: Vec<&[u8]> = pictures.chunks(64 * 48 * 3).collect();
    assert_eq!(pictures.len(), to - from + 1);
    for (k, picture) in pictures.iter().enumerate() {
        let want = anicraft_render::render_frame(&s.doc, (from + k) as u32, 1.0).unwrap().to_rgba8();
        let (got, want) = (picture[(24 * 64 + 32) * 3], want[(24 * 64 + 32) * 4]);
        assert!(got.abs_diff(want) <= 4, "picture {k} is {got}, frame {} is {want}", from + k);
    }
    let pcm = |name: &str| -> Vec<f32> { decode(name, &["-map", "0:a", "-f", "f32le", "-ac", "2"]).as_chunks::<4>().0.iter().map(|b| f32::from_le_bytes(*b)).collect() };
    let (got, want) = (pcm("r.mp4"), pcm("truth.wav"));
    // ffmpeg 6 plays the last AAC packet whole, in its own files too, where later ones stop where
    // the track does (its length is checked in `mp4_export_needs_no_ffmpeg_and_reads_back`).
    let extra = got.len().checked_sub(want.len());
    assert!(extra.is_some_and(|n| n < 1024 * 2), "{} samples for a range of {}", got.len(), want.len());
    for channel in 0..2 {
        let energy = |v: &mut dyn Iterator<Item = f32>| v.map(|x| x * x).sum::<f32>();
        let error = energy(&mut got.iter().zip(&want).skip(channel).step_by(2).map(|(a, b)| a - b));
        let signal = energy(&mut want.iter().skip(channel).step_by(2).copied());
        assert!(signal > 1.0 && error < signal / 20.0, "channel {channel}: error {error} against {signal}");
    }
}
