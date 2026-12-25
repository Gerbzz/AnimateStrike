//! In-memory fixture authored for the PR #660 rendering investigation.

use super::*;
use std::borrow::Cow;
use std::sync::{Arc, Mutex, mpsc};
use std::time::Duration;

const CACHE_BYTES: usize = 64 * 1024 * 1024;
const SAMPLES: [usize; 2] = [TILE as usize - 12, TILE as usize + 12];
const POSE_ROWS: [usize; 3] = [116, 180, 228];

fn paint_stage(ctx: &egui::Context, app: &mut App) -> egui::FullOutput {
    let input = egui::RawInput { screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1600.0, 900.0))), ..Default::default() };
    let mut out = ctx.run_ui(input, |ui| show(app, ui));
    out.textures_delta.clear();
    out
}

fn painted_frames(app: &App, out: &egui::FullOutput, images: &[Arc<FrameImage>]) -> [Option<u32>; 2] {
    painted_frames_from(app, out, |tile| {
        let image = images.iter().find(|image| tile.key == image.key).expect("painted texture has a raster sample");
        (image.width as usize, Cow::Borrowed(&image.rgba_premul))
    })
}

/// The painted texture's red stripe identifies the pose independently of the tile metadata.
fn painted_frames_from<'a>(app: &App, out: &egui::FullOutput, pixels: impl Fn(&TileTex) -> (usize, Cow<'a, [u8]>)) -> [Option<u32>; 2] {
    SAMPLES.map(|x| {
        let mut painted = out.shapes.iter().filter_map(|shape| {
            let egui::Shape::Mesh(mesh) = &shape.shape else { return None };
            app.stage_cache.tiles.iter().find(|tile| {
                tile.tex.id() == mesh.texture_id
                    && tile.rect[0] <= x as f32
                    && (x as f32) < tile.rect[2]
                    && tile.rect[1] <= POSE_ROWS[0] as f32
                    && (POSE_ROWS[2] as f32) < tile.rect[3]
            })
        });
        let tile = painted.next()?;
        assert!(painted.next().is_none(), "stale artwork was painted under a tile at x={x}");
        let (width, rgba) = pixels(tile);
        let column = x - tile.rect[0] as usize;
        let red = |row| {
            let i = ((row - tile.rect[1] as usize) * width + column) * 4;
            let pixel = &rgba[i..i + 4];
            pixel[0] > 200 && pixel[1] < 80 && pixel[2] < 80
        };
        let marked: Vec<_> = POSE_ROWS.into_iter().enumerate().filter(|&(_, row)| red(row)).collect();
        assert_eq!(marked.len(), 1, "sampled tile must contain exactly one tween pose");
        Some(marked[0].0 as u32)
    })
}

fn paints_artwork(app: &App, out: &egui::FullOutput) -> bool {
    out.shapes.iter().any(|shape| {
        matches!(&shape.shape, egui::Shape::Mesh(mesh)
        if app.stage_cache.tiles.iter().any(|tile| tile.tex.id() == mesh.texture_id))
    })
}

fn playback_app(pasteboard: bool, transparent: bool) -> (egui::Context, App) {
    let ctx = egui::Context::default();
    ctx.options_mut(|options| options.max_passes = std::num::NonZeroUsize::MIN);
    let mut session = anicraft_engine::Session::default();
    session.doc.stage.width = if pasteboard { TILE } else { 2 * TILE };
    session.doc.stage.height = 256;
    if transparent {
        session.doc.stage.background = anicraft_engine::doc::Rgba::TRANSPARENT;
    }
    for (command, args) in [
        ("draw.rect", json!({"x": 450, "y": 96, "w": 96, "h": 40, "fill": "#ff0000", "stroke": null})),
        ("modify.convert_to_symbol", json!({"name": "Playback fixture"})),
        ("symbol.set_kind", json!({"kind": "movie_clip"})),
        (
            "element.set_filters",
            json!({"filters": [
                {"type": "glow", "blur_x": 12, "blur_y": 12, "strength": 2, "quality": 3},
                {"type": "drop_shadow", "blur_x": 10, "blur_y": 10, "distance": 8, "angle": 45, "quality": 3}
            ]}),
        ),
        ("timeline.create_motion_tween", json!({})),
    ] {
        session.execute(command, &args).unwrap();
    }
    session.set_frame(1);
    session.execute("element.translate", &json!({"dx": 24, "dy": 64})).unwrap();
    session.set_frame(2);
    session.execute("element.translate", &json!({"dx": 0, "dy": 48})).unwrap();
    session.set_frame(0);

    let mut app = App::with_context(&ctx, session, Some(std::path::PathBuf::from("unused.png")));
    app.view.fit = false;
    app.view.zoom = 1.0;
    app.view.clip_to_stage = !pasteboard;
    app.s.aids.show_grid = false;
    app.prefs.stage_renderer = crate::prefs::StageRenderer::Cpu;
    app.prefs.render_mode = RenderMode::Auto;
    app.playing = true;
    (ctx, app)
}

