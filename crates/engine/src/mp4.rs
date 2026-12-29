//! Export Video's built-in route (ADR 0149): H.264 and AAC from craft-libs' own encoders, written
//! into MP4 or MOV with the index at the front. No program outside AniCraft is involved.

use crate::publish::{Control, tick};
use crate::{EngineError, Result};
use anicraft_doc::audio::{MixOptions, Voice, mix};
use anicraft_doc::publish::{VideoContainer, VideoEncoding, VideoProfile};
use craft_audio::aac;
use craft_media::isobmff::{AvcConfig, Brand, ColorInfo, Mp4Writer, SampleEntry, TrackConfig, WriteSample, WriterOptions};
use craft_video::h264::{Encoder, EncoderConfig, Error, Packet, PacketFormat, Preset, Profile, RateControl, YuvFrame};
use rayon::prelude::*;
use std::fs::File;
use std::path::Path;

/// Ticks of the video timescale in one frame: the frame rate is `fps × FRAME_TICKS` over this,
/// which keeps rates such as 29.97 to better than a millisecond an hour.
const FRAME_TICKS: u32 = 100_000;
const RATE: u32 = 48_000;
const BITRATE: u32 = 192_000;

/// The encoder's settings for a `width`×`height` picture (padded to even) at `fps` with `e`,
/// which has passed [`VideoEncoding::problem`]. The inner error says why this video needs ffmpeg
/// instead, and what to change to do without it.
pub(crate) fn config(width: u32, height: u32, fps: f32, e: &VideoEncoding) -> Result<std::result::Result<EncoderConfig, String>> {
    if let Some(why) = e.needs_ffmpeg() {
        return Ok(Err(why.message()));
    }
    let ticks = ((f64::from(fps) * f64::from(FRAME_TICKS)).round() as u32).max(1);
    let mut c = EncoderConfig::new(width.next_multiple_of(2), height.next_multiple_of(2), ticks, FRAME_TICKS);
    c.rate = match e.max_bitrate {
        // The limit is both the average aimed for and the most, over a two-second buffer.
        Some(kbps) => RateControl::Vbr { target_kbps: kbps, max_kbps: kbps },
        None => RateControl::Crf(e.crf.unwrap_or(VideoContainer::Mp4.default_crf()) as f32),
    };
    c.profile = match e.h264_profile {
        Some(VideoProfile::Baseline) => Profile::Baseline,
        Some(VideoProfile::Main) => Profile::Main,
        _ => Profile::High,
    };
    c.preset = Preset::Balanced;
    // Unless asked otherwise, keyframes at most 2 seconds apart.
    c.keyint = e.keyframe_interval.unwrap_or(ticks.saturating_mul(2) / FRAME_TICKS).max(1);
    c.format = PacketFormat::LengthPrefixed;
    c.writer = concat!("AniCraft ", env!("CARGO_PKG_VERSION")).into();
    match c.level_idc() {
        Ok(_) => Ok(Ok(c)),
        // The encoder fits size, rate and its cautious guess of the bitrate at this quality into
        // H.264 level 6.2.
        Err(Error::InvalidConfig(m)) if m.contains("level 6.2") => {
            let mut coarsest = c.clone();
            coarsest.rate = RateControl::Crf(51.0);
            let higher = if e.max_bitrate.is_none() && coarsest.level_idc().is_ok() { " or raise 'crf'" } else { "" };
            Ok(Err(format!(
                "a {width}×{height} video at {fps} fps is larger or faster than the built-in encoder takes at this quality: lower 'scale'{higher}"
            )))
        }
        Err(e) => Err(video_error(e)),
    }
}

fn video_error(e: Error) -> EngineError {
    EngineError::Format(format!("the built-in H.264 encoder failed: {e}"))
}

fn mux_error(e: craft_media::isobmff::Error) -> EngineError {
    match e {
        craft_media::isobmff::Error::Io(e) => EngineError::Io(e),
        e => EngineError::Format(format!("could not write the video file: {e}")),
    }
}

/// Full-range RGBA to BT.709 limited-range 4:2:0 planes (Y, Cb, Cr) of even size: an odd edge is
/// repeated, chroma is the mean of each 2×2 block, alpha is ignored (frames are opaque).
fn yuv420(rgba: &[u8], width: usize, height: usize) -> [Vec<u8>; 3] {
    let (pw, ph) = (width.next_multiple_of(2), height.next_multiple_of(2));
    let at = |x: usize, y: usize| -> [i32; 3] {
        let i = (y.min(height.saturating_sub(1)) * width + x.min(width.saturating_sub(1))) * 4;
        match rgba.get(i..) {
            Some([r, g, b, ..]) => [i32::from(*r), i32::from(*g), i32::from(*b)],
            _ => [0; 3],
        }
    };
    // 16.16 fixed point: the BT.709 weights scaled to 219 (luma) and 224 (chroma) levels.
    let dot = |k: [i32; 3], p: [i32; 3]| k[0] * p[0] + k[1] * p[1] + k[2] * p[2];
    let mut y = Vec::with_capacity(pw * ph);
    for row in 0..ph {
        y.extend((0..pw).map(|x| (16 + ((dot([11966, 40254, 4064], at(x, row)) + (1 << 15)) >> 16)) as u8));
    }
    let (mut u, mut v) = (Vec::with_capacity(pw * ph / 4), Vec::with_capacity(pw * ph / 4));
    for row in (0..ph).step_by(2) {
        for x in (0..pw).step_by(2) {
            let block = [at(x, row), at(x + 1, row), at(x, row + 1), at(x + 1, row + 1)];
            let sum = block.iter().fold([0; 3], |s, p| [s[0] + p[0], s[1] + p[1], s[2] + p[2]]);
            let c = |k: [i32; 3]| (128 + ((dot(k, sum) + (1 << 17)) >> 18)) as u8;
            u.push(c([-6596, -22188, 28784]));
            v.push(c([28784, -26145, -2639]));
        }
    }
    [y, u, v]
}

/// The sound track: mixed and encoded a block at a time, up to where the picture has got.
struct Sound {
    voices: Vec<Voice>,
    /// The movie's first output frame, and how many there are.
    start: u64,
    total: u64,
    mixed: u64,
    encoder: aac::Encoder,
    /// The last access unit, held back until the length is known.
    held: Option<Vec<u8>>,
    written: u64,
    track: Option<usize>,
}

impl Sound {
    fn new((voices, start, end): (Vec<Voice>, u64, u64)) -> Result<Sound> {
        let encoder = aac::Encoder::new(aac::EncoderConfig::cbr(RATE, 2, BITRATE))
            .map_err(|e| EngineError::Format(format!("the built-in AAC encoder failed: {e}")))?;
        Ok(Sound { voices, start, total: end.saturating_sub(start), mixed: 0, encoder, held: None, written: 0, track: None })
    }

    fn sample(&mut self, mux: &mut Mp4Writer<File>, data: &[u8], duration: u32) -> Result<()> {
        let track = match self.track {
            Some(t) => t,
            None => {
                let mut entry = SampleEntry::aac(self.encoder.audio_specific_config(), 2, RATE);
                if let craft_media::isobmff::CodecConfig::Aac(c) = &mut entry.codec {
                    c.avg_bitrate = BITRATE;
                }
                let mut track = TrackConfig::new(entry, RATE);
                // The edit list trims the encoder's priming; a packet decodes right only after the
                // one before it, and Apple's decoders need that said to honour the edit.
                track.media_start = Some(i64::from(self.encoder.priming_samples()));
                track.roll_distance = Some(-1);
                *self.track.insert(mux.add_track(track).map_err(mux_error)?)
            }
        };
        self.written += u64::from(duration);
        mux.write_sample(track, WriteSample { data, duration, composition_offset: 0, is_sync: true }).map_err(mux_error)
    }

    fn push(&mut self, mux: &mut Mp4Writer<File>, units: Vec<Vec<u8>>) -> Result<()> {
        for unit in units {
            if let Some(held) = self.held.replace(unit) {
                self.sample(mux, &held, 1024)?;
            }
        }
        Ok(())
    }