fn fixture(pasteboard: bool, transparent: bool) -> (egui::Context, App, Vec<Arc<FrameImage>>) {
    let (ctx, mut app) = playback_app(pasteboard, transparent);
    app.stage_cache.service = Some(RenderService::without_thread(CACHE_BYTES));
    let first = paint_stage(&ctx, &mut app);
    assert_eq!(app.stage_cache.ready.0, app.stage_cache.ready.1);
    let images: Vec<_> = app.stage_cache.tiles.iter().map(|tile| app.stage_cache.service.as_ref().unwrap().cached(tile.key).unwrap()).collect();
    assert_eq!(painted_frames(&app, &first, &images), [Some(0), Some(0)]);
    (ctx, app, images)
}

/// Requests at the fixture's fixed 100% zoom, over the rectangles drawn for frame zero.
fn jobs_at(app: &App, frame: u32) -> Vec<FrameJob> {
    let pic = app.s.stage_picture();
    let stage = &pic.doc.stage;
    let raster = app.stage_cache.service.as_ref().unwrap().raster_id();
    app.stage_cache
        .tiles
        .iter()
        .filter(|tile| tile.frame == 0)
        .map(|tile| {
            let specs = tiles_for(1.0, (stage.width, stage.height), tile.rect, 0, Some(stage.background), !app.view.clip_to_stage);
            assert_eq!(specs.len(), 1);
            make_job_for(raster, pic.state, &pic.doc, frame, specs[0].view, None)
        })
        .collect()
}

fn seam_tile(jobs: &[FrameJob], side: usize) -> &FrameJob {
    let x = (side as u32 * TILE) as f32;
    jobs.iter().find(|j| j.view.transform.translation() == Vec2::new(-x, 0.0)).unwrap()
}

fn wait_for_tiles(app: &App, jobs: &[FrameJob], images: &mut Vec<Arc<FrameImage>>) {
    let service = app.stage_cache.service.as_ref().unwrap();
    images.extend(jobs.iter().map(|j| service.wait_for(j.key, 5_000).unwrap()));
}

#[test]
fn playback_holds_one_pose_when_lookahead_finishes_either_tile_first() {
    for (pasteboard, transparent, side) in [(false, false, 0), (false, false, 1), (true, false, 0), (true, false, 1), (false, true, 0), (false, true, 1)] {
        let (ctx, mut app, mut images) = fixture(pasteboard, transparent);
        app.s.set_frame(1);
        let jobs = jobs_at(&app, 1);
        let first = seam_tile(&jobs, side);
        assert!(first.display_list().groups.iter().any(|group| group.filters.len() == 2));
        let service = RenderService::new(CACHE_BYTES, None);
        assert!(service.has_thread());
        // Finish an entire look-ahead pass containing just one seam tile.
        service.prefetch(vec![first.clone()]);
        images.push(service.wait_for(first.key, 5_000).unwrap());
        assert!(service.cached(seam_tile(&jobs, 1 - side).key).is_none());
        app.stage_cache.service = Some(service);

        let partial = paint_stage(&ctx, &mut app);
        assert_eq!(app.stage_cache.ready.0, 1);
        assert_eq!(
            painted_frames(&app, &partial, &images),
            [Some(0), Some(0)],
            "partial look-ahead painted the wrong poses at the seam (pasteboard={pasteboard}, transparent={transparent}, side={side})"
        );
        wait_for_tiles(&app, &jobs, &mut images);
        let settled = paint_stage(&ctx, &mut app);
        assert_eq!(painted_frames(&app, &settled, &images), [Some(1), Some(1)]);
    }
}

#[test]
fn playback_finishes_one_worker_pass_even_after_the_playhead_advances() {
    use anicraft_engine::render_service::Raster;

    let (ctx, mut app, mut images) = fixture(false, false);
    let jobs = jobs_at(&app, 1);
    let next = jobs_at(&app, 2);
    let service = RenderService::new(CACHE_BYTES, None);
    assert!(service.has_thread());
    let (release, blocked) = mpsc::channel::<()>();
    let blocked = Mutex::new(blocked);
    let right = seam_tile(&jobs, 1);
    let slow_view = right.view.transform;
    service.set_rasterizer(Some(Arc::new(move |list, view| {
        if view.transform == slow_view {
            blocked.lock().unwrap().recv_timeout(Duration::from_secs(10)).map_err(|e| e.to_string())?;
        }
        let (pixmap, stats) = anicraft_engine::render::render(list, view).map_err(|e| e.to_string())?;
        Ok((Raster::Premul8(pixmap.to_premul_rgba8()), stats))
    })));
    let raster = service.raster_id();
    let mut batch = jobs.clone();
    batch.sort_by_key(|j| j.view.transform == slow_view);
    for job in &mut batch {
        // Inject a gated oracle for this pass while keeping the ordinary CPU cache keys.
        job.raster = raster;
    }
    service.request_batch(batch);
    let left = seam_tile(&jobs, 0);
    images.push(service.wait_for(left.key, 5_000).unwrap());
    assert!(service.cached(right.key).is_none() && service.busy());
    service.set_rasterizer(None);
    app.stage_cache.service = Some(service);
    app.s.set_frame(1);
    let partial = paint_stage(&ctx, &mut app);
    assert_eq!(painted_frames(&app, &partial, &images), [Some(0), Some(0)]);
    app.s.set_frame(2);
    let waiting = paint_stage(&ctx, &mut app);
    assert_eq!(painted_frames(&app, &waiting, &images), [Some(0), Some(0)]);
    release.send(()).unwrap();
    wait_for_tiles(&app, &jobs, &mut images);
    let completed = paint_stage(&ctx, &mut app);
    assert_eq!(
        painted_frames(&app, &completed, &images),
        [Some(1), Some(1)],
        "an advancing playhead should still be able to display a completed render"
    );

    paint_stage(&ctx, &mut app);
    wait_for_tiles(&app, &next, &mut images);
    let current = paint_stage(&ctx, &mut app);
    assert_eq!(painted_frames(&app, &current, &images), [Some(2), Some(2)]);
}

#[test]
fn playback_uses_the_backdrop_when_the_previous_view_is_unavailable() {
    for change in ["cold start", "pan", "zoom", "document edit", "eviction"] {
        let (ctx, mut app, _images) = fixture(false, false);
        app.s.set_frame(1);
        match change {
            "pan" => app.view.pan.x += 500.0,
            "zoom" => app.view.zoom = 0.8,
            "document edit" => {
                app.s.execute("draw.rect", &json!({"x": 40, "y": 30, "w": 5, "h": 5})).unwrap();
            }
            _ => {}
        }
        let jobs = jobs_at(&app, 1);
        if change == "cold start" {
            app.stage_cache.forget_document();
        } else if change == "eviction" {
            app.stage_cache.tiles.retain(|tile| tile.rect[0] == 0.0);
        }
        let service = RenderService::new(CACHE_BYTES, None);
        assert!(service.has_thread());
        let first = seam_tile(&jobs, 0);
        service.prefetch(vec![first.clone()]);
        service.wait_for(first.key, 5_000).unwrap();
        app.stage_cache.service = Some(service);

        let partial = paint_stage(&ctx, &mut app);
        assert!(app.stage_cache.ready.0 < app.stage_cache.ready.1);
        assert!(!paints_artwork(&app, &partial), "{change}: backdrop should cover a cold or invalidated view");
    }
}

/// The shared-device texture path needs a physical GPU. Run with
/// `ANICRAFT_PLAYBACK_GPU_REQUIRED=1` and `WGPU_BACKEND=vulkan` for the Arc check.
#[cfg(gpu_stage)]
#[test]
fn native_playback_presents_whole_cold_and_warm_frames() {
    match std::env::var("ANICRAFT_PLAYBACK_GPU_REQUIRED").as_deref() {
        Ok("1") => {}
        Ok("") | Err(std::env::VarError::NotPresent) => {
            eprintln!("GPU probe skipped. Set ANICRAFT_PLAYBACK_GPU_REQUIRED=1 on a machine with a physical GPU.");
            return;
        }
        _ => panic!("ANICRAFT_PLAYBACK_GPU_REQUIRED must be 1 or unset"),
    }
    let window = crate::array_panel::test_window_device();
    let info = window.adapter.get_info();
    eprintln!("Native playback on {} ({:?}), driver {}", info.name, info.backend, info.driver_info);
    let renderer = Arc::new(anicraft_gpu::GpuRenderer::shared(&window.adapter, window.device.clone(), window.queue.clone()).unwrap());
    for transparent in [false, true] {
        assert_native_playback(&window, &renderer, transparent);
    }
}