    /// Writes the sound up to output frame `until` of the movie.
    fn pump(&mut self, mux: &mut Mp4Writer<File>, until: u64) -> Result<()> {
        let until = until.min(self.total);
        let mut block = vec![0f32; 16_384 * 2];
        while self.mixed < until {
            let n = (until - self.mixed).min(16_384) as usize;
            let out = block.get_mut(..n * 2).unwrap_or_default();
            mix(&self.voices, RATE, MixOptions::default(), self.start + self.mixed, out);
            let channel = |c: usize| -> Vec<f32> { out.iter().skip(c).step_by(2).map(|v| v.clamp(-1.0, 1.0)).collect() };
            let units = self.encoder.encode(&[&channel(0), &channel(1)]);
            self.push(mux, units)?;
            self.mixed += n as u64;
        }
        Ok(())
    }

    fn finish(&mut self, mux: &mut Mp4Writer<File>) -> Result<()> {
        self.pump(mux, self.total)?;
        let units = self.encoder.flush();
        self.push(mux, units)?;
        if let Some(held) = self.held.take() {
            // The last packet ends where the movie does.
            let rest = (u64::from(self.encoder.priming_samples()) + self.total).saturating_sub(self.written);
            self.sample(mux, &held, rest.min(1024) as u32)?;
        }
        Ok(())
    }
}

/// The video track, added with its first packet, which says how far decoding runs ahead.
struct Picture {
    entry: SampleEntry,
    timescale: u32,
    track: Option<usize>,
}

impl Picture {
    fn write(&mut self, mux: &mut Mp4Writer<File>, packets: Vec<Packet>) -> Result<()> {
        for p in packets {
            let track = match self.track {
                Some(t) => t,
                None => {
                    let mut track = TrackConfig::new(self.entry.clone(), self.timescale);
                    track.media_start = Some(-p.dts);
                    *self.track.insert(mux.add_track(track).map_err(mux_error)?)
                }
            };
            let composition_offset =
                i32::try_from(p.pts - p.dts).map_err(|_| EngineError::Format("the video's timestamps are out of range".into()))?;
            mux.write_sample(track, WriteSample { data: &p.data, duration: FRAME_TICKS, composition_offset, is_sync: p.keyframe })
                .map_err(mux_error)?;
        }
        Ok(())
    }
}