#[cfg(gpu_stage)]
fn assert_native_playback(window: &eframe::egui_wgpu::RenderState, renderer: &Arc<anicraft_gpu::GpuRenderer>, transparent: bool) {
    use anicraft_engine::render_service::Raster;
    use crate::gpu_stage::State;

    let (ctx, mut app) = playback_app(false, transparent);
    app.stage_cache.gpu.set_window_device(Some(window));
    app.prefs.stage_renderer = crate::prefs::StageRenderer::Gpu;
    let service = RenderService::new(CACHE_BYTES, None);
    let deadline = std::time::Instant::now() + Duration::from_secs(90);
    // Start the renderer without asking for any stage tiles. The first batch starts cold.
    loop {
        app.stage_cache.gpu.sync(app.prefs.stage_renderer, &service, &ctx, (2 * TILE, 256));
        match app.stage_cache.gpu.state() {
            State::Running { direct: true, .. } => break,
            State::Off | State::Starting if std::time::Instant::now() < deadline => std::thread::sleep(Duration::from_millis(5)),
            state => panic!("shared-device stage did not start: {state:?}"),
        }
    }

    let (cold_release, cold_gate) = mpsc::channel();
    let (warm_release, warm_gate) = mpsc::channel();
    let blocked = Mutex::new(std::collections::VecDeque::from([cold_gate, warm_gate]));
    let gpu = Arc::clone(renderer);
    service.set_rasterizer(Some(Arc::new(move |list, view| {
        if view.transform.translation().x == -(TILE as f32) {
            let gate = blocked.lock().unwrap().pop_front();
            if let Some(gate) = gate {
                gate.recv_timeout(Duration::from_secs(30)).map_err(|e| e.to_string())?;
            }
        }
        let tile = gpu.render_texture(list, view).map_err(|e| e.to_string())?;
        let (width, height, stats) = (tile.width, tile.height, tile.stats);
        Ok((Raster::Native { image: Arc::new(tile), width, height }, stats))
    })));
    let pic = app.s.stage_picture();
    let stage = &pic.doc.stage;
    let specs = tiles_for(1.0, (stage.width, stage.height), [0.0, 0.0, stage.width as f32, stage.height as f32], 0, Some(stage.background), false);
    let [cold, warm, next] = [0, 1, 2].map(|frame| -> Vec<_> {
        specs.iter().map(|spec| service.job(pic.state, &pic.doc, frame, spec.view, None)).collect()
    });
    let left = seam_tile(&cold, 0);
    let right = seam_tile(&cold, 1);
    assert!(left.display_list().groups.iter().any(|group| group.filters.len() == 2));
    assert!(service.request_batch(cold.clone()).iter().all(Option::is_none));
    assert!(service.wait_for(left.key, 10_000).unwrap().native.is_some());
    assert!(service.cached(right.key).is_none() && service.busy());
    app.stage_cache.service = Some(service);

    let partial = paint_stage(&ctx, &mut app);
    assert_eq!(app.stage_cache.ready, (1, 2));
    assert!(!paints_artwork(&app, &partial), "a cold partial batch should paint only the backdrop");
    let service = app.stage_cache.service.as_ref().unwrap();
    // The next worker pass gets only frame one, so its right tile takes the second gate.
    service.prefetch(warm.clone());
    cold_release.send(()).unwrap();
    assert!(service.wait_for(right.key, 10_000).unwrap().native.is_some());

    let assert_pose = |app: &mut App, frame, expected| {
        app.s.set_frame(frame);
        let out = paint_stage(&ctx, app);
        let poses = painted_frames_from(app, &out, |tile| {
            assert!(matches!(tile.tex, TileImage::Drawn(_)) && tile.opaque != transparent);
            let image = app.stage_cache.service.as_ref().unwrap().cached(tile.key).unwrap();
            let native = image.native.as_ref().unwrap().downcast_ref::<anicraft_gpu::GpuTexture>().unwrap();
            (image.width as usize, Cow::Owned(renderer.read_texture(native).unwrap()))
        });
        assert_eq!(poses, [Some(expected); 2], "painted poses at playhead {frame}, transparent={transparent}");
    };
    assert_pose(&mut app, 0, 0);
    let warm_right = seam_tile(&warm, 1);
    let service = app.stage_cache.service.as_ref().unwrap();
    assert!(service.wait_for(seam_tile(&warm, 0).key, 10_000).unwrap().native.is_some());
    assert!(service.cached(warm_right.key).is_none() && service.busy());
    assert_pose(&mut app, 1, 0);
    assert_eq!(app.stage_cache.ready, (1, 2));
    assert_pose(&mut app, 2, 0);
    warm_release.send(()).unwrap();
    assert!(app.stage_cache.service.as_ref().unwrap().wait_for(warm_right.key, 10_000).unwrap().native.is_some());
    assert_pose(&mut app, 1, 1);

    // Frame two comes from the stage's own look-ahead, then the loop uses the cached start.
    let service = app.stage_cache.service.as_ref().unwrap();
    for job in &next {
        assert!(service.wait_for(job.key, 10_000).unwrap().native.is_some());
    }
    assert_pose(&mut app, 2, 2);
    assert_pose(&mut app, 0, 0);
}