/// Encodes `batches` of `width`×`height` RGBA frames, and `sound` (voices and their output frame
/// span at 48 kHz), into a new file at `path`. Returns the number of frames. The caller removes
/// the file on any error, cancel included.
pub(crate) fn write(
    path: &Path,
    config: EncoderConfig,
    mov: bool,
    (width, height): (u32, u32),
    sound: Option<(Vec<Voice>, u64, u64)>,
    batches: impl Iterator<Item = Result<Vec<Vec<u8>>>>,
    job: Option<&Control>,
) -> Result<u32> {
    let (even_w, even_h, timescale) = (config.width, config.height, config.fps_num);
    let mut encoder = Encoder::new(config).map_err(video_error)?;
    let avc = AvcConfig::parse(&encoder.avcc()).map_err(mux_error)?;
    let mut entry = SampleEntry::avc(avc, u16::try_from(even_w).unwrap_or(u16::MAX), u16::try_from(even_h).unwrap_or(u16::MAX));
    if let Some(v) = entry.video.as_mut() {
        v.color = Some(ColorInfo::Nclx { primaries: 1, transfer: 1, matrix: 1, full_range: false });
    }
    let mut picture = Picture { entry, timescale, track: None };
    let mut options = WriterOptions::new(if mov { Brand::Mov } else { Brand::Mp4 });
    options.movie_timescale = RATE;
    // Created under this guard, or not at all once interrupted, so the interruption sweep
    // always sees the file (#1097).
    let starting = crate::temp_files::starting();
    if crate::temp_files::interrupted() {
        return Err(EngineError::Cancelled);
    }
    let file = crate::vfs::create_new_seekable(path)?;
    drop(starting);
    let mut mux = Mp4Writer::new(file, options).map_err(mux_error)?;
    let mut sound = sound.map(Sound::new).transpose()?;
    let mut frames = 0u32;
    let (w, h) = (width as usize, height as usize);
    for batch in batches {
        let images = batch?;
        let planes: Vec<[Vec<u8>; 3]> = images.par_iter().map(|rgba| yuv420(rgba, w, h)).collect();
        drop(images);
        for [y, u, v] in &planes {
            tick(job, 0)?;
            let frame = YuvFrame { y, u, v, y_stride: even_w as usize, uv_stride: even_w as usize / 2 };
            let packets = encoder.encode(&frame, i64::from(frames) * i64::from(FRAME_TICKS)).map_err(video_error)?;
            picture.write(&mut mux, packets)?;
            frames += 1;
            // Sound follows the picture, so the two are interleaved in the file.
            if picture.track.is_some()
                && let Some(sound) = sound.as_mut()
            {
                let until = u128::from(frames) * u128::from(RATE) * u128::from(FRAME_TICKS) / u128::from(timescale);
                sound.pump(&mut mux, u64::try_from(until).unwrap_or(u64::MAX))?;
            }
        }
        tick(job, planes.len() as u64)?;
    }
    picture.write(&mut mux, encoder.flush())?;
    if let Some(sound) = sound.as_mut() {
        sound.finish(&mut mux)?;
    }
    mux.finish_faststart_with_progress(|_, _| !job.is_some_and(Control::cancelled)).map_err(mux_error)?.ok_or(EngineError::Cancelled)?;
    Ok(frames)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn conversion_is_limited_range_and_repeats_odd_edges() {
        // 3×1: white, black, then blue in the odd last column.
        let [y, u, v] = yuv420(&[255, 255, 255, 255, 0, 0, 0, 255, 0, 0, 255, 255], 3, 1);
        assert_eq!((y.len(), u.len(), v.len()), (8, 2, 2));
        assert!(y[0] > y[2] && y[2] > y[1], "white, blue, black: {y:?}");
        assert!(y.iter().all(|&s| (16..=235).contains(&s)), "limited range: {y:?}");
        assert_eq!((y[2], &y[..4]), (y[3], &y[4..]), "the edge column and row are repeated");
        assert!(u[0] == v[0] && u[1] > u[0] && v[1] < v[0], "grey is neutral, blue is high Cb: {u:?} {v:?}");
    }

    /// Cancel arriving while frames are being encoded, and again while the file is being
    /// finished: the second batch, or the end of the batches, presses it.
    #[test]
    fn cancel_partway_through_encoding_stops_the_export() {
        let dir = std::env::temp_dir().join(format!("anicraft-mp4-midway-{}-{}", std::process::id(), crate::vfs::random_suffix()));
        std::fs::create_dir_all(&dir).unwrap();
        for at in [1, 3] {
            let config = config(32, 32, 24.0, &VideoEncoding::default()).unwrap().unwrap();
            let stop = Control::default();
            let mut asked = 0;
            let batches = std::iter::from_fn(|| {
                if asked == at {
                    stop.cancel();
                }
                asked += 1;
                (asked <= 3).then(|| Ok(vec![vec![asked as u8 * 40; 32 * 32 * 4]; 8]))
            });
            let done = write(&dir.join(format!("{at}.mp4")), config, false, (32, 32), None, batches, Some(&stop));
            assert!(matches!(done, Err(EngineError::Cancelled)), "cancelled at batch {at}: {done:?}");
            assert_eq!(asked, if at == 1 { 2 } else { 4 }, "no more frames are drawn once cancelled");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn colour_uses_the_bt709_weights() {
        // Pure red by ITU-R BT.709, limited range: Y 63, Cb 102, Cr 240 (BT.601 gives Y 81).
        let [y, u, v] = yuv420(&[255, 0, 0, 255].repeat(4), 2, 2);
        assert_eq!((y[0], u[0], v[0]), (63, 102, 240));
    }

    #[test]
    fn keyframes_and_level_limits_follow_the_frame_rate() {
        let unset = VideoEncoding::default();
        for fps in [1.0f32, 23.976, 29.97, 240.0] {
            let c = config(320, 240, fps, &unset).unwrap().unwrap();
            assert!(f64::from(c.keyint) / f64::from(fps) <= 2.001, "{fps}: {}", c.keyint);
        }
        assert!(config(5120, 2880, 24.0, &unset).unwrap().is_ok());
        assert!(config(3840, 2160, 120.0, &unset).unwrap().is_ok());
        // Refused for the bitrate guessed at this quality, which a coarser one brings down.
        let why = config(3840, 2160, 240.0, &unset).unwrap().unwrap_err();
        assert!(why.contains("raise 'crf'"), "{why}");
        assert!(config(3840, 2160, 240.0, &VideoEncoding { crf: Some(30), ..unset }).unwrap().is_ok());
    }
}
