# Command reference

Everything you can do in AniCraft is a command: the menus, the shortcuts, the command palette (**Ctrl+K**, macOS **⌘K**), `anicraft-cli` and AI assistants over MCP all run the same 437 commands, listed here by menu. The id is what scripts and [working headless](../working-headless.md) use; the parameters are what a command takes as JSON. Commands that change the document are one undo step each. Your own shortcuts (**Edit › Keyboard Shortcuts**) replace the defaults shown here; see the [shortcut reference](shortcuts.md).

This page is generated from the command registry, so it always matches the version of AniCraft it came with.

## File

- **New** `file.new` · **Ctrl+N** (macOS **⌘N**)
  Parameters: `{width?, height?, fps?}`
- **New from Sample** `file.new_sample`
  Parameters: `{which?: demo (default) | interactive (a menu with a Play button, for Test Movie) | arm (three parented layers, ADR 0113)}`
- **New from Template…** `file.new_from_template`
  Parameters: `{template? (a built-in template's id, from file.templates) | path? (a template file: any .anicraft opens as a new, untitled document)}`
- **Open…** `file.open` · **Ctrl+O** (macOS **⌘O**)
  Parameters: `{path (.anicraft; an Animate .fla, .xfl or XFL folder; a Lottie .json or dotLottie .lottie animation, opened as a new unsaved document → {report, left_out, layers, motion_tweens}), unsaved? (opens it as unsaved work: a restored copy), untitled? (with no file name, so Save asks for one)}`
- **Save** `file.save` · **Ctrl+S** (macOS **⌘S**)
  Parameters: `{path?, confirm?}`
- **Save As…** `file.save_as` · **Ctrl+Shift+S** (macOS **⇧⌘S**)
  Parameters: `{path, confirm?}`
- **Save as Template…** `file.save_as_template`
  Parameters: `{folder (the user templates folder), name, category? (default “My Templates”), confirm? (to replace a template of that name)} → {path, thumbnail}: the document as it is, kept as <folder>/<category>/<name>.anicraft with a picture of its first frame; the open document is unchanged`
- **Export Frame as PNG…** `file.export_png` · File › Export
  Parameters: `{path, frame? (in the current scene), scale?, background? (default true: the stage colour; false: transparent)}`
- **Import to Stage…** `file.import` · File › Import · **Ctrl+R** (macOS **⌘R**) · changes the document
  Parameters: `{path (.svg, .png, .jpg, .bmp, .webp, .gif, .psd; or a .wav, .ogg or .mp3 sound: onto a new layer at the playhead), x?, y? (top-left on the stage; default: centred), cx?, cy? (centred on that point instead), layer? (new (default) | active: a one-layer drawing goes into the active layer's keyframe at the playhead), match_stage?: false (SVG only: set the stage to the SVG size rounded up to whole pixels, and place it at the origin unless coordinates are given)}`
- **Export Frame as SVG…** `file.export_svg` · File › Export
  Parameters: `{path, frame? (in the current scene), confirm?}`
- **Export Video…** `file.export_video` · File › Export
  Parameters: `{path (.mp4, .m4v, .mov or .webm), from?, to? (movie frames), scale?, audio? (default true: the movie's sounds, AAC in MP4, Opus in WebM), crf? (quality, lower is better: 0 to 51 for MP4, default 14; 0 to 63 for WebM, default 30), max_bitrate? (kbit/s, 50 to 200000: the video stream's limit, sound not counted; MP4 keeps to it over a 2 s buffer, and the built-in encoder also aims for it, so simple animation can come out bigger than without; WebM aims to stay under it and hard content can go above), keyframe_interval? (the most frames between keyframes, 1 to 3600; default for a built-in MP4: 2 seconds' worth), h264_profile? (MP4 only: baseline | main | high (default) | high422 | high444), pixel_format? (yuv420p (default) | yuv422p | yuv444p), ffmpeg? (path of an ffmpeg to encode with), confirm?} → {written, frames, bytes, width, height, fps, audio, encoder: built-in | ffmpeg, encoding (the settings used)}. MP4, M4V and MOV are made by the built-in H.264 and AAC encoders and need nothing installed. ffmpeg makes them only when the ffmpeg parameter names one, when the video is larger or faster than the built-in encoder takes at its quality, or for what the built-in encoder lacks: crf 0, crf with max_bitrate, the high422 and high444 profiles, and yuv422p or yuv444p; its own default crf for MP4 is 18. No video frame can be larger than 16777216 pixels (4096x4096), nor an MP4 side longer than 16384. WebM is always made by ffmpeg: the one given, else ANICRAFT_FFMPEG, else ffmpeg on the PATH`
- **Export Sprite Sheet…** `file.export_sprite_sheet` · File › Export
  Parameters: `{path (.png; the frame map goes beside it as .json), from?, to? (movie frames), scale?, columns?, padding?, background?, confirm?}`
- **Export PNG Sequence…** `file.export_png_sequence` · File › Export
  Parameters: `{dir, from?, to? (movie frames: every scene in order), scale?, background? (default true: the stage colour; false: transparent)}`
- **Export SVG Sequence…** `file.export_svg_sequence` · File › Export
  Parameters: `{dir, from?, to? (movie frames: every scene in order), confirm?} → one frame_00001.svg per frame (vectors, gradients and masks kept)`
- **Export Animated GIF…** `file.export_gif` · File › Export
  Parameters: `{path, from?, to? (movie frames: every scene in order), scale?, loop?, confirm?}`
- **Export Animated PNG…** `file.export_apng` · File › Export
  Parameters: `{path (.png or .apng), from?, to? (movie frames: every scene in order), scale?, loop? (true (default): forever; false: once; or how many times it plays), background? (default false: transparent), confirm?}`
- **Export Animated WebP…** `file.export_webp` · File › Export
  Parameters: `{path (.webp; lossless), from?, to? (movie frames: every scene in order), scale?, loop? (true (default): forever; false: once; or how many times it plays), background? (default false: transparent), confirm?}`
- **Export Lottie Animation…** `file.export_lottie` · File › Export
  Parameters: `{path, from?, to? (movie frames: every scene in order), background? (default false: transparent), confirm?}`
- **Export HTML Canvas…** `file.export_html` · File › Export
  Parameters: `{path (.html: one self-contained page), title? (default: the file name), sound? (default true: embed the movie's sounds), fit? (default true: scale to the browser window), confirm?}`
- **Publish Settings…** `publish.settings_get` · **Ctrl+Shift+F12** (macOS **⇧⌘F12**)
  Parameters: `{} (the document's publish profile, and where each format would go)`
- **Publish** `file.publish` · **Shift+F12** (macOS **⇧F12**)
  Parameters: `{formats? ([format, …]: only these; default: the ones Publish Settings has on), confirm? (to replace files already there)}`
- **Recover Autosaved Documents…** `file.recovery_list`
  Parameters: `{dir (the recovery folder)}`
- **Import Data Table…** `data.import_table` · File › Import · changes the document
  Parameters: `{path (.csv, .tsv or .json, up to 32 MB: the first record names the columns; cells that aren't numbers become gaps, and a column with no number is left out), name? (default the file's name), table? (id or name of a table to replace: its bindings stay), key? (the column rows are looked up by, e.g. an age or a time; default by row number, or the replaced table's key), format?: auto|csv|tsv|json} → {table, name, rows, columns, key, skipped, gaps, truncated, replaced, bindings, missing (columns bindings read that are gone)}`
- **Import to Library…** `file.import_to_library` · File › Import · changes the document
  Parameters: `{path (.wav, .ogg or .mp3 sound; .png, .jpg, .bmp, .webp or .gif image; .svg drawing: a graphic symbol named after the file holding its shapes), name?}`
- **Export Audio…** `file.export_audio` · File › Export
  Parameters: `{path (.wav), from?, to? (movie frames), rate? (Hz, default 44100), bits? (16, 24 or 32 = float; default 16), confirm?}`
- **Import Video…** `file.import_video` · File › Import · changes the document
  Parameters: `{path (any video your ffmpeg reads: .mp4, .mov, .webm, .mkv, .avi, .gif…), mode? (frames (default): the video's frames become bitmaps on a new layer from the playhead, one keyframe each at the document's frame rate, with its sound as a stream sound on a layer of its own | reference: a locked guide layer right under the active layer (under its folder, if it is in one) that shows the video beneath what you draw, for tracing; the video stays a file and is in no export), step? (frames: one picture every 1–60 document frames; default 1), max_edge? (frames: longest edge of the pictures in pixels, 16–4096; default 1280; a smaller video is never enlarged), start? (seconds into the video to begin at), length? (frames: seconds of video to take), max_frames? (frames: most pictures to take, 1–2000), audio? (frames: default true), ffmpeg? (path; else ANICRAFT_FFMPEG, else ffmpeg on the PATH)} → {mode, layer, frames, width, height, step, truncated, sound, note}. Decoding is done by your ffmpeg (ADR 0116); at most 2000 pictures and 1 GB of decoded pixels are taken, and the rest is left out (truncated)`

## Edit

- **Undo** `edit.undo` · **Ctrl+Z** (macOS **⌘Z**)
  Parameters: `{}`
- **Redo** `edit.redo` · **Ctrl+Y** (macOS **⌘Y**)
  Parameters: `{}`
- **Cut Frames** `timeline.cut_frames` · Edit › Timeline · **Ctrl+Alt+X** (macOS **⌥⌘X**) · changes the document
  Parameters: `{layer? | layers?: [..], frame?, count?}`
- **Copy Frames** `timeline.copy_frames` · Edit › Timeline · **Ctrl+Alt+C** (macOS **⌥⌘C**)
  Parameters: `{layer? | layers?: [..], frame?, count?}`
- **Paste Frames** `timeline.paste_frames` · Edit › Timeline · **Ctrl+Alt+V** (macOS **⌥⌘V**) · changes the document
  Parameters: `{layer?, frame?} (top layer and first frame; default: active layer, playhead)`
- **Select All** `edit.select_all` · **Ctrl+A** (macOS **⌘A**)
  Parameters: `{layers?: [ids] (only the artwork on these layers, as selecting their frames on the timeline does; of several, never the camera's or an armature's)} every visible, unlocked layer's artwork at the playhead`
- **Deselect All** `edit.deselect` · **Ctrl+Shift+A** (macOS **⇧⌘A**)
  Parameters: `{}`
- **Clear** `edit.delete` · **Delete** (macOS **⌫**) · changes the document
  Parameters: `{} (on every layer with selected items)`
- **Duplicate** `edit.duplicate` · **Ctrl+D** (macOS **⌘D**) · changes the document
  Parameters: `{dx?, dy?} (each copy on its original's layer)`
- **Cut** `edit.cut` · **Ctrl+X** (macOS **⌘X**) · changes the document
  Parameters: `{}`
- **Copy** `edit.copy` · **Ctrl+C** (macOS **⌘C**)
  Parameters: `{} (the selection on every layer, each layer's artwork kept apart)`
- **Paste in Center** `edit.paste` · **Ctrl+V** (macOS **⌘V**) · changes the document
  Parameters: `{x?, y?, float?: true} (centre of the pasted artwork; default: offset 10 px). With float (as the editor pastes) raw shapes stay whole and selected on top, and go into the drawing when they are deselected or dropped after a move; without it they cut and join what they land on at once. Artwork copied from one layer lands on the active layer; from several, back on those layers when they are all here, else on the active layer and the ones below it, creating missing ones`
- **Paste in Place** `edit.paste_in_place` · **Ctrl+Shift+V** (macOS **⇧⌘V**) · changes the document
  Parameters: `{float?: true} (layers and float as edit.paste)`
- **Edit Symbols** `symbol.edit` · **Ctrl+E** (macOS **⌘E**)
  Parameters: ``{id?: instance element id, symbol?: library symbol id} opens a symbol's timeline for editing: the instance `id` (default: the selected instance) in place, or a Library symbol at the stage's centre. A group (ADR 0073) or a drawing object (ADR 0080) opens in place the same way: inside, its raw shapes merge only with each other, and a drawing object closes as one object again (a group of its pieces when an edit left several). Every command then works inside it. With nothing to open while a symbol is open, goes back to the document (Animate's Ctrl+E)``
- **Edit Document** `symbol.exit`
  Parameters: `{all?: bool} closes the open symbol (default: one level; all: back to the scene), selecting the instance it was opened from`
- **Find and Replace** `find.search` · **Ctrl+F** (macOS **⌘F**)
  Parameters: `{kind: text | font | color | symbol | sound | bitmap, text? (kind text: what to find), match_case?, whole_word?, regex? (a pattern; linear-time engine, size-limited), font? (family), color? (#rrggbb; alpha is ignored), symbol? | sound? | bitmap?: library id, in?: [text, labels, layers, instances, scripts] (kind text) | [fills, strokes, text] (kind color) (default: all), scope?: scene (the current scene and the symbols it uses; default) | document, offset?, limit? (default 500, at most 10000)} → {hits: [{kind, field, scene | symbol, layer, layer_name, frame (keyframe start; null on a layer name), element?, start, end (characters, text only), found, context}], total, truncated}`

## View

- **Snap to Objects** `draw.snap_to_objects` · View › Snapping · **Ctrl+Shift+/** (macOS **⇧⌘/**)
  Parameters: ``{on?: bool} (default: toggle) dragged points and selections, and the points the Line, Rectangle, Oval, PolyStar and Pen tools draw, snap to points, lines and fill edges (while it is off, the `snap` params of element.translate, raw.move_point and draw.snap only snap to guides, the grid and pixels, as View › Guides, Grid and Snapping say)``
- **Rulers** `view.rulers` · **Ctrl+Alt+Shift+R** (macOS **⌥⇧⌘R**)
  Parameters: `{on?: bool} (default: toggle) rulers along the stage's top and left edges, in stage pixels from its top-left corner; drag from one to make a guide`
- **Hide Edges** `view.hide_edges` · **Ctrl+Shift+E** (macOS **⇧⌘E**)
  Parameters: `{on?: bool} (default: toggle) the stage selection marks: artwork, selection and active tool handles are kept`
- **Show Grid** `view.grid_show` · View › Grid · **Ctrl+'** (macOS **⌘'**)
  Parameters: `{on?: bool} (default: toggle) the grid on the stage (never in pictures or exports)`
- **Snap to Grid** `view.grid_snap` · View › Grid · **Ctrl+Shift+'** (macOS **⇧⌘'**)
  Parameters: `{on?: bool} (default: toggle) points being drawn, dragged or moved snap to the grid's lines (shown or not)`
- **Edit Grid…** `view.grid_set` · View › Grid · **Ctrl+Alt+G** (macOS **⌥⌘G**) · changes the document
  Parameters: `{spacing?, spacing_x?, spacing_y? (stage pixels, 1..=4096), color?: "#rrggbb[aa]", over_objects?: bool, show?: bool, snap?: bool, accuracy?: "close"|"normal"|"distant"|"always"} sets the grid; spacing and colour are saved with the document (one undo step), the rest is the editor's; returns everything as view.aids does`
- **Show Guides** `view.guides_show` · View › Guides · **Ctrl+;** (macOS **⌘;**)
  Parameters: `{on?: bool} (default: toggle) this scene's guides on the stage (never in pictures or exports)`
- **Lock Guides** `view.guides_lock` · View › Guides · **Ctrl+Alt+;** (macOS **⌥⌘;**)
  Parameters: `{on?: bool} (default: toggle) locked guides can't be dragged, moved or deleted one by one (new ones can still be added, and Clear Guides clears them)`
- **Snap to Guides** `view.guides_snap` · View › Guides · **Ctrl+Shift+;** (macOS **⇧⌘;**)
  Parameters: `{on?: bool} (default: toggle) points being drawn, dragged or moved snap to the guides`
- **Edit Guides…** `view.guides_set` · View › Guides · **Ctrl+Alt+Shift+G** (macOS **⌥⇧⌘G**) · changes the document
  Parameters: `{color?: "#rrggbb[aa]", show?: bool, lock?: bool, snap?: bool, accuracy?: "close"|"normal"|"distant"} sets the guides; the colour is saved with the document (one undo step), the rest is the editor's; returns everything as view.aids does`
- **Add Guide…** `view.guide_add` · View › Guides · changes the document
  Parameters: ``{axis: "horizontal"|"vertical", at} adds a guide to this scene at `at` stage pixels (y for a horizontal guide, x for a vertical one); returns {index, guides}``
- **Clear Guides** `view.guides_clear` · View › Guides · changes the document
  Parameters: `{} removes every guide from this scene (undoable)`
- **Snap to Pixels** `view.snap_pixels` · View › Snapping
  Parameters: `{on?: bool} (default: toggle) points being drawn, dragged or moved go to whole stage pixels where nothing else snaps them`

## Insert

- **Frame** `timeline.insert_frame` · Insert › Timeline · **F5** · changes the document
  Parameters: `{layer? | layers?: [..] | all_layers?: true (every layer with frames at or after the frame, as F5 with no frame selection; the active layer when none has), frame?, count?, advance?: true (the playhead moves onto the last frame inserted, as the key does in the editor)}`
- **Remove Frame** `timeline.remove_frame` · Insert › Timeline · **Shift+F5** (macOS **⇧F5**) · changes the document
  Parameters: `{layer? | layers?: [..] | all_layers?: true (every layer with frames at or after the frame, as Shift+F5 with no frame selection: the layers stay in step), frame?, count?}`
- **Keyframe** `timeline.insert_keyframe` · Insert › Timeline · **F6** · changes the document
  Parameters: `{layer? | layers?: [..], frame?, count? (every frame of the range becomes a keyframe), advance?: true (on a keyframe the new key goes on the next frame, and the playhead moves onto it, as the key does in the editor)}`
- **Blank Keyframe** `timeline.insert_blank_keyframe` · Insert › Timeline · **F7** · changes the document
  Parameters: `{layer? | layers?: [..], frame?, count? (every frame of the range becomes a blank keyframe; keyframes already there are kept), advance?: true (on a keyframe the blank key goes on the next frame instead of clearing it, and the playhead moves onto it)}`
- **Clear Keyframe** `timeline.clear_keyframe` · Insert › Timeline · **Shift+F6** (macOS **⇧F6**) · changes the document
  Parameters: `{layer? | layers?: [..] | all_layers?: true (every layer with a keyframe there, as Shift+F6 with no frame selection), frame?, count?}`
- **Create Motion Tween** `timeline.create_motion_tween` · changes the document
  Parameters: `{layer?, frame?, kind?: graphic|movie_clip|button (default: graphic)} (raw artwork or bitmaps or groups or several objects on the key become one symbol and report it; a one-frame span grows to a second)`
- **Create Classic Tween** `timeline.create_tween` · changes the document
  Parameters: `{layer? | layers?: [..], frame?, count?, easing? (as timeline.set_easing takes it)}`
- **Create Shape Tween** `timeline.create_shape_tween` · changes the document
  Parameters: `{layer? | layers?: [..], frame?, count?, easing? (as timeline.set_easing takes it)}`
- **Remove Tween** `timeline.remove_tween` · changes the document
  Parameters: `{layer? | layers?: [..], frame?, count?} (a motion tween leaves its object as it is on the first frame)`
- **New Layer** `layer.new` · Insert › Timeline · changes the document
  Parameters: `{name?}`
- **New Folder** `layer.new_folder` · Insert › Timeline · changes the document
  Parameters: `{name?, wrap?: bool (default: true when several layers are selected: they go into the new folder, which lands where the top one was; false: an empty folder above the active layer)}`
- **Add Classic Motion Guide** `layer.add_motion_guide` · Insert › Timeline · changes the document
  Parameters: `{layer?}`
- **Add Camera** `camera.add` · Insert › Timeline · changes the document
  Parameters: `{} (a camera layer on top of the scene, at rest: it sees the stage as it is; nothing happens if there is one)`
- **New Scene** `scene.new` · changes the document
  Parameters: `{name?}`
- **New Symbol…** `library.new_symbol` · **Ctrl+F8** (macOS **⌘F8**) · changes the document
  Parameters: `{name? (default: the next free “Symbol n”), kind?: graphic|movie_clip|button (default: graphic), folder?: Library folder id (default: the top level), edit?: bool (default: true: open the new symbol for editing)} → {symbol, name, kind}: creates an empty symbol in the Library without placing it on the stage`

## Modify

- **Document Settings** `doc.set_stage` · **Ctrl+J** (macOS **⌘J**) · changes the document
  Parameters: `{width?, height?, fps?, background?: "#rrggbb"}`
- **Envelope** `modify.envelope` · Modify › Transform
  Parameters: `{} opens an envelope around the selected shapes and drawing objects on the active layer (ADR 0080): a mesh of 4 × 4 Bézier control points over their bounds, at rest → {points: [[x, y] × 16] (row by row from the top-left), bounds: [x, y, w, h], shapes}. Then modify.envelope_move bends them. Symbols, text, groups and bitmaps can't be bent: break them apart first`
- **Distort** `modify.distort` · Modify › Transform
  Parameters: `{} opens a distortion of the selected shapes and drawing objects on the active layer (ADR 0142): a frame round their bounds whose four corners move freely, at rest → {corners: [[x, y] × 4] (clockwise from the top-left), bounds: [x, y, w, h], shapes}. Then modify.distort_move reshapes them, and modify.envelope_close ends it. Symbols, text, groups and bitmaps can't be distorted: break them apart first`
- **Stagger Frames…** `timeline.stagger_frames` · Modify › Timeline · changes the document
  Parameters: `{layers | layer?, frame?, count?, interval: signed frames from -100 to 100, hold_first?: bool, overwrite?: bool, stretch_tweens?: bool (Ripple only, default false), padding?: none | empty | held}`
- **Delete Layer** `layer.delete` · Modify › Timeline · changes the document
  Parameters: `{layer? | layers?: [ids] (default: every layer selected in the layer list; a folder goes with its contents)}`
- **Move Layer Up** `layer.move_up` · Modify › Timeline · changes the document
  Parameters: `{layer?}`
- **Move Layer Down** `layer.move_down` · Modify › Timeline · changes the document
  Parameters: `{layer?}`
- **Mask** `layer.toggle_mask` · Modify › Timeline · changes the document
  Parameters: `{layer?} turns the layer into a mask over the layer below, or back into a normal layer. A new mask is locked: unlocked, its edge shows on the stage in the layer colour, to pick and reshape it`
- **Layer Properties** `layer.set_properties` · Modify › Timeline · changes the document
  Parameters: ``{layer? | layers?: [ids] (default: every layer selected in the layer list), name? (one layer only), type?: normal|mask|masked|guide|guided, mask?: coverage|alpha|luminance (a mask layer's mask type), color?, outline?: bool (view as outlines), height?: 100|200|300, opacity?: 0..100 (percent), visible?, locked?, onion?} sets several at once, on every one of the layers, as one undo step; answers with the layer's properties (several layers: the first one's, and `layers`, the layers set). A layer's effects are layer.set_effects``
- **Remove Camera** `camera.remove` · Modify › Timeline · changes the document
  Parameters: `{} (removes the camera layer and its moves; asks first when the camera is animated)`
- **Remove Parent** `layer.remove_parent` · Modify › Timeline · changes the document
  Parameters: `{layer? (default: the active layer), layers?: [ids], keep?: bool (default true)} the layer stops following its parent layer and stays where it is on stage at the playhead (layer.set_parent with parent: null)`
- **Add Warp Mesh** `warp.add` · Modify › Asset Warp · changes the document
  Parameters: `{element? (a shape or bitmap; default the one selected), resolution? (cells along the longer side, 2…48; default 12)} → {element, created, resolution, columns, rows}. Covers the artwork with a warp mesh on every keyframe of its layer that holds it (it becomes a drawing object); on artwork that has one, changes the mesh's resolution`
- **Remove Warp** `warp.remove` · Modify › Asset Warp · changes the document
  Parameters: `{element?} takes the warp mesh and its pins off the artwork on every keyframe of its layer: it shows as drawn again`
- **Split Motion** `motion.split` · Modify › Timeline · changes the document
  Parameters: `{layer?, frame?}: the motion tween becomes two at the frame, each moving as before → {first, second}`
- **Join Motion** `motion.join` · Modify › Timeline · changes the document
  Parameters: `{layer?, frame?, to? (the last frame of the spans to join; default: the span after the one at the frame)}: adjacent motion tweens of one object become one, keeping every frame as it was → {start, frames, joined}`
- **Add Shape Hint** `tween.add_hint` · Modify › Shape · **Ctrl+Shift+H** (macOS **⇧⌘H**) · changes the document
  Parameters: `{layer?, frame? (in the shape tween, or the keyframe it ends on)} → the new hint's letter; it starts at the shapes' centre, unplaced`
- **Remove All Hints** `tween.clear_hints` · Modify › Shape · changes the document
  Parameters: `{layer?, frame?}`
- **Duplicate Scene** `scene.duplicate` · Modify › Scene · changes the document
  Parameters: `{scene?}`
- **Rename Scene** `scene.rename` · Modify › Scene · changes the document
  Parameters: `{name, scene?}`
- **Delete Scene** `scene.delete` · Modify › Scene · changes the document
  Parameters: `{scene?}`
- **Move Scene Earlier** `scene.move_up` · Modify › Scene · changes the document
  Parameters: `{scene?}`
- **Move Scene Later** `scene.move_down` · Modify › Scene · changes the document
  Parameters: `{scene?}`
- **Bring to Front** `arrange.bring_to_front` · Modify › Arrange · **Ctrl+Shift+Up** (macOS **⇧⌘↑**) · changes the document
  Parameters: `{} (within each layer)`
- **Bring Forward** `arrange.bring_forward` · Modify › Arrange · **Ctrl+Up** (macOS **⌘↑**) · changes the document
  Parameters: `{} (within each layer)`
- **Send Backward** `arrange.send_backward` · Modify › Arrange · **Ctrl+Down** (macOS **⌘↓**) · changes the document
  Parameters: `{} (within each layer)`
- **Send to Back** `arrange.send_to_back` · Modify › Arrange · **Ctrl+Shift+Down** (macOS **⇧⌘↓**) · changes the document
  Parameters: `{} (within each layer)`
- **Convert to Symbol…** `modify.convert_to_symbol` · **F8** · changes the document
  Parameters: `{name? (default: the next free “Symbol n”; a name the folder holds gets a number), kind?: graphic|movie_clip|button (default: graphic), folder?: Library folder id (default: the top level)} → {symbol, instance, name, layer, folder} (a selection on several layers becomes one symbol with those layers inside; the instance lands on the topmost)`
- **Convert to Bitmap** `modify.convert_to_bitmap` · changes the document
  Parameters: `{} the selection, as it is drawn at the playhead, becomes one bitmap in the Library (the next free “Bitmap n”), placed where the selection was, on the topmost of its layers, and selected → {bitmap, element, name, width, height}`
- **Trace Bitmap…** `modify.trace_bitmap` · Modify › Bitmap · changes the document
  Parameters: `{color_threshold? (1..500, default 100: neighbouring pixels whose red, green and blue differ by less, added up, are one colour), min_area? (1..1000 pixels, default 8: smaller areas join the neighbour they share the most edge with), curve_fit?: pixels|very_tight|tight|normal|smooth|very_smooth (default normal), corner_threshold?: many|normal|few (default normal)} the selected bitmaps become filled raw shapes, one per area of colour, in their place (pixels under half opacity stay empty) → {shapes, elements}`
- **Break Apart** `modify.break_apart` · **Ctrl+B** (macOS **⌘B**) · changes the document
  Parameters: `{} the selected symbol instances become their contents, text becomes shapes, and drawing objects become raw shapes that merge with the raw shapes they touch`
- **Group** `modify.group` · **Ctrl+G** (macOS **⌘G**) · changes the document
  Parameters: `{} puts the selected elements on each layer into one group there (ADR 0073), where the topmost of them was, and selects it → {group, members} (one layer) or {layers: [..]}. Members keep their places exactly. The group's registration point is the centre of what was grouped, and members are stored relative to it. Raw shapes inside merge only with each other; double-click the group (symbol.edit) to edit it in place`
- **Ungroup** `modify.ungroup` · **Ctrl+Shift+G** (macOS **⇧⌘G**) · changes the document
  Parameters: `{} puts each selected group's members back on its layer where it was, each placed and coloured as the group showed it, and selects them; raw shapes among them merge with the drawing there → {members}`
- **Union** `modify.union` · Modify › Combine Objects · changes the document
  Parameters: `{} combine with op union`
- **Intersect** `modify.intersect` · Modify › Combine Objects · changes the document
  Parameters: `{} combine with op intersect`
- **Punch** `modify.punch` · Modify › Combine Objects · changes the document
  Parameters: `{} combine with op punch`
- **Crop** `modify.crop` · Modify › Combine Objects · changes the document
  Parameters: `{} combine with op crop`
- **Create Object** `modify.create_object` · Modify › Combine Objects · changes the document
  Parameters: `{} turns the selected raw shapes on the active layer into a drawing object (a group of the merged pieces when they have more than one colour or keep lines) → {created}`
- **Rotate 90° CW** `modify.rotate_cw` · Modify › Transform · **Ctrl+Shift+9** (macOS **⇧⌘9**) · changes the document
  Parameters: `{origin?: selection|registration|center (default: the mode set with modify.transform_origin; selection unless changed)} about the centre of the whole selection, or each selected object about its own point`
- **Rotate 90° CCW** `modify.rotate_ccw` · Modify › Transform · **Ctrl+Shift+7** (macOS **⇧⌘7**) · changes the document
  Parameters: `{origin?: selection|registration|center (default: the mode set with modify.transform_origin; selection unless changed)} about the centre of the whole selection, or each selected object about its own point`
- **Flip Horizontal** `modify.flip_h` · Modify › Transform · changes the document
  Parameters: `{origin?: selection|registration|center (default: the mode set with modify.transform_origin; selection unless changed)} about the centre of the whole selection, or each selected object about its own point`
- **Flip Vertical** `modify.flip_v` · Modify › Transform · changes the document
  Parameters: `{origin?: selection|registration|center (default: the mode set with modify.transform_origin; selection unless changed)} about the centre of the whole selection, or each selected object about its own point`
- **Next Transformation Origin** `modify.transform_origin` · Modify › Transform
  Parameters: `{mode?: selection|registration|center (default: the next one)} what several selected objects turn, scale and skew about with Free Transform and Modify › Transform: selection (one point for them all, as one arrangement; the default), registration (each about its own point: a symbol instance's or group's registration point, the centre of anything else) or center (each about the centre of its own box). Tool state, not part of the document → {mode}`
- **Reset Transformation Point** `modify.reset_transformation_point` · Modify › Transform · changes the document
  Parameters: `{} puts the selected symbol instances' transformation point back at the centre (none kept: tools use the centre of the box, tweens the registration point) → {reset}`
- **Remove Transform** `modify.remove_transform` · Modify › Transform · **Ctrl+Shift+Z** (macOS **⇧⌘Z**) · changes the document
  Parameters: `{}`
- **Distribute to Layers** `modify.distribute_to_layers` · Modify › Timeline · **Ctrl+Shift+D** (macOS **⇧⌘D**) · changes the document
  Parameters: `{} each selected object (symbol instance, group, drawing object, text, bitmap) on the keyframe at the playhead moves to a new layer of its own just above its layer, named after its symbol when it is an instance, for the same frames. Each new layer keeps its layer's settings (camera depth, attachment, the layer it follows). Raw shapes stay where they are; refused for a tweened keyframe or the end of a tween, an instance that goes on from the keyframe before or after, a layer below full opacity, and mask, guide and other special layers → {layers: [new layer ids], left_raw}`
- **Left** `align.left` · Modify › Align · **Ctrl+Alt+1** (macOS **⌥⌘1**) · changes the document
  Parameters: `{to_stage?}`
- **Horizontal Center** `align.hcenter` · Modify › Align · **Ctrl+Alt+2** (macOS **⌥⌘2**) · changes the document
  Parameters: `{to_stage?}`
- **Right** `align.right` · Modify › Align · **Ctrl+Alt+3** (macOS **⌥⌘3**) · changes the document
  Parameters: `{to_stage?}`
- **Top** `align.top` · Modify › Align · **Ctrl+Alt+4** (macOS **⌥⌘4**) · changes the document
  Parameters: `{to_stage?}`
- **Vertical Center** `align.vcenter` · Modify › Align · **Ctrl+Alt+5** (macOS **⌥⌘5**) · changes the document
  Parameters: `{to_stage?}`
- **Bottom** `align.bottom` · Modify › Align · **Ctrl+Alt+6** (macOS **⌥⌘6**) · changes the document
  Parameters: `{to_stage?}`
- **Distribute Horizontal Centers** `align.distribute_h` · Modify › Align · changes the document
  Parameters: `{}`
- **Distribute Vertical Centers** `align.distribute_v` · Modify › Align · changes the document
  Parameters: `{}`
- **Match Width** `align.match_width` · Modify › Align · changes the document
  Parameters: `{to_stage?} sets each selected object's width to the widest one's (to_stage: the stage's width), keeping its height and its left edge; an object with no width (a vertical line) keeps none`
- **Match Height** `align.match_height` · Modify › Align · changes the document
  Parameters: `{to_stage?} sets each selected object's height to the tallest one's (to_stage: the stage's height), keeping its width and its top edge; an object with no height (a horizontal line) keeps none`
- **Match Width and Height** `align.match_size` · Modify › Align · changes the document
  Parameters: `{to_stage?} sets each selected object's width to the widest one's and its height to the tallest one's, which may be two different objects (to_stage: the stage's width and height), keeping its top-left corner; a side an object has no extent along stays as it is`
- **Space Evenly Horizontally** `align.space_h` · Modify › Align · changes the document
  Parameters: `{} moves the selected objects (three or more) so the gaps between them across are equal; the first and last (by their left edges) stay where they are. Refused when the objects overlap too much to keep their order`
- **Space Evenly Vertically** `align.space_v` · Modify › Align · changes the document
  Parameters: `{} moves the selected objects (three or more) so the gaps between them down are equal; the first and last (by their top edges) stay where they are. Refused when the objects overlap too much to keep their order`
- **Bind to Data…** `data.bind` · Modify › Data · changes the document
  Parameters: `{property: x|y|scale_x|scale_y|rotation|alpha|frame (x, y pixels; scales and alpha percent; rotation degrees; frame: the 0-based frame of its symbol a graphic instance shows), table (id or name), column, element? (a symbol instance's id; default the selected one), start? (the span's first frame, 0-based; default the first frame the instance is on), frames? (the span's length; default one frame per row, or with a key column the frames the instance is on), from?, to? (the keys the first and last frame show; default the table's first and last; to before from plays it backwards), interpolation?: linear|step, scale?, offset? (value = column × scale + offset)} one binding per property of an instance; before the span it shows the first frame's value, after it the last's → {element, property, table, column, start, frames, value}`
- **Remove Data Bindings** `data.unbind` · Modify › Data · changes the document
  Parameters: `{element? (default every selected instance), property? (default all of them)} → {removed}`
- **Bake Data to Keyframes** `data.bake` · Modify › Data · changes the document
  Parameters: `{element? (default every selected instance with bindings), property? (default all of them)} writes what the bindings show as keyframes on the instance's layer (one where the value changes; one per frame inside a classic tween) and removes the bindings: every frame looks as it did → {keys, elements, removed}`
- **Attach Text to Path** `text.attach_path` · Modify › Text · changes the document
  Parameters: `{path?: element id of a shape (default: the other selected element, a shape), x?, y? (pick the shape at this stage point instead), offset? (px along the path; default by the text's alignment: its start, middle or end), flip?: bool} sets the selected static text along a copy of the shape's outline (its first contour); the shape stays as it is (ADR 0070)`
- **Release Text from Path** `text.release_path` · Modify › Text · changes the document
  Parameters: `{} the selected text on a path goes back to lines of text (ADR 0070)`
- **Convert Lines to Fills** `modify.lines_to_fills` · Modify › Shape · changes the document
  Parameters: `{id? (default: the selected shapes)} each line becomes a fill of its exact outline in the line's colour: caps, joins, dashes and width profile included. A raw line's fill joins the drawing (it merges with the fills it touches); a drawing object keeps its fill and gets the outline as an object above it → {converted, elements: [ids]}`
- **Expand Fill…** `modify.expand_fill` · Modify › Shape · changes the document
  Parameters: `{distance (stage units, above 0 up to 1000), direction?: expand|inset (default expand), id? (default: the selected shapes)} moves each fill's outline out or in by the distance: expanding rounds corners, insetting keeps them; holes shrink as the fill grows; a fill thinner than twice an inset is removed. A drawing object's line follows its new outline → {changed, removed}`
- **Soften Fill Edges…** `modify.soften_fill_edges` · Modify › Shape · changes the document
  Parameters: `{distance (the soft edge's width in stage units, above 0 up to 1000), steps? (1..=50 bands, default 4), direction?: expand|inset (default expand: the edge is added round the fill; inset: taken from it), id? (default: the selected shapes)} surrounds each fill with bands of its own paint whose alpha steps down outwards: band i of n has (n + 1 - i) / (n + 1) of the fill's alpha. Colour and gradient fills only → {softened, bands}`
- **Smooth** `modify.smooth` · Modify › Shape · changes the document
  Parameters: ``{strength? (1..=100, default 50), below?, above? (degrees, 0..=180: Advanced Smooth's “smooth angle below” and “smooth angle above”. A corner's angle is the one between the two segments meeting there, 180 where the outline runs straight through; only corners at most `below` or at least `above` are smoothed, the rest keep their place and handles. Neither: every corner), id? (default: the selected shapes)} softens the curves of the selected lines and fill outlines and evens out small bumps; repeatable → {changed}``
- **Straighten** `modify.straighten` · Modify › Shape · changes the document
  Parameters: `{strength? (1..=100, default 50), id? (default: the selected shapes)} makes nearly straight segments into lines and flattens gentle curves on the selected lines and fill outlines; repeatable → {changed}`
- **Advanced Smooth…** `modify.advanced_smooth` · Modify › Shape · **Ctrl+Alt+Shift+M** (macOS **⌥⇧⌘M**) · changes the document
  Parameters: `{strength?, below?, above?, id?} modify.smooth under the name the window opens its dialog by (smooth angle below, smooth angle above, smoothing strength); from the CLI and MCP the two are the same command → {changed}`
- **Advanced Straighten…** `modify.advanced_straighten` · Modify › Shape · **Ctrl+Alt+Shift+N** (macOS **⌥⇧⌘N**) · changes the document
  Parameters: `{strength?, id?} modify.straighten under the name the window opens its dialog by (straighten strength); from the CLI and MCP the two are the same command → {changed}`
- **Optimize Curves…** `modify.optimize` · Modify › Shape · changes the document
  Parameters: `{strength? (0..=100, default 50; tolerance is 0 at 0, else 0.05 + 8 * (strength / 100)^2 stage units), repeat?: bool (run until the point count stops dropping), id? (default: the selected shapes)} removes points from the selected lines and fill outlines while keeping their shape → {before, after}`
- **Split Audio** `sound.split` · Modify › Timeline · changes the document
  Parameters: `{layer?, frame?} (a Stream sound is cut at the frame: a keyframe is made there and the sound carries on from it, so each half can be moved, trimmed and faded on its own; a sound that repeats or loops keeps repeating after the cut, and an effect is divided between the halves)`
- **Reverse Frames** `timeline.reverse_frames` · Modify › Timeline · changes the document
  Parameters: `{layer? | layers?: [..], frame?, count?} (default: each layer whole) → {reversed (keyframes), from, to}: the frames play backwards, frame for frame; tweens run the other way with their eases played backwards, ordinary motion tweens inside their own spans. A range that cuts a tween part-way grows to that tween's keyframes; frames after the range that held its last keyframe hold what is last now. A range that affects a motion tween with explicit path timing or exact affine path evaluation is refused`
- **Convert to Frame-by-Frame Animation** `timeline.convert_to_frame_by_frame` · Modify › Timeline · changes the document
  Parameters: `{layer? | layers?: [..], frame?, count?, every?: 1–100 (a keyframe on every frame, every 2nd, every 3rd …; default 1)} → {spans, keyframes}: each classic, shape or motion tween (and each tweened armature pose) on the frames becomes keyframes holding what its frames showed; a tween the range touches is converted whole`
- **Distribute to Keyframes** `modify.distribute_to_keyframes` · Modify › Timeline · changes the document
  Parameters: `{} → {keyframes: [first frames], inserted}: each selected object at the playhead gets a keyframe of its own, one frame after another from the keyframe they were on, bottom object first. What isn't selected stays on the first. The keyframe's own frames are used; frames are inserted (later keyframes move right) only when it has fewer than there are objects`
- **Break Apart Symbol to Layers** `modify.break_apart_to_layers` · changes the document
  Parameters: ``{} → {folder, layers: [ids], frames, left_out: [..]}: the selected graphic or movie clip instance is replaced by its symbol's layers, with their keyframes and tweens, in a folder above its layer, from the frame its keyframe starts on, placed and coloured as the instance was. The symbol stays in the Library. `left_out` names what layers can't carry (the instance's filters, its blend mode, and the exact in-betweens of a motion tween when the instance is turned, flipped or stretched: its keys stay exact)``
- **Convert Layers to Symbol** `modify.layers_to_symbol` · changes the document
  Parameters: `{layers?: [ids] | layer? (default: the layers selected in the layer list; a folder or mask goes with what is in it), name? (default: the next free “Symbol n”), kind?: graphic|movie_clip (default: graphic), folder?: Library folder id} → {symbol, instance, name, layer, layers (moved)}: the layers move into a new symbol, and one layer holding an instance of it takes their place, for as many frames as they had`
- **Convert Audio to Keyframes…** `sound.to_keyframes` · Modify › Timeline · changes the document
  Parameters: `{property: scale|scale_x|scale_y|alpha|x|y|rotation|first_frame, min, max (the property's value in silence and at the loudest frame: scale % of the object's size, alpha %, x and y pixels from where it is, rotation degrees from how it is turned, first_frame a 0-based frame of the graphic symbol), layer? (the layer that gets the keys; default the active layer), element? (the object on it; default the selected one, or the only one), sound_layer?, sound_frame? (the sound's keyframe; default the sound at the playhead), threshold? (0–0.99 of the loudest frame: quieter is silence; default 0.05), smoothing? (0–24 frames either side; default 1), channel?: both|left|right, step? (a key every n frames, 1–240; default 1), output?: auto|keyframes|motion (motion writes the property's curve in the motion tween on the span; auto picks it when the span has one), from?, to? (frames; default the frames the sound is heard on)} → {keys, from, to, output, property, layer, element}`
- **Auto Lip-Sync…** `sound.lip_sync` · Modify › Timeline · changes the document
  Parameters: `{layer? (the layer with the mouth; default the active layer), element? (a graphic symbol instance of mouth poses on it; default the selected one, or the only one), mouths?: {rest, open, wide, round, closed} (each a 0-based frame of the symbol or a frame label in it; default by the symbol's frame labels, as the Lip-sync mouth chart template names them), sound_layer?, sound_frame? (the speech; default the sound at the playhead), threshold? (0–0.99 of the loudest frame: quieter is silence; default 0.08), hold? (fewest frames a mouth is held, 1–12; default 2), from?, to? (frames; default the frames the sound is heard on)} → {keys, from, to, layer, element, mouths, counts}`

## Commands

- **Install Plug-in…** `plugin.install`
  Parameters: `{path: a .wasm plug-in, confirm? (when it replaces an installed plug-in's file)} validates and installs it; with a plug-ins folder it is copied there`
- **Manage Plug-ins…** `plugin.list`
  Parameters: `{} lists the installed plug-ins (the app shows them in a window)`
- **Reload Plug-ins** `plugin.reload`
  Parameters: `{folder? (makes it the plug-ins folder first)} re-reads every .wasm in the plug-ins folder`
- **Run Command…** `macro.run` · changes the document
  Parameters: `{name + folder (a saved command) | path (a saved command's file, or a JSON array of {cmd, params}) | steps: [{cmd, params?, label?}], name? (for steps)} → {name, steps, results}: runs the steps in order as one undo step named after it. At the first step that fails nothing is changed and the error names the step. Steps may call what a plug-in may, never macro.*`
- **Manage Saved Commands…** `macro.list`
  Parameters: `{folder} → {commands: [{name, path, steps}], problems: [{file, error}]}: the saved commands in the folder, in their order (the app shows them in a window)`

## Control

- **Next Frame** `timeline.next_frame` · **.**
  Parameters: `{} (on the last frame it stays there)`
- **Previous Frame** `timeline.prev_frame` · **,**
  Parameters: `{} (on the first frame it stays there)`
- **Previous Keyframe** `timeline.prev_keyframe` · **Alt+,** (macOS **⌥,**)
  Parameters: `{layer? | layers?: [..] | all_layers?: true} (the active layer's keyframes unless told otherwise; before the first one it stays there)`
- **Next Keyframe** `timeline.next_keyframe` · **Alt+.** (macOS **⌥.**)
  Parameters: `{layer? | layers?: [..] | all_layers?: true} (the active layer's keyframes unless told otherwise; after the last one it stays there)`
- **Go to First Frame** `timeline.first_frame` · **Home**
  Parameters: `{}`
- **Go to Last Frame** `timeline.last_frame` · **End**
  Parameters: `{}`
- **Previous Scene** `scene.prev` · **Shift+PageUp** (macOS **⇧PageUp**)
  Parameters: `{}`
- **Next Scene** `scene.next` · **Shift+PageDown** (macOS **⇧PageDown**)
  Parameters: `{}`
- **Test Movie** `control.test_movie` · **Ctrl+Enter** (macOS **⌘↩**)
  Parameters: `{frames?: steps to play (default 10 s of frames, at most 10,000), events?: [{tick, type: move|down|up|click|leave, x, y} or {tick, type: key_down|key_up|key, key: code|letter|LEFT…}], seed?: Math.random()'s seed (default 0)} plays the movie with its actions and frame scripts from the first frame; returns the output, the sounds it started ({tick, sound, name, sync, gain}; buttons' as the pointer changes their state) and where it ended (the app opens the Test Movie window)`

## Not in a menu

These commands have no menu item: the panels, the stage and the timeline use them, and so can scripts and assistants.

- **Document Info** `doc.info`
  Parameters: `{}`
- **Delete Template** `file.delete_template`
  Parameters: `{folder, name, category?, confirm}: removes a user template and its picture (cannot be undone)`
- **List Templates** `file.templates`
  Parameters: `{folder? (the user templates folder)} → {builtin: [{id, name, category, description, width, height, fps, frames}], user: [{name, category, path, thumbnail}]}`
- **Export with Plug-in…** `file.export_plugin`
  Parameters: `{format: an exporter plug-in's id (see file.export_formats), path, from?, to? (movie frames: every scene in order), options?: {…} (the plug-in's; missing ones take their defaults), confirm?}`
- **Export Formats** `file.export_formats`
  Parameters: `{} → every export format: the built-in ones (with their command) and the exporter plug-ins (with their extension and options)`
- **Envelope** `modify.envelope_move` · changes the document
  Parameters: `{points: [[x, y] × 16] (the whole mesh) | index: 0..15, x, y (one control point; a corner or side handle moves the inner points with it, as a Coons patch), tolerance? (stage units, default 0.05)} bends the open envelope's shapes from where they were when it opened → {points, shapes}. One undo step`
- **Close Envelope** `modify.envelope_close` · changes the document
  Parameters: `{} closes the open envelope or distortion: bent raw shapes merge with the drawing they now touch (as after a move). Nothing to close is no error → {closed}`
- **Distort** `modify.distort_move` · changes the document
  Parameters: `{corners: [[x, y] × 4] (the whole frame, clockwise from the top-left) | index: 0..3, x, y (one corner), tolerance? (stage units, default 0.05)} reshapes the open distortion's shapes from where they were when it opened: each point keeps its share of the way across and down the frame, so the frame's sides stay straight and lines inside it curve unless the frame is a parallelogram → {corners, shapes, exact: whether the frame is a parallelogram (the distortion is then one matrix, and gradient and bitmap fills follow it exactly), fills_kept: the gradient and bitmap fills left where they were because it is not}. One undo step`
- **Rectangle Primitive** `draw.rect_primitive` · changes the document
  Parameters: `{x, y, w, h, radius? (every corner) | radii?: [top-left, top-right, bottom-right, bottom-left] (stage units; negative turns a corner inwards; each is held to half the shorter side), fill?, stroke?, stroke_width?, profile?, cap?, join?, style?, dash?} draws a rectangle that keeps its corner radii editable (modify.primitive). Always a drawing object → {element, kind, primitive}`
- **Oval Primitive** `draw.oval_primitive` · changes the document
  Parameters: `{x, y, w, h, start?, end? (degrees 0..=360, clockwise from three o'clock; equal: the whole oval; default 0), inner? (the hole's radius as a percentage of the oval's, 0..=99, default 0), close?: bool (default true; false leaves a part of the oval as an open arc, which has a line and no fill), fill?, stroke?, stroke_width?, profile?, cap?, join?, style?, dash?} draws an oval that keeps its angles and inner radius editable (modify.primitive). Always a drawing object → {element, kind, primitive}`
- **Primitive Options** `modify.primitive` · changes the document
  Parameters: `{id? (default: the one selected shape), w?, h? (about its centre), and for a rectangle radius? | radii?: [tl, tr, br, bl], for an oval start?, end?, inner?, close?} changes a Rectangle or Oval Primitive's options and draws its outline again from them; with none of them, only reads. A shape whose outline was edited by hand is no longer a primitive, and says so → {id, primitive: {kind: rect, w, h, radii} | {kind: oval, w, h, start, end, inner, close}}`
- **Magic Wand Selection** `raw.select_wand` · changes the document
  Parameters: `{x, y (stage coordinates), threshold? (0..=200, default 10: how far each of a pixel's red, green, blue and alpha, 0 to 255, may be from the clicked pixel's), smoothing?: pixels|rough|normal|smooth (default normal: the selection's edge may leave the pixels' edges by 0, 0.5, 1 or 2 bitmap pixels), add?: bool} the Lasso's Magic Wand: on the topmost filled shape under the point, which must be a bitmap that has been broken apart (Modify › Break Apart), selects the area of pixels joined to the clicked one, side to side, whose colour is within the threshold of it. The bitmap is cut along the area's edge, as the Lasso cuts (deselecting heals it). In a tiled bitmap fill the area stays within the copy clicked. Bitmaps of up to 4096 × 4096 pixels → {selected, cut, whole, pixels: the area's size in bitmap pixels, points: the points of its edge, edge_tolerance: how far (in bitmap pixels) the edge may leave the pixels' edges (more than the smoothing asked for when the edge had to be thinned to 10,000 points)}`
- **Publish Settings** `publish.settings_set` · changes the document
  Parameters: `{profile? (a whole profile, as publish.settings_get returns it), format? (html | gif | apng | webp | video | lottie | sprite_sheet | png_sequence | png | svg | audio), enabled?, output? (relative to the document's folder; {name} is the document's name), and that format's options: title, sound, fit (html); from, to, scale, loop (gif); from, to, scale, loop (true, false or how many times it plays; 0: forever), background (apng, webp); from, to, scale, audio, and the encoder settings crf, max_bitrate, keyframe_interval, h264_profile, pixel_format (video; null puts an encoder setting back to its default); from, to, background (lottie); from, to, scale, columns, padding, background (sprite_sheet); from, to, scale, background (png_sequence); frame, scale, background (png); frame (svg); from, to, rate, bits (audio). from/to/frame are movie frames, null for the movie's ends}`
- **Open Recent** `file.open_recent`
  Parameters: `{index? (in file.recent_list order, from 0) | path?, confirm? (needed over unsaved changes)}: opens it as file.open does; a file that is no longer there stays on the list, marked missing`
- **Recent Files** `file.recent_list`
  Parameters: ``{} → {files: [{index, path, name, pinned, missing, thumb}]}: pinned favourites first, then the last 10 files opened or saved, most recent first (`thumb` names the start screen's picture)``
- **Pin to Recent Files** `prefs.recent_pin`
  Parameters: `{index? | path?, pinned? (default: toggle)}: a pinned file stays at the top of Open Recent`
- **Remove from Recent Files** `prefs.recent_remove`
  Parameters: `{index? | path?}`
- **Clear Recent Files** `prefs.recent_clear`
  Parameters: `{pinned? (default false: pinned favourites stay)} → {removed}`
- **Add to Applications Menu** `desktop.integrate`
  Parameters: `{appimage: absolute path to the .AppImage, data_home: absolute path (the user's $XDG_DATA_HOME, e.g. ~/.local/share), refresh? (default true: run update-mime-database and update-desktop-database, and bring an existing icon cache up to date)} writes the launcher, icons and file types there; again only rewrites what changed`
- **Remove from Applications Menu** `desktop.remove`
  Parameters: `{data_home, refresh? (default true)} deletes the launcher, icons and file types desktop.integrate wrote; nothing when the entry there isn't AniCraft's`
- **Applications Menu Status** `desktop.status`
  Parameters: `{data_home, appimage? (to say whether the entry starts this copy)} whether AniCraft is in the applications menu, and which AppImage it starts`
- **Import Dropped Files** `file.drop` · changes the document
  Parameters: ``{paths: [..] (or path; SVG, PNG, JPEG, BMP, WebP, GIF, WAV, OGG, MP3; at most 64), to: stage | library | timeline, x?, y? (stage and timeline: the point in the edited space to centre on, default the stage centre), folder? (library: a folder id), layer, frame (timeline: a layer id and a frame, from 0)} → {elements, items, layers}: on the stage each drawing, image and sound goes onto the active layer's keyframe at the playhead, centred on the drop point (a drawing with several layers or masks gets its own layers, as Import to Stage); in the Library images and sounds are added, and drawings become graphic symbols, into `folder`; on the timeline the playhead goes to the frame, a sound goes onto the layer's keyframe there (one sound per drop) and drawings and images onto the layer in a keyframe starting at that frame (made if needed, keeping what the frame showed; a drawing with several layers or masks goes in as a graphic symbol). One undo step``
- **Restore Autosaved Document** `file.recover`
  Parameters: `{dir, session (an id from file.recovery_list), confirm? (needed over unsaved changes)}`
- **Discard Autosaved Document** `file.discard_recovery`
  Parameters: `{dir, session, confirm (always: it cannot be undone)}`
- **Autosave Now** `file.autosave`
  Parameters: `{dir, session? (default headless-<process id>)}`
- **Move Keyframes** `timeline.move_keyframes` · changes the document
  Parameters: `{layer? | layers?: [..], from, to?, by, layer_by? (rows down; negative = up)}`
- **Move Spans** `timeline.move_spans` · changes the document
  Parameters: `{layer? | layers?: [..], from, to?, by, layer_by? (rows down; negative = up), copy?: true (Alt-drag: the frames stay where they were too)}: the spans starting in from..=to move whole, keeping their lengths and tweens (as dragging a tween span in Animate), replacing what they land on; the frames they leave are empty`
- **Set Tween Easing** `timeline.set_easing` · changes the document
  Parameters: `{easing: a preset name (Linear, QuadIn … ElasticInOut) | {classic: -100..100} | {bezier: [x1, y1, x2, y2]} | {custom: {points: [..]} | [[x, y], ..]} | {saved: name} | {plugin: id, ease: id} (an ease plug-in's; the tween keeps its sampled curve), group?: all|position|rotation|scale|color|filters (classic tweens: that property group's own ease), layer?, frame?}`
- **Orient to Path** `timeline.set_orient` · changes the document
  Parameters: `{orient: bool, layer?, frame?}`
- **Keep Area** `timeline.set_keep_area` · changes the document
  Parameters: `{keep_area: bool, layer?, frame?}: squash and stretch that keeps the object's area (ADR 0115). The span's tween (classic, shape or motion) moves scale X and Y geometrically between keys instead of in straight lines, so keys of one area keep it on every frame; on a motion tween a scale axis without keys of its own follows the other inversely. Off by default`
- **Frame Label** `timeline.set_label` · changes the document
  Parameters: `{label, layer?, frame?}`
- **Go to Frame** `timeline.goto`
  Parameters: `{frame}`
- **Rename Layer** `layer.rename` · changes the document
  Parameters: `{name, layer?}`
- **Show/Hide Layer** `layer.toggle_visible` · changes the document
  Parameters: `{layer?, on?: bool (default: the other way), all?: true (every layer but the camera, as the eye above the layers: hides them all when all show, else shows them all)}`
- **Lock/Unlock Layer** `layer.toggle_lock` · changes the document
  Parameters: `{layer?, on?: bool (default: the other way), all?: true (every layer but the camera, as the padlock above the layers: unlocks them all when all are locked, else locks them all)}`
- **Outline Layer** `layer.toggle_outline` · changes the document
  Parameters: `{layer?, on?: bool (default: the other way), all?: true (every layer but the camera, as the square above the layers: back to artwork when all are outlines, else all as outlines)}`
- **Select Layer** `layer.select`
  Parameters: `{layer: id} or {index}, select?: bool (also select all of its artwork at the playhead, as a click on the layer's name does; nothing on a locked or hidden layer), add?: "toggle" (Ctrl-click: the layer joins or leaves the layers selected with the active one) | "range" (Shift-click: every layer from the active one to this one) → {layer: the active layer, layers: [the selected layers, top to bottom]}`
- **Move Layer To** `layer.move` · changes the document
  Parameters: `{layer? | layers?: [ids] (default: every layer selected in the layer list; they land together, in the order they had), before?: layer id | after?: layer id | into?: folder id} moves layers anywhere in the stack, as a drag in the timeline does; a folder, mask or guide moves with everything in it. before / after: it lands just above that layer, or just below it and whatever it holds, beside it (in the same folder, or under the same mask or guide: normal layers only). into: it becomes the first layer in that folder. None of them: the bottom of the stack, outside every folder`
- **Layer Type** `layer.set_type` · changes the document
  Parameters: `{type: normal|mask|masked|guide|guided, layer?}`
- **Onion Skin Layer** `layer.set_onion` · changes the document
  Parameters: `{onion?: bool (default: the other way), solo?: bool, layer?} whether onion skin draws the layer's frames around the playhead. solo: only this layer is onion-skinned (every other layer off); solo again on the only layer on turns them all back on (Alt-click)`
- **Layer Colour** `layer.set_color` · changes the document
  Parameters: `{color: "#rrggbb", layer?} the layer's colour: its outlines in outline mode and its bar on the timeline`
- **Layer Height** `layer.set_height` · changes the document
  Parameters: `{height: 100 | 200 | 300 (percent of a normal row), layer?} the layer's row height on the timeline`
- **Layer Opacity** `layer.set_opacity` · changes the document
  Parameters: `{opacity: 0..100 (percent), layer?} how strongly the layer shows, in the movie and every export: its artwork is drawn together and then faded, so its overlapping parts don't show through each other. A folder's opacity fades the layers in it; mask and guide artwork ignore it (ADR 0111) → {layer, opacity}`
- **Mask Type** `layer.set_mask` · changes the document
  Parameters: `{mask: coverage|alpha|luminance, layer?} how a mask layer reveals the layers it masks: coverage (its fills' area), alpha (its artwork's opacity: gradients and faded shapes make soft edges) or luminance (its brightness: white shows, black hides; SVG's mask) (ADR 0070)`
- **Get Layer Properties** `layer.properties`
  Parameters: `{layer?} the layer's name, type, mask type (mask layers), colour, outline, height (percent), opacity (percent), visible, locked, onion, and its effects when it has some (as layer.effects gives them)`
- **Layer Effects** `layer.set_effects` · changes the document
  Parameters: `{layer? | layers?: [ids] (default: every layer selected in the layer list), the colour effect as element.set_color_effect takes it (style?, alpha?, brightness?, tint?, tint_amount?, red_multiplier? … alpha_offset?), blend?: normal|layer|darken|multiply|lighten|screen|overlay|hardlight|add|subtract|difference|invert|alpha|erase, filters?: [..] (as element.set_filters takes them; [] removes them), clear?: true (no effects, before anything else given is set)} a colour effect, a blend mode and filters for everything the layer draws, on every frame, in the movie and every export (ADR 0141). Values not given are kept. Only layers that draw artwork take effects: folders, the camera, mask and guide layers are skipped → {layers: [changed], skipped: [ids], effects: the first one's}`
- **Frame Effects** `timeline.set_frame_effects` · changes the document
  Parameters: `{layer? | layers?: [ids] (default: every layer selected in the layer list), frame? (default: the playhead), and the values layer.set_effects takes} the same three for the span of the keyframe at the frame, inside the layer's own (ADR 0141): a classic or shape tween carries the colour effect and the filters to the next keyframe's. Layers with no keyframe there are skipped → {layers, skipped, frame: the keyframe's first frame, effects}`
- **Get Layer Effects** `layer.effects`
  Parameters: `{layer?, frame? (default: the playhead)} → {layer, takes: whether a layer of this type takes effects, effects: {color, blend, filters} (the layer's), keyframe: the first frame of the keyframe at the frame (null on an empty frame), frame_effects: that keyframe's (as authored), shown: {opacity (percent, with the layer's opacity), blend, filters: how many draw} at the frame}`
- **Camera** `camera.set` · changes the document
  Parameters: `{x?, y? (camera centre, stage px), dx?, dy? (pan by), zoom? (%, 5–2000), zoom_by? (factor), rotation? (°), rotate_by? (°), reset?: bool, frame?, and the colour effect as element.set_color_effect takes it: style?: none|brightness|tint|advanced, brightness? (%), tint? (#rrggbb), tint_amount? (%), red_multiplier? … blue_offset? (the camera has no opacity: no alpha values)}. On a frame a keyframe holds (no keyframe of its own, no tween) the edit lands on that keyframe, as an edit on the stage does, and the result says so: {keyframe (its frame), note}; insert a keyframe first to key the camera at the frame`
- **Camera Info** `camera.info`
  Parameters: `{frame?} → the camera at the frame (x, y, zoom %, rotation °, tint) and its frame on the stage`
- **Layer Depth** `layer.set_depth` · changes the document
  Parameters: ``{depth (px behind the stage, −500…10000; through the camera a deeper layer moves and scales less, and draws behind nearer ones), layer?, key?: bool (default: whether the layer's depth is keyed), frame? (default: the playhead)} with `key` sets a depth key at the frame (the first key away from frame 0 also keys frame 0 with the depth it had), so the depth tweens linearly between keys; `key: false` makes the depth one value again (ADR 0082)``
- **Remove Depth Key** `layer.remove_depth_key` · changes the document
  Parameters: `{layer?, frame? (default: the playhead)} removes the layer's depth key at the frame; removing the last one leaves the depth it had there`
- **Attach Layer to Camera** `layer.set_attached` · changes the document
  Parameters: `{attached?: bool (default: toggles), layer?} an attached layer stays where it is on screen while the camera moves (titles, HUDs); its depth plays no part (ADR 0082)`
- **Layer Depths** `layer.depths`
  Parameters: `{frame?} → {camera: bool, layers: [{layer, name, depth, keyed, key_here, attached}]} the layers that can have a depth, nearest first (ties in timeline order), at the frame`
- **Parent Layer** `layer.set_parent` · changes the document
  Parameters: ``{parent: layer id | null (null removes the parent), layer? (default: the active layer), layers?: [ids] (several at once), keep?: bool (default true)} layer parenting (ADR 0113): the layer's artwork follows the first object on the parent layer at every frame (position, rotation, scale, skew; not colour or filters), while keeping its own keys and tweens. With `keep` the layer stays where it is on stage at the playhead: every key is re-expressed for the new parent, in one undo step. A layer can't follow itself or a layer that follows it; folders, guides, the camera and armature layers can't follow, and folders, guides and the camera can't lead``
- **Layer Parents** `layer.parents`
  Parameters: `{frame?} → {layers: [{layer, name, parent, parent_name, ancestors: [ids, nearest first], children: [ids], can_follow, can_lead, space: [a, b, c, d, tx, ty] (the layer's own coordinates → the stage's at the frame)}]} top to bottom`
- **Add Bone** `bone.add` · changes the document
  Parameters: ``{from? (instance or shape id: the bone starts on it) | parent? (bone id: the bone starts on its end; for a bone inside a shape, on its joint), to (instance or shape id: the bone moves it as a whole), head?: [x, y] (the joint on a root, stage px, default its registration point; from something that hangs from a bone the joint is always that bone's end, so chains stay joined), tail?: [x, y] (default `to`'s registration point), name?} → {bone, layer}. Both go to an armature layer (made for the first bone). Instances and shapes mix in one armature: a bone inside a shape can carry an instance (parent), and a bone can end on a shape that then gets bones of its own (bone.add_in_shape with parent)``
- **Add Bone in Shape** `bone.add_in_shape` · changes the document
  Parameters: `{shape? (shape id: the first bone, or another bone from the shape), parent? (bone id: continue the chain from its end; a bone that ends on a shape starts that shape's first bone inside it), head?: [x, y] (the joint, stage px; default the parent bone's end), tail: [x, y] (stage px), name?} → {bone, layer, created, points, shape}. The first bone moves the shape to an armature layer of its own, as an object (merge drawing leaves it alone), unless a bone already moves it; the shape's points are bound to the nearest bones inside it. An armature may hold several shapes with bones`
- **Bind Points** `bone.bind` · changes the document
  Parameters: `{bone, points?: [point index…] (default every point; see bone.info with points), mode?: "only" (the points follow just this bone; default) | "add" (they share it with the bones they follow) | "remove" | "auto" (back to automatic binding)} → {bone, changed, bound (how many points the bone moves)}. A shape armature's binding: which points of the shape follow which bone`
- **Paint Weights** `bone.paint_weights` · changes the document
  Parameters: `{bone, at: [[x, y]…] (dab centres, stage px, at most 4096), radius? (px, 1–2000, default 20), strength? (0–100 at the centre, default 25), mode?: "add" (default) | "subtract" | "smooth", frame?} → {bone, changed, bound}. The Bind tool's brush: raises, lowers or evens out how much the bone moves the shape's points within the radius of each dab (a smooth falloff to the rim); each point's weights stay normalised (its other bones share what is left) and the points become hand-bound. A drag sends many in one gesture: one undo step`
- **Set Point Weight** `bone.set_weight` · changes the document
  Parameters: `{bone, points: [point index…] (see bone.info with points), weight (0–100: the bone's share of each point)} sets exactly how much the bone moves the points; their other bones share the rest in proportion (a point that followed only this bone gives the rest to its nearest other bones). Hand-bound`
- **Remove Bone** `bone.remove` · changes the document
  Parameters: `{bone} removes it and the bones below it → {removed, freed, unbound, layer, armature_removed}; the instances and shapes they moved go to a layer of their own as they look at the playhead (with the last bone, the whole armature does); a shape left with no bones inside stays as it looks there; asks first when the armature has more than one pose`
- **Joint Limits** `bone.set_limits` · changes the document
  Parameters: `{bone, constrain?: bool (false: turns freely), min?, max? (°, −360…360, from where it was drawn)} limits how far the joint turns, in every pose`
- **Joint Translation** `bone.set_translation` · changes the document
  Parameters: `{bone, axis: "x" | "y" (along the axes of what the bone starts on, as it is turned), enabled?: bool (false: the joint doesn't slide that way), constrain?: bool (false: slides freely), min?, max? (px, ±10,000, from where it was drawn)} lets the joint slide, in every pose; posing (bone.solve, the Selection tool) slides it only where turning can't reach`
- **Bone Spring** `bone.set_spring` · changes the document
  Parameters: `{bone, strength? (0–100: 0 is no spring; stiffer swings faster and lags less), damping? (0–100: how quickly the swing dies down; 100 absorbs it all)} secondary motion: the bone lags behind and swings past its pose as the bones it hangs from move, then settles. Evaluated, never stored: the keyed poses don't change`
- **Enable Springs** `bone.enable_springs` · changes the document
  Parameters: `{enabled: bool, layer? (the armature layer) | bone?} turns the armature's springs on or off (off: it plays its keyed poses exactly, as while posing)`
- **Pin Bone** `bone.pin` · changes the document
  Parameters: `{bone, pinned: bool} a pinned bone (and the bones it hangs from) stays put while dragging bones below it`
- **Pose Bone** `bone.pose` · changes the document
  Parameters: `{bone?, angle? (°, the joint angle: 0 as drawn), rotate_by? (°), slide_x?, slide_y? (px: how far the joint slides, within its translation limits), dx?, dy? (moves the whole armature), layer? (the armature layer, when no bone is given), frame?} keys the pose at the frame`
- **Drag Bone** `bone.solve` · changes the document
  Parameters: `{bone, x, y (stage px: where the bone's end goes), local?: [x, y] (the point dragged, in the bone's instance's space; default its end), frame?} → {reached, error (px), chain}; inverse kinematics turns the bone and the bones above it (limits respected, pinned bones kept)`
- **Armatures** `bone.info`
  Parameters: ``{frame?, layer?, points?: bool} → every armature on the scene at the frame: its bones with joint and end (stage px, as keyed), joint angle and limits (°), slide and translation limits (px), spring (0–100) and its swing at the frame (°, what the spring adds to the angle), pinned; whether springs are on; the armature's members and whether it is mixed; each shape with bones (shapes: its bones, how many points, and with points every point on the stage with the bones it follows), the shape each bone is inside and how many points it moves; `shape` and `points` are the first shape's``
- **Add Warp Pin** `warp.pin_add` · changes the document
  Parameters: `{element?, x, y (stage px, on the artwork)} → {element, pin, created}. Pins the artwork there (adding the mesh first if it has none), on every keyframe that bends the same mesh; nothing moves`
- **Move Warp Pin** `warp.pin_move` · changes the document
  Parameters: `{element?, pin, x?, y? (stage px: where the pin goes), dx?, dy? (stage px: by how much), frame?} → {element, pin, at}. Bends the artwork at the frame (keying it inside a tween); pins tween between keyframes`
- **Remove Warp Pin** `warp.pin_remove` · changes the document
  Parameters: `{element?, pin} removes the pin from every keyframe that bends the same mesh; the artwork follows the pins that are left`
- **Warp Mesh** `warp.info`
  Parameters: `{element?, frame?} → the artwork's warp at the frame: resolution, the mesh's columns, rows, vertices and triangles, whether it is bent, and its pins (id, where they show in stage px, and where they were placed on the artwork as drawn, in its own space)`
- **Property Keyframe** `motion.set_key` · changes the document
  Parameters: `{property: x|y|scale_x|scale_y|rotation|skew|alpha|brightness|tint (amount)|tint_red|tint_green|tint_blue (0..255)|red_multiplier|green_multiplier|blue_multiplier|alpha_multiplier (%)|red_offset|green_offset|blue_offset|alpha_offset (-255..255)|filter.<slot>.<blur_x|blur_y|strength (%)|angle|distance|brightness|contrast|saturation|hue> (a number of the object's filter at that place, 0 the first; ADR 0092)|filter.<slot>.<color|shadow_color|highlight_color|stop_<n>>_<red|green|blue (0..255)|alpha (%)> (a channel of one of the filter's colours, stop_0 the ramp's first stop)|filter.<slot>.<quality (1..3)|inner|knockout|hide_object (0 or 1)> (stepped: a key holds until the next one; ADR 0099), value (px, %, °), frame?, layer?} or {property: filter.<slot>.<color|shadow_color|highlight_color|stop_<n>>, color: "#rrggbb" or "#rrggbbaa"} to key a filter colour's four channels at once (colour properties of several styles compose into Advanced, ADR 0056)`
- **Remove Property Keyframe** `motion.remove_key` · changes the document
  Parameters: `{property? (default: every property; a filter colour such as filter.0.color names its four channels), frame?, layer?}`
- **Property Ease** `motion.set_ease` · changes the document
  Parameters: `{easing (as timeline.set_easing takes it, saved eases too), property? (default: every property; a filter colour such as filter.0.color names its four channels), frame? (inside the segment), layer?} (stepped properties hold their keys and take no ease)`
- **Motion Tween** `motion.info`
  Parameters: `{layer?, frame?} → the span's properties, keys, eases and values at the frame, its motion path, its anchors pinned to frames (pins) and where the object is`
- **Edit Motion Path** `motion.set_path` · changes the document
  Parameters: `{d: SVG path data in stage space (its first subpath; ends are the start and end positions), layer?, frame?}`
- **Remove Motion Path** `motion.clear_path` · changes the document
  Parameters: `{layer?, frame?}: back to the straight path the X/Y curves trace`
- **Orient to Path** `motion.orient` · changes the document
  Parameters: `{orient: bool, layer?, frame?}: turn the object as its motion path turns`
- **Add Motion Path Point** `motion.add_point` · changes the document
  Parameters: `{x, y, slop? (stage units, default 4) | segment, t (0..1), layer?, frame?}: an anchor on the motion path, its shape unchanged → {anchor}`
- **Delete Motion Path Points** `motion.delete_points` · changes the document
  Parameters: `{anchors: [index, ..] (as motion.info lists them; the ends stay), layer?, frame?}: the path refits through the rest`
- **Convert Motion Path Point** `motion.convert_point` · changes the document
  Parameters: `{anchor, smooth: bool, layer?, frame?}: smooth (handles in line) or corner (handles on the anchor)`
- **Move Motion Path** `motion.move_path` · changes the document
  Parameters: `{dx, dy, layer?, frame?}: the whole path with its object, keeping the timing`
- **Pin Motion Path Point** `motion.pin_point` · changes the document
  Parameters: `{anchor? (default: a new anchor where the object is), frame? (the frame to pin it to, between the first and last position keys), layer?}: the object passes the anchor exactly on that frame → {anchor, frame, pins}`
- **Unpin Motion Path Point** `motion.unpin_point` · changes the document
  Parameters: `{anchor? | frame?, layer?}: the anchor shapes the path only again; the X/Y keys of its frame go → {anchor, frame, pins}`
- **Move Property Keyframes** `motion.move_keys` · changes the document
  Parameters: `{keys: [{property, frame}, ..] (frames as motion.info lists them), by (frames; negative = earlier), layer?, frame? (in the span; default: the first key's)}: values and eases travel with their keys; no key moves outside the span or onto or past a key of its property that isn't moving (the move stops there); a pinned path point's X and Y keys move together → {by, keys}`
- **Span Length** `timeline.resize_span` · changes the document
  Parameters: `{frames (the new length), layer?, frame?, scale_keys?: false (keep a motion tween's keys where they are; default: they stretch in proportion, as dragging the span's end in Animate)}: later frames move with the end, as with F5 / Shift+F5 → {start, frames, scaled}`
- **Ease** `ease.info`
  Parameters: `{target: layer?, frame?, group? | property? | saved?} → the ease (as easing params take it), its label, and its curve as points (exact unless the preset is fitted)`
- **Set Ease** `ease.set` · changes the document
  Parameters: `{easing: a preset name | {classic: n} | {bezier: [..]} | {custom: ..} | {saved: name} | {plugin: id, ease: id} (the tween keeps the sampled curve) | {sampled: ..}, layer?, frame?, group? | property? | saved?}`
- **Add Ease Point** `ease.add_point` · changes the document
  Parameters: `{t: time 0..1 on the curve (its shape stays), layer?, frame?, group? | property? | saved?} → {index}`
- **Move Ease Point** `ease.move_point` · changes the document
  Parameters: `{index, x (time, kept between its neighbours), y (value, may overshoot), layer?, frame?, group? | property? | saved?} (the ends stay at (0, 0) and (1, 1))`
- **Move Ease Handle** `ease.move_handle` · changes the document
  Parameters: `{index, handle: in|out, x, y (absolute; x stays between the point and its neighbour), layer?, frame?, group? | property? | saved?} (a smooth point's other handle turns with it)`
- **Delete Ease Point** `ease.delete_point` · changes the document
  Parameters: `{index (not an end), layer?, frame?, group? | property? | saved?}`
- **Convert Ease Point** `ease.convert_point` · changes the document
  Parameters: `{index, smooth: bool (handles in line) or corner (handles on the point), layer?, frame?, group? | property? | saved?}`
- **Ease Properties Separately** `ease.separate` · changes the document
  Parameters: `{separate: bool, layer?, frame?}: a classic tween with one ease per property group (each starting from the tween's), or one ease for all (the groups' own go)`
- **Save Ease** `ease.save` · changes the document
  Parameters: `{name, easing? (default: the target's ease), replace?: bool, layer?, frame?, group? | property?} → saved in the document, offered with the presets`
- **Delete Saved Ease** `ease.delete` · changes the document
  Parameters: `{name} (tweens using it keep their curves)`
- **Rename Saved Ease** `ease.rename` · changes the document
  Parameters: `{name, to}`
- **Eases** `ease.list`
  Parameters: `{} → the presets (name, label, family, direction), the eases saved in the document, and the installed ease plug-ins' eases ({plugin, ease} as easing params take them)`
- **Copy Ease** `ease.copy`
  Parameters: `{layer?, frame?, group? | property? | saved?}: the ease, for ease.paste`
- **Paste Ease** `ease.paste` · changes the document
  Parameters: `{layer?, frame?, group? | property? | saved?}: the copied ease onto this target`
- **Move Shape Hint** `tween.move_hint` · changes the document
  Parameters: `{hint: a..z, x, y, side?: start|end (default: the side the frame shows), layer?, frame?} (snaps to the nearest shape edge on that keyframe)`
- **Remove Shape Hint** `tween.remove_hint` · changes the document
  Parameters: `{hint: a..z, layer?, frame?} (later letters move down one)`
- **Shape Hints** `tween.hints`
  Parameters: `{layer?, frame?} → the shape tween's hints: letter, start and end points, and whether each is on an edge`
- **Go to Scene** `scene.select`
  Parameters: `{scene: index}`
- **Artwork on Multiple Frames** `frames.artwork`
  Parameters: `{first, last} lists every element Edit Multiple Frames shows in frames first..=last (0-based): [layer, frame (its keyframe's first frame), id] with stage bounds; the playhead's elements as they look there`
- **Move on Multiple Frames** `frames.edit_multiple` · changes the document
  Parameters: `{first, last, dx, dy, items?: [[layer, frame, id], ..], merge?: bool} moves artwork on every keyframe within frames first..=last (0-based) on visible, unlocked layers, as Edit Multiple Frames does: the items given (a keyframe's first frame and an element id), or all of them; a motion tween's path and X/Y keys move with its object; raw shapes merge again where they land unless merge is false; one undo step; answers the items after the move`
- **Transform on Multiple Frames** `frames.transform` · changes the document
  Parameters: `{first, last, items?, merge?, a, b, c, d, e, f} (an affine in stage space) | {rotate? (degrees), scale_x?, scale_y?, skew_x?, skew_y? (degrees), pivot?: [x, y] (default: the centre of every item's bounds together)} transforms the items on each keyframe about one shared pivot, as Free Transform does with Edit Multiple Frames on; one undo step`
- **Align on Multiple Frames** `frames.align` · changes the document
  Parameters: `{first, last, edge: left|hcenter|right|top|vcenter|bottom, items?, to_stage? (default: one item aligns to the stage), merge?} lines the items up with the edge of their bounds together (or the stage's), each on its own keyframe`
- **Clear on Multiple Frames** `frames.delete` · changes the document
  Parameters: `{first, last, items?} deletes the items (default: everything shown) from their keyframes`
- **Copy on Multiple Frames** `frames.copy`
  Parameters: `{first, last, items?} copies the items (default: everything shown), remembering each one's keyframe: Paste on Multiple Frames puts them back keyframe by keyframe, Paste puts them all on the current frame`
- **Cut on Multiple Frames** `frames.cut` · changes the document
  Parameters: `{first, last, items?} frames.copy, then frames.delete`
- **Paste in Place on Multiple Frames** `frames.paste` · changes the document
  Parameters: ``{first, last, layer?} pastes in place onto the keyframes within the markers: artwork copied from several keyframes onto the keyframe covering the frame each came from (on the layers it came from when it came from several, else on `layer` or the active layer); artwork copied on one frame onto every keyframe of the layer; raw shapes merge where they land``
- **Merge on Multiple Frames** `frames.merge` · changes the document
  Parameters: `{first, last, items} the raw shapes among the items merge again with what they touch on their keyframes (the end of a drag made with merge: false); answers the items after the merge`
- **Rectangle** `draw.rect` · changes the document
  Parameters: `{x, y, w, h, radius?, fill?, stroke?, stroke_width?, profile?, cap?, join?, style?, dash?, object?}`
- **Oval** `draw.ellipse` · changes the document
  Parameters: `{x, y, w, h, fill?, stroke?, stroke_width?, profile?, cap?, join?, style?, dash?, object?}`
- **PolyStar** `draw.star` · changes the document
  Parameters: `{cx, cy, outer (the corners' radius), shape?: star|polygon (default star; the PolyStar Tool Settings, ADR 0080), sides? (or points; 3..64, default 5), point_size? (0..1, default 0.5: how deep a star's points are, 1 is the polygon through its tips), inner? (an exact inner radius instead of point_size), fill?, stroke?, stroke_width?, profile?, cap?, join?, style?, dash? (the line style), object?}`
- **Line** `draw.line` · changes the document
  Parameters: `{x0, y0, x1, y1, stroke?, stroke_width?, profile? (a width profile name or [[t, left, right], ..]), cap?, join?, miter?, style?, dash?, dash_offset?, dot_spacing? (the line style, as stroke.set_style; default: the tool's), object? (true: a drawing object; default: Object Drawing, off: it merges with the raw shapes it touches)}`
- **Object Drawing** `draw.object_drawing` · **J**
  Parameters: `{on?: bool} (default: toggle)`
- **Select Elements** `element.select`
  Parameters: ``{ids: [..], add?: bool, toggle?: bool, layer?} selects elements on any visible, unlocked layer at the playhead (ids are unique; `layer` looks only there); `toggle` takes each one that is selected out of the selection and adds the others (Shift+Space on a stage element); the active layer becomes the first one's unless it has some of them``
- **Select at Point** `element.pick`
  Parameters: ``{x, y, add?: bool, view?: stage|camera, slop?: number} the topmost element there on a visible, unlocked layer; slop adds hit tolerance in stage or camera output units (default 2); `add` (Shift) adds it to the selection, or lets go of it, on any layer; with `view: camera` the point is on the movie's picture as the camera shows it (each layer through its depth)``
- **Move** `element.translate` · changes the document
  Parameters: ``{dx, dy, snap?, from?: [x, y]} moves the selection, on every layer; with `snap` (a distance) one of its corners or ends, or its box's corners or centre (the nearest to `from`), then snaps within that distance by the snap engine's priority (ADR 0076): a point, guide, line or fill edge of the rest, the grid, a whole pixel``
- **Transform** `element.set_transform` · changes the document
  Parameters: `{x?, y?, sx?, sy?, rotation? (degrees)} x and y place the registration point. A new scale or rotation alone is applied about a symbol instance's transformation point when it has one (modify.transformation_point), else about the registration point`
- **Fill Colour** `element.set_fill` · changes the document
  Parameters: `{color: "#rrggbb" | "#rrggbbaa" | null, or on: true | false, or alpha: 0..1 (alone: only the opacity of each selected solid fill, which keeps its colour; gradient and bitmap fills are left as they are → {changed})} (the alpha is the fill's own; 00 is a clear fill, not the same as null. on: false turns the fill off like null; on: true puts back the fill each shape had before, else the tool's fill colour. With only raw lines selected the fill goes to what they surround)`
- **Stroke** `element.set_stroke` · changes the document
  Parameters: `{on?: true | false (false removes the stroke like color: null; true puts back the stroke each shape had before, else the tool's), color?: "#rrggbb" | "#rrggbbaa" | null, width?, profile?: uniform|taper_both|taper_start|taper_end|bulge|pinch | [[t, left, right], ..], cap?, join?, miter?, style?, dash?, dash_offset?, dot_spacing? (as stroke.set_style)}`
- **Alpha** `element.set_alpha` · changes the document
  Parameters: `{alpha: 0..1} sets the alpha multiplier and keeps the rest of the colour effect (None becomes Alpha; Brightness and Tint become Advanced below 1)`
- **Colour Effect** `element.set_color_effect` · changes the document
  Parameters: `{style?: none|brightness|tint|advanced|alpha (default: the style the values belong to, else each element's own), alpha? (%, 0..100), brightness? (%, -100..100), tint? (#rrggbb), tint_amount? (%, 0..100), red_multiplier?, green_multiplier?, blue_multiplier?, alpha_multiplier? (%, -100..100), red_offset?, green_offset?, blue_offset?, alpha_offset? (-255..255)} on every selected element (ADR 0056); values not given keep each element's own. A new style starts from the look it can keep: Advanced is exactly the effect before, Alpha keeps the opacity, Brightness and Tint start at 0 %. The camera has no opacity (no Alpha style, alpha multiplier or offset)`
- **Blending** `element.set_blend` · changes the document
  Parameters: `{mode: normal|layer|darken|multiply|lighten|screen|overlay|hardlight|add|subtract|difference|invert|alpha|erase} on the selected movie clip and button instances`
- **Filters** `element.set_filters` · changes the document
  Parameters: `{filters: [{type: blur|drop_shadow|glow|bevel|gradient_glow|gradient_bevel|adjust_color, …values, enabled?: bool (default true; false switches it off, keeping its settings)}]} replaces the selected movie clip and button instances' filters (in order; [] removes them). Bevel: shadow_color, highlight_color, side: inner|outer|full, knockout; gradient filters: stops: [{offset 0..1, color "#rrggbbaa"}] (Gradient Glow's start and Gradient Bevel's middle stay transparent)`
- **Looping** `element.set_loop` · changes the document
  Parameters: `{loop?: loop|play_once|single_frame, first_frame? (0-based), keyframe?: true (the change starts at the playhead: a keyframe is made there first when the frame is inside a longer one, as the Frame Picker's Create Keyframe does; a motion tween's span stays whole)} for the selected symbol instances → {instances, keyframe: whether one was made}`
- **Symbol Type** `symbol.set_kind` · changes the document
  Parameters: `{kind: graphic|movie_clip|button, symbol?: id (default: the symbols of every selected instance)}`
- **9-Slice Scaling** `symbol.set_scale_grid` · changes the document
  Parameters: `{symbol?: id (default: the symbol open for editing, else the selected instance's), on?: bool, left?, right?, top?, bottom? (guide positions in the symbol's space)} turns a symbol's guides for 9-slice scaling on or off, or moves them (ADR 0055). Turning them on brings back the guides it had when they were turned off (ADR 0057), else puts them a quarter of the way in from each edge of the symbol's artwork; moving one turns them on. Scaled instances then keep the corners outside the guides unscaled, stretch the edges one way and the centre both ways → {symbol, scale_grid: {left, right, top, bottom} | null}`
- **Instance Name** `element.rename` · changes the document
  Parameters: `{name}`
- **Place on Stage** `library.place` · changes the document
  Parameters: `{symbol | bitmap | sound: id, x?, y?} or {items: [{symbol | bitmap | sound: id}, ..], x?, y?} → {element, elements, sound?}: symbols and bitmaps centred on x, y (default: the stage centre; inside an open symbol, in its space) in the active layer's keyframe at the playhead, selected; a sound goes onto that keyframe, its span grown to fit (one sound per keyframe). One undo step`
- **Create Array** `array.create` · changes the document
  Parameters: `{mode: linear|radial|grid, count: 1..500 (linear and radial, includes original), create_unique_symbols?: bool, dx?, dy?, start_x?, start_y? (linear), center_x?, center_y?, radius?, start_angle?, sweep_angle?, closed_loop?, spiral_offset?, drift_x?, drift_y?, rotate? (radial), rows?, columns?, start_x?, start_y?, spacing_x?, spacing_y?, flip_on_reverse?, property_distribution?: x|xy|y, stagger?: {accumulate?: bool, rows?: {enabled?: bool, every?: positive integer, x?: number, y?: number}, columns?: {enabled?: bool, every?: positive integer, x?: number, y?: number}} (grid), stacking?: back_to_front|front_to_back, source_values?: bool, property_stops?: [{offset: 0..1, alpha?: 0..1 (-1..1 for Advanced), color_effect?: document Colour Effect object, filters?: [{type: blur|drop_shadow|glow|bevel|gradient_glow|gradient_bevel|adjust_color, ...values}, ...], blurs?: [{blur_x: 0..255, blur_y: 0..255}, ...] (legacy alternative), scale_x?: -100..100, scale_y?: -100..100, rotation?: -100000..100000, outbound_ease?: named ease}, ...] (2..15), alpha_stops?: [{offset: 0..1, alpha: 0..1}, ...] (2..15, legacy alternative), easing?: {mode?: global|per_segment, preset?: named ease (e.g. Linear, QuadIn, BackOut, ElasticInOut), distribution?, transform?, colour_effect?, filters?}}. Filter lists match the source's supported entries in stack order. Omitted or empty lists use the source values. Legacy blurs lists follow only the Blur entries. Copies preserve source filter types, order, enabled states, Blur quality and disabled Adjust Color values. Drop Shadow, Glow, Bevel, Gradient Glow and Gradient Bevel quality and switches, including filter type settings, hold until the next authored stop without easing. Drop Shadow, Bevel, Gradient Glow and Gradient Bevel angles take the shortest arc. An omitted stops field inherits the source ramp. Authored ramps keep the source stop count and order, with a transparent pin at 0% for Gradient Glow or 50% for Gradient Bevel. Adjust Color values interpolate directly, including signed Hue in degrees. Legacy filter lists may omit all entries of Gradient Bevel or Adjust Color to keep their source values. Easing defaults to Global Linear with all four families enabled. In Per Segment mode each stop eases toward the next using outbound_ease (default Linear). If no stop supplies outbound_ease, preset supplies the legacy shared segment curve. With source_values enabled, scale, rotation and colour are authored instance values and omitted properties use the source values. Otherwise, scale and rotation are relative, colour effects compose over the source, and older calls without color_effect keep absolute alpha. Alpha is the stop effect's alpha multiplier. Radial sweep defaults to 360 degrees. Closed loop defaults to true, uses count intervals and limits sweep to one turn. Open mode uses count minus one intervals. spiral_offset changes radius down to zero and drift_x/drift_y move the centre. All three rates default to zero and are measured in pixels per turn. Grid defaults to 3 rows and 3 columns with 60 px spacing on both axes. Rows times columns must be 1..500 (includes original). Grid places registration points in row-major order, even with negative spacing. Flip on Reverse defaults to true and reflects artwork around its registration point along each occupied axis with negative spacing. Grid uses an evenly spaced base lattice. Grid property distribution defaults to xy (row-major order). With x, properties and their easing repeat across rows. With y, they repeat across columns. A one-instance sampling axis uses the start of the progression. Grid stagger rows and columns default to disabled with every=2 and stage offsets of (50, 0) and (0, 50) px respectively. Offsets add at intersections. With accumulate off, every Nth row or column gets one offset. With accumulate on, each qualifying row or column adds an offset that persists on subsequent rows or columns. The first row and first column never add an offset, including when every=1. Stagger leaves the base direction and property sampling intact. Requires exactly one selected symbol instance on the active layer. Moves the original to position 1, bakes the copies and selects them all. With create_unique_symbols (default false), each instance references a separate copy of the original definition in its Library folder. Names continue the highest numbered suffix in the same naming family. Instance properties and shared nested Library references are preserved.`
- **Create Timeline Animation** `array.create_timeline` · changes the document
  Parameters: `{duration: frames (at least 2), animation?: classic|hold (Linear, default classic) or motion (Radial, default motion), mode?: linear|radial (center_x, center_y, radius?, start_angle?, sweep_angle?, closed_loop?, spiral_offset?, drift_x?, drift_y?, rotate?), start_x?, start_y?, end_x?, end_y?, count?: 1..500 (Hold samples only), property_stops?, easing?}. Stops use the authored instance values from array.create with source_values enabled. Converts one Symbol exposure on the active layer at the playhead.`
- **Move Guide** `view.guide_move` · changes the document
  Parameters: ``{index, at} moves this scene's guide `index` (as view.aids lists them) to `at`; refused while guides are locked``
- **Delete Guide** `view.guide_delete` · changes the document
  Parameters: ``{index} removes this scene's guide `index`; refused while guides are locked``
- **Marquee Takes Touched Objects** `view.select_touching`
  Parameters: `{on?: bool} (default: toggle) the marquee takes the objects it only touches (on, as AniCraft starts) or only the objects wholly inside it; kept with the preferences`
- **Rulers, Grid and Guides** `view.aids`
  Parameters: `{} whether the rulers, grid and guides show and snap, whether selection edges are hidden, whether the marquee takes objects it only touches (select_touching), the grid's and guides' settings, and this scene's guides [{axis, at}, ..]`
- **Combine Objects** `modify.combine` · changes the document
  Parameters: `{op: union|intersect|punch|crop} combines the selected shapes on the active layer, bottom to top as they are stacked (ADR 0073). union: one drawing object of everything (a group of the merged pieces when they have more than one colour or keep lines); intersect: the area every one covers, in the topmost's fill and stroke; punch: the topmost's area cut out of each of the others; crop: each of the others cut to the topmost's area. Punch and crop remove the topmost. A result of one fill (or one line) is a drawing object, one of several is a group of raw shapes → {op, created}`
- **List Library** `library.items`
  Parameters: ``{} every folder (id, name, parent, path) and item (symbol | bitmap | sound id, kind, name, folder, path, uses, unused) in Library order; `uses` counts instances, bitmap fills and keyframe sounds once per keyframe``
- **New Folder** `library.new_folder` · changes the document
  Parameters: `{name? (default: the next free “Folder n”), parent?: folder id} → {folder, name}; names are unique within a folder (case aside) and can't hold “/”`
- **Rename** `library.rename` · changes the document
  Parameters: `{symbol | bitmap | sound | folder: id, name} renames a Library item or folder; the name must be free in its folder (case aside) and can't hold “/”`
- **Move to Folder** `library.move` · changes the document
  Parameters: `{items: [{symbol | bitmap | sound | folder: id}, ..], to: folder id | null (the top level)} moves items and folders (with what they hold) into a folder; a folder can't go inside itself, and a name the folder already has stops the move`
- **Duplicate Symbol** `library.duplicate` · changes the document
  Parameters: `{symbol, name? (default: “<name> copy”)} → {symbol, name}: a copy in the same folder, with its own layers and elements and no linkage class`
- **Delete** `library.delete` · changes the document
  Parameters: `{items: [{symbol | bitmap | sound | folder: id}, ..]} deletes items and folders with everything in them; instances of deleted symbols, shapes filled with deleted bitmaps and keyframes' deleted sounds go too (asks first when anything deleted is in use or a folder isn't empty)`
- **Select Unused Items** `library.unused`
  Parameters: `{} → {items: [..]} the items nothing in the movie reaches: not in a scene, nor inside a symbol that is; symbols with a linkage class count as used`
- **Delete Unused Items** `library.delete_unused` · changes the document
  Parameters: ``{} deletes every item `library.unused` lists (asks first)``
- **Allow Smoothing** `library.set_smoothing` · changes the document
  Parameters: `{bitmap, on?: bool (default: toggle)} whether the bitmap is filtered when scaled or turned (off: hard-edged pixels)`
- **Swap Bitmap** `element.swap_bitmap` · changes the document
  Parameters: `{bitmap} the selected bitmaps and bitmap-filled shapes show another bitmap: a placed bitmap keeps its transform and top-left corner and takes the new bitmap's size; a bitmap fill keeps its shape and fill transform`
- **Swap Symbol** `element.swap_symbol` · changes the document
  Parameters: `{symbol} the selected instances show another symbol, keeping their transform, colour effect, blending, filters, looping, actions and instance name`
- **List Symbol Frames** `library.symbol_frames`
  Parameters: `{symbol? (default: the selected instance's), from?: first frame to list (0-based, default 0), limit? (default 200, at most 1000; fewer on a timeline with very many layers), keyframes?: true (only frames where a keyframe starts)} → {symbol, name, kind, frames: the timeline's length, list: [{frame, key: whether a keyframe starts there, label?}], next: where the next page starts (null at the end), instance: {id, loop: loop|play_once|single_frame, first_frame, shown: the frame it shows at the playhead} for the selected instance of it (null without one)}. Choose a frame with element.set_loop {first_frame}`
- **Drop** `draw.drop` · changes the document
  Parameters: `{} the selected raw shapes cut and join the raw shapes they touch (after a move), on each layer`
- **Float** `draw.float` · changes the document
  Parameters: `{} the selected raw shapes stay whole, on top of the drawing, until they are deselected: then they cut and join what they lie on (as the editor leaves a moved selection, ADR 0122)`
- **Select Connected** `element.select_connected`
  Parameters: `{x, y, add?, slop?} a raw stroke and the strokes joined to it, or a raw fill and the strokes on and in it`
- **Transform** `modify.transform` · changes the document
  Parameters: `{a, b, c, d, e, f, origin?: selection|registration|center (default selection)} affine applied in stage space (free transform), to the selection on every layer. With origin registration or center, the matrix's scale, rotation and skew are applied to each selected object about its own point instead (see modify.transform_origin) and its move (e, f) is left out`
- **Set Transformation Point** `modify.transformation_point` · changes the document
  Parameters: `{x, y} (stage space, as modify.transform) moves the selected symbol instances' transformation point there (the white circle Free Transform shows): what each then turns, scales and skews about with Free Transform, the Modify › Transform commands, the Properties fields and in tweens. It is kept with the instance, in the instance's own space, so it travels with it. Anything else has no point of its own to keep (ADR 0111) → {set, x, y}`
- **Pen Path** `draw.path` · changes the document
  Parameters: `{d: SVG path data (stage space), fill?, stroke?, stroke_width?, object?}`
- **Pencil Stroke** `draw.freehand` · changes the document
  Parameters: `{points: [[x, y], ..], mode?: "smooth"|"straighten"|"ink", tolerance? (stage units), closed?, stroke?, stroke_width?, object?}`
- **Move Points** `path.move_points` · changes the document
  Parameters: `{id (a shape, or text on a path: the path it follows, ADR 0107), points: [[cmd, slot], ..], dx, dy, smooth?: bool} (a handle moved alone at a smooth anchor turns the other one with it, keeping its length, unless smooth is false: Alt breaks the pair)`
- **Add Anchor Point** `path.add_point` · changes the document
  Parameters: `{id, x, y, slop?}`
- **Delete Anchor Points** `path.delete_points` · changes the document
  Parameters: `{id, cmds: [..]}`
- **Convert Anchor Point** `path.convert_point` · changes the document
  Parameters: `{id, cmd, smooth: bool, handle?: [dx, dy]} (with smooth and handle, sets mirrored handles at anchor + (dx, dy) after and anchor - (dx, dy) before; zero handle makes no change)`
- **Continue Path** `path.extend` · changes the document
  Parameters: `{id, d: SVG path data (stage space) of the new piece, drawn away from the end it continues, end?: "end" | "start" (default end), close?: bool}: continues an open path (one subpath, not closed) from one of its ends, as the Pen does (ADR 0115). The piece joins the path's own end point (its M is where the pen started and isn't kept); with close the path is closed after it`
- **Bend Segment** `path.bend_segment` · changes the document
  Parameters: ``{x, y, dx, dy, id?, cmd?, t?, slop?, merge?: bool} the segment at (x, y) (of shape `id`, else the one there) bends so that point moves by (dx, dy), its ends staying; a raw shape's copies of the edge bend with it and merge again (unless merge is false)``
- **Move Point** `raw.move_point` · changes the document
  Parameters: ``{x, y, to_x, to_y, with?: [[x, y], ..], points?: [[id, cmd], ..], snap?, slop?, merge?: bool} moves the corner or end at (x, y), with every raw shape that shares it, to (to_x, to_y), snapped within `snap` to points, lines and fill edges (while Snap to Objects is on); the anchors at `with` move by as much; returns the points to pass on while a drag goes on``
- **Select Parts** `raw.select_rect` · changes the document
  Parameters: ``{x0, y0, x1, y1, add?: bool, touch?: bool} the marquee, on every visible, unlocked layer: the parts of raw fills and strokes under the rectangle (cut at its edges, per layer) and the objects it touches, or with `touch` false only the objects wholly inside it (default: as view.select_touching is set)``
- **Lasso Selection** `raw.select_area` · changes the document
  Parameters: `{points: [[x, y], ..] (a loop in stage coordinates, closed automatically; 3..=10000 points, refuse more; self-intersecting loops use the even-odd rule; the Lasso's Polygon mode sends its corners), add?: bool} → {selected, cut, whole: raw shapes the loop crosses that were selected whole because they could not be cut (too much to cut at once, or on a frame a tween draws)}. The Lasso, on every visible, unlocked layer: the parts of raw fills and strokes inside the loop (cut at its edges, per layer) and the objects whose bounding box (all four corners, with no loop edge crossing its interior) lies wholly inside it; fewer than 3 distinct points or zero area behaves like a zero-size marquee`
- **Merge Shapes** `raw.merge` · changes the document
  Parameters: `{ids?: [..]} the raw shapes (default: the selection) merge again with the raw shapes they touch, in place`
- **Selection Tool Target** `raw.hit`
  Parameters: `{x, y, slop?, point_slop?} what a Selection-tool drag from (x, y) takes: a point, a segment to bend, a fill, or an object`
- **Subselect** `raw.subselect`
  Parameters: `{x, y, add?: bool, slop?} the Subselection tool's click: the raw stroke or fill at (x, y) and every raw shape connected to it are selected, to show their anchors (an object there is selected alone); returns the anchors and, on an edge, its ends`
- **Subselect Rectangle** `raw.subselect_rect`
  Parameters: `{x0, y0, x1, y1, add?: bool} the Subselection tool's marquee, on the active layer only: the shapes it touches are selected whole (raw ones with every raw shape connected to them); returns the raw anchors inside it`
- **Raw Points** `raw.points`
  Parameters: `{ids?: [..]} the anchors of raw shapes (default: the selection), once per position, and the handles of their curved segments`
- **Move Handle** `raw.move_handle` · changes the document
  Parameters: ``{id, cmd, slot: 1|2, dx, dy, smooth?: bool, merge?: bool} moves a handle (control point `slot` of segment `cmd` of shape `id`, as `raw.points` lists it) by (dx, dy): the curve changes in every raw shape that has that edge, and they merge again (unless merge is false); at a smooth anchor the other handle turns to stay opposite, keeping its length (unless smooth is false: Alt breaks the pair)``
- **Add Anchor Point** `raw.add_point` · changes the document
  Parameters: `{x, y, slop?} adds an anchor on the raw line or fill edge at (x, y): every raw shape with that edge gets it, and the curve keeps its shape; returns where it is`
- **Delete Anchor Points** `raw.delete_points` · changes the document
  Parameters: `{points: [[x, y], ..]} deletes the raw anchors at those positions (as raw.points lists them): every shape that has one is joined across it, so the drawing stays connected; a free end shortens its line; a shape left with nothing is removed; a point where three or more edges meet is kept`
- **Convert Anchor Points** `raw.convert_points` · changes the document
  Parameters: `{points: [[x, y], ..], smooth: bool, handle?: [dx, dy], merge?: bool} makes the raw anchors at those positions smooth (their handles in one line; with handle, mirrored at anchor ± (dx, dy)) or corners (handles drawn in), in every shape that has them, and merges again (unless merge is false); returns {converted, changed, ids (the resulting element ids after any merge), merged}`
- **Snap Point** `draw.snap`
  Parameters: ``{x, y, snap, moving?: bool} where a point drawn at (x, y) snaps within `snap` stage units, by the snap engine's priority (ADR 0076): an anchor (Snap to Objects), a guide (Snap to Guides), a line or fill edge, the grid (Snap to Grid), a whole pixel (Snap to Pixels); `moving`: the selection is what moves (a Free Transform handle), so it isn't a target; returns {x, y, snapped: {x, y, to: point|guide|line|grid|pixel} | null}``
- **Replace** `find.replace` · changes the document
  Parameters: ``{the find.search query, with: text (kind text; $1 and ${name} insert groups when regex) | family (font) | #rrggbb (color; each place keeps its alpha) | library id (symbol, sound, bitmap), at?: one hit as find.search returned it (Replace); without `at`, every hit (Replace All, one undo step; asks first above 100 places)} → {replaced, skipped, notes}``
- **Go to Found Item** `find.goto`
  Parameters: ``{layer?: id (its scene or symbol is found), scene?: index, symbol?: id, path?: [{layer, frame, element}] (instances to open in place from `scene`, or from `symbol` opened alone), frame?, element?} goes there: closes open symbols, switches scene or opens the symbol (in place through an instance that uses it when there is one), picks the layer and frame and selects the element``
- **Movie Explorer** `explorer.tree`
  Parameters: `{scope?: document (default) | scene, show?: {text?, symbols?, scripts?, media?, frames? (layers and keyframes)} (each default true), definitions?: bool (the Library's symbols; default true), expanded?: [row keys] (default: the top rows), all?: bool (everything open), filter?: text (rows whose names hold it, and the rows above them), offset?, limit? (default 1000, at most 10000)} → {rows: [{key, depth, kind, type?, name, extra, frame?, children, open, go: find.goto params}], total, truncated}`
- **Brush Stroke** `draw.brush` · changes the document
  Parameters: `{points: [[x, y], [x, y, pressure 0..1 (clamped)] or [x, y, pressure, altitude, azimuth] (the pen's tilt in degrees: altitude 90 upright to 0 flat, azimuth the way it leans, clockwise from +x)], ..] (one point paints a dab), preset? (a brush from brush.preset_list, by key or name: its settings are the defaults for the rest), size? (stage units, default 10), shape?: round|square, angle? (degrees), roundness? (5..100 %, default 100), smoothing? (0..100, default 50), curve?: linear|soft|firm|[[pressure, output], ..] (how pressure maps, both 0..1), pressure_size? (default true: pressure varies the size from 10 to 100 %), pressure_opacity? (default false: the stroke's average pressure sets its opacity), taper_start?, taper_end? (0..50 % of the stroke's length), spacing? (0 continuous, or 5..1000 % of the size between dabs), jitter? (0..50 % of the size: a ragged edge), texture? (0..100 %: a paper grain of holes through the paint), scatter? (0..200 % of the size: dabs thrown either side of the line, varied in size), tilt_angle? (the pen's tilt turns the tip: its angle plus the azimuth), tilt_width? (the pen's tilt widens the tip, up to twice as wide flat; also the Paint Brush's width), as_stroke? (default false; true: the Paint Brush, a variable-width stroke in the stroke colour, editable with the Width tool), mode?: normal|fills|behind|selection|inside (Paint Normal covers fills and lines, Paint Fills leaves lines, Paint Behind paints only empty areas, Paint Selection only inside the selected fills, Paint Inside only inside the fill the stroke starts on or the empty area closed off around it; ADR 0080), color? (default: the fill colour, or the stroke colour as a stroke), unit? (stage units per screen point, default 1: smoothing and accuracy follow it), object? (default the Object Drawing setting; a fill that is not fully opaque is its own shape, so it composites over what is behind it)}`
- **Brush Presets** `brush.preset_list`
  Parameters: `{} the built-in brushes and yours, with their settings`
- **Save Brush** `brush.preset_save`
  Parameters: `{name, from? (a preset to start from; default: the plain brush), size?, shape?, angle?, roundness?, smoothing?, curve?, pressure_size?, pressure_opacity?, taper_start?, taper_end?, spacing?, jitter?, texture?, scatter?, tilt_angle?, tilt_width? (as draw.brush)} saves a brush of your own (replacing yours of that name; kept in your preferences)`
- **Rename Brush** `brush.preset_rename`
  Parameters: `{name, to}`
- **Delete Brush** `brush.preset_delete`
  Parameters: `{name} deletes a brush of your own (asks first: it can't be undone)`
- **Export Brushes** `brush.preset_export`
  Parameters: `{path, names? (default: all yours)} writes your brushes to a brush set file (JSON)`
- **Import Brushes** `brush.preset_import`
  Parameters: `{path} adds the brushes in a brush set file to yours (a name you have already gets a number)`
- **Move Filter** `filter.move` · changes the document
  Parameters: ``{from, to, of?: selection|layer|frame (default selection; layer: the filters of the layers selected in the layer list, frame: of their keyframes at the playhead, ADR 0141; with them layer? | layers? and frame? as layer.set_effects takes them)} moves the filter at index `from` (0 is the first, applied first) to index `to` in the lists of the selected movie clips, buttons and text; the order changes how they draw``
- **Enable Filter** `filter.enable` · changes the document
  Parameters: `{enabled: bool, index? (default: every filter), of? (as filter.move)} switches a filter on or off; a filter switched off keeps its settings and draws nothing`
- **Remove Filter** `filter.remove` · changes the document
  Parameters: `{index? (default: every filter), of? (as filter.move)} removes a filter from the selected movie clips, buttons and text`
- **Copy Filters** `filter.copy`
  Parameters: `{index? (default: every filter), of? (as filter.move: the first such layer's, or its keyframe's)} copies the filters of the selected movie clip, button or text (one, or all), for Paste Filters`
- **Paste Filters** `filter.paste` · changes the document
  Parameters: `{replace? (default false: added after their own), of? (as filter.move)} pastes the copied filters onto the selected movie clips, buttons and text`
- **Filter Presets** `filter.preset_list`
  Parameters: `{} → {presets: your filter presets, each a name and its filters; builtin: the built-in ones (ADR 0099), each with its name, filters and whether you have hidden it}`
- **Save Filter Preset** `filter.preset_save`
  Parameters: `{name, filters? (a list as element.set_filters takes; default: the selected object's, or with of: layer | frame the layer's or its keyframe's)} saves a filter preset of your own (kept in your preferences; a name you have already is replaced, after asking; a built-in preset's name is refused)`
- **Apply Filter Preset** `filter.preset_apply` · changes the document
  Parameters: `{name: one of yours, or a built-in one (Soft Shadow, Hard Shadow, Neon Glow, Outline, Emboss, Engrave, Soft Focus, Greyscale), of? (as filter.move)} gives the selected movie clips, buttons and text the preset's filters, replacing theirs (as Animate does)`
- **Rename Filter Preset** `filter.preset_rename`
  Parameters: `{name, to} (your own presets; the built-in ones keep their names)`
- **Delete Filter Preset** `filter.preset_delete`
  Parameters: `{name} deletes a filter preset of yours (asks first: it can't be undone; artwork that used it keeps its filters). Built-in presets can't be deleted, only hidden (filter.preset_hide)`
- **Hide Built-in Filter Preset** `filter.preset_hide`
  Parameters: `{name, hidden? (default true; false shows it again)} hides a built-in filter preset from the presets menu, or shows it again (kept in your preferences; a hidden preset still applies by name)`
- **Export Filter Presets** `filter.preset_export`
  Parameters: `{path, names? (default: all of yours; built-in ones may be named)} writes filter presets to a small JSON file`
- **Import Filter Presets** `filter.preset_import`
  Parameters: `{path} adds the presets in a filter preset file to yours (a name you have already gets a number)`
- **Eraser** `draw.erase` · changes the document
  Parameters: `{points: [[x, y] or [x, y, pressure], ..] (one point erases a dab), size? (stage units, default 10), shape?: round|square, angle?, roundness?, mode?: normal|fills|lines|selected_fills|inside (Erase Normal takes fills and lines, Erase Fills leaves lines, Erase Lines leaves fills, Erase Selected Fills only the selected fills, Erase Inside only the fill the stroke starts on), unit? (stage units per screen point)} erases from the raw shapes on the active layer; drawing objects, symbols and text are kept`
- **Faucet** `draw.faucet` · changes the document
  Parameters: `{x, y, slop?} deletes the whole raw fill or stroke under the point on the active layer`
- **Erase Everything** `draw.erase_all` · changes the document
  Parameters: `{} clears every visible, unlocked layer at the playhead (asks first; undoable)`
- **Paint Bucket** `paint.bucket` · changes the document
  Parameters: ``{x, y, color?, gap? (stage units: how wide an opening still counts as closed), object?: bool} fills the closed area under the point, or recolours the fill there; unless `object` (default: the Object Drawing setting), the fill is raw and merges with the drawing (an area closed by raw lines and fills is filled exactly up to them)``
- **Lasso Fill** `paint.lasso_fill` · changes the document
  Parameters: `{points: [[x, y], ..] (a loop in stage coordinates, closed automatically with straight sides; 3..=10000 points), color?: "#rrggbb" or "#rrggbbaa" (default: the fill swatch's paint; an error while the swatch is None), mode?: normal|fills|behind|selection|inside (the Brush's paint modes: Paint Selection and Paint Inside clip the fill to the selected fills or to the fill the loop starts on; default normal), object?: bool (default: the Object Drawing setting)} fills the area the loop encloses on the active layer and keyframe, in one undo step; off Object Drawing the fill is raw and merges with the drawing → {element, elements, mode, merged}, or {painted: false, reason} when the paint mode leaves nothing to fill`
- **Ink Bottle** `paint.ink` · changes the document
  Parameters: `{x, y, color?, width?, profile?, cap?, join?, miter?, style?, dash?, dash_offset?, dot_spacing?} (the tool's line style unless given; see stroke.set_style)`
- **Eyedropper** `paint.pick`
  Parameters: `{x, y, other?: bool (into the other swatch only: a fill's colour into the stroke, a line's into the fill), slop?} picks the style under the point on any visible layer into the tool settings: a fill's paint (solid, gradient or bitmap, kept where it is on the stage) into the fill swatch, a line's colour, width and profile into the stroke settings`
- **Apply Style** `paint.apply_style` · changes the document
  Parameters: `{fill?: bool, stroke?: bool} (default both) gives the selected shapes the fill swatch's paint (shapes with a fill) and the stroke settings (shapes with a line, and drawing objects without one)`
- **Fill** `paint.set_fill` · changes the document
  Parameters: ``{type?: solid|linear|radial|bitmap (default: solid when `color` is given, else every fill keeps its own kind: the swatch its, each selected shape its, so `stops` alone changes gradients and leaves solid fills as they are), color? (solid, "#rrggbb" or "#rrggbbaa"), stops?: [{offset: 0..1, color: "#rrggbb" | "#rrggbbaa"}, ..] (2 to 15; each stop has its own alpha), spread?: extend|reflect|repeat, linear_rgb?: bool, focal?: -0.98..0.98 (radial), bitmap?: id, selection?: bool (default true)} sets the fill swatch (what new shapes, the Paint Bucket and the Brush pour) and, unless `selection` is false, the fills of the selected shapes. A shape keeping its kind of fill keeps where its gradient or bitmap lies; one changing kind gets it fitted to its bounds. A new gradient starts white to black → {fill: {type, ..}, changed}``
- **Gradient Transform** `paint.transform_fill` · changes the document
  Parameters: `{element?: id (default: the selected shapes with a gradient or bitmap fill), frame?: [a, b, c, d, e, f] (the fill's frame in the space being edited: the box -1..1 onto a linear gradient's span, a radial gradient's ring or one copy of a bitmap), or changes made in this order: scale_x?, scale_y?, scale? (along the frame's own axes), skew_x?, skew_y? (degrees, along its axes), rotate? (degrees, about its centre), move?: [dx, dy], center?: [x, y]; focal?: -0.98..0.98 (radial)} moves, turns, scales or skews where a gradient or bitmap fill lies, as the Gradient Transform tool (F) does → {changed, frames: [[a, b, c, d, e, f], ..]}`
- **Lock Fill** `paint.lock_fill`
  Parameters: `{on?: bool (default: toggle)} Lock Fill: a gradient or bitmap from the fill swatch is poured where it lies on the stage, running on across shapes; off, each shape gets it fitted to its bounds → {on}`
- **Swatches** `swatch.list`
  Parameters: `{} the document's swatches, in the Swatches panel's order → {swatches: [{index, name, type, color | stops, ..}], count}`
- **Add Swatch** `swatch.add` · changes the document
  Parameters: `{from?: fill|stroke (default fill: the fill swatch's colour or gradient; stroke: the stroke colour), or the swatch itself: type?: solid|linear|radial, color? ("#rrggbb" | "#rrggbbaa", solid), stops?: [{offset: 0..1, color}, ..] (2 to 15), spread?: extend|reflect|repeat, linear_rgb?: bool, focal?: -0.98..0.98 (radial); name?, at? (index; default: the end)} → {index, count}`
- **Delete Swatch** `swatch.remove` · changes the document
  Parameters: `{index} → {count}`
- **Move Swatch** `swatch.move` · changes the document
  Parameters: ``{from, to} (indices: the swatch at `from` ends up at `to`) → {index}``
- **Duplicate Swatch** `swatch.duplicate` · changes the document
  Parameters: `{index} puts a copy right after it → {index, count}`
- **Rename Swatch** `swatch.rename` · changes the document
  Parameters: `{index, name} (empty: no name, the hex shows on hover)`
- **Apply Swatch** `swatch.apply` · changes the document
  Parameters: ``{index, target?: fill|stroke (default fill), selection?: bool (default true)} sets the fill swatch (as paint.set_fill: a gradient is fitted to each shape) or the stroke colour, and unless `selection` is false the selected shapes' fills or strokes. A gradient swatch can't be a stroke (strokes are one colour) → {target, changed}``
- **Clear Swatches** `swatch.clear` · changes the document
  Parameters: `{} removes every swatch but black and white (Animate's Clear Colors; undoable)`
- **Default Swatches** `swatch.reset` · changes the document
  Parameters: `{} replaces the swatches with a new document's set (undoable)`
- **Import Swatches** `swatch.import` · changes the document
  Parameters: `{path: a swatch file (.json, from swatch.export) or a GIMP palette (.gpl), replace?: bool (default false: added at the end)} → {imported, count}`
- **Export Swatches** `swatch.export`
  Parameters: `{path} writes the document's swatches to a swatch file (JSON) → {written, swatches}`
- **Set Data Table** `data.set_table` · changes the document
  Parameters: ``{name, columns: [{name, values: [number | null, ..]}, ..] (in this order) | {name: [..], ..} (sorted by name) | [names] with rows: [[..], ..], key?, table? (id or name of the table to replace; default the table called `name`)} the table's values inline (null is a gap); replacing a table keeps its bindings → as data.import_table``
- **Data Tables** `data.list`
  Parameters: `{} → {tables: [{table, name, rows, columns: [names], key, source, folder, bindings}], bindings (how many in the document)}`
- **Data Table Values** `data.get`
  Parameters: `{table (id or name), from? (first row, 0-based), count? (rows, at most 10,000)} → {table, name, key, rows, from, columns: [{name, values: [number | null, ..]}]}`
- **Set Data Cell** `data.set_cell` · changes the document
  Parameters: `{table (id or name), column, row (0-based), value (number, or null for a gap)}: every binding that reads the cell shows the new value`
- **Set Key Column** `data.set_key` · changes the document
  Parameters: `{table (id or name), key (a column's name, or null: rows are looked up by row number)}: a table with a key keeps its rows in the key's ascending order`
- **Delete Data Table** `data.remove` · changes the document
  Parameters: `{table (id or name)} deletes the table and the bindings that read it (undoable) → {deleted, uses}`
- **Data Bindings** `data.bindings`
  Parameters: `{element? (default every binding in the document)} → {bindings: [{element, property, table, table_name, column, start, frames, from, to, interpolation, scale, offset, live (the table and column exist), value (at the playhead, or null)}]}`
- **New Text** `text.create` · changes the document
  Parameters: `{text (may be empty for an input field), type?: static|dynamic|input, x?, y? (top-left; default: centred), width?, font?, size? (px), bold?, italic?, color?, letter_spacing?, shift?: normal|superscript|subscript, underline?, url? ("": none), align?: left|center|right, indent? (px, first line), left_margin?, right_margin? (px), line_spacing? (px), runs?: [{chars, …character keys}] (styles of the text's characters in order; unset keys take the style above), paragraphs?: [{…paragraph keys}] (one per line of the text)} (ADR 0085)`
- **Edit Text** `text.edit` · changes the document
  Parameters: `{text? (the runs follow the change: typed characters continue the style before them), runs?, paragraphs? (as text.create: replace the styles), width? (px, wraps; null: one line per paragraph), font?, size? (px), bold?, italic?, color?, letter_spacing?, shift?: normal|superscript|subscript, underline?, url? ("": none) (every character), align?: left|center|right, indent? (px, first line), left_margin?, right_margin? (px), line_spacing? (px) (every paragraph)} on the selected text`
- **Text Character Style** `text.style` · changes the document
  Parameters: `{start?, end? (characters; default: all), font?, size? (px), bold?, italic?, color?, letter_spacing?, shift?: normal|superscript|subscript, underline?, url? ("": none)} styles those characters of the selected text, splitting and joining its runs (ADR 0085)`
- **Text Paragraph Style** `text.paragraph` · changes the document
  Parameters: `{start?, end? (characters; default: all), align?: left|center|right, indent? (px, first line), left_margin?, right_margin? (px), line_spacing? (px)} sets the layout of the paragraphs those characters touch in the selected text (ADR 0085)`
- **Text Styles** `text.styles`
  Parameters: `{start?, end? (characters; default: all)} of the first selected text: its runs, paragraphs, and what those characters share (a mixed value is null) (ADR 0085)`
- **Fonts** `text.fonts`
  Parameters: `{}`
- **Text on Path** `text.path` · changes the document
  Parameters: `{offset? (px along the path), flip?: bool (along the path backwards, on its other side), release?: bool (back to lines of text where it starts)} on the selected text on a path (ADR 0070)`
- **Text Type** `text.field` · changes the document
  Parameters: `{type?: static|dynamic|input, lines?: single|multiline|multiline_no_wrap|password (input only), width?, height? (the field's box, px), selectable?, border?, background?, border_color?, background_color?, max_chars? (input; 0: no limit), variable? (kept, not run), embed?: characters whose glyph outlines the HTML export carries for this field's font, so text a script sets is drawn in it where the font's licence allows ("": none; ADR 0107)} on the selected text; dynamic and input fields are named with instance.set_name and scripted in Test Movie and the HTML export (ADR 0066)`
- **Width Profile** `stroke.set_profile` · changes the document
  Parameters: `{profile: uniform|taper_both|taper_start|taper_end|bulge|pinch | [[t, left, right], ..], id? (default: the selected shapes)}`
- **Width** `stroke.set_width_point` · changes the document
  Parameters: `{id, index? (an existing point; else one is added), t? 0..1 | x, y (stage point on the stroke), left?, right?, width? (both sides; factors of the nominal width)}`
- **Delete Width Point** `stroke.delete_width_point` · changes the document
  Parameters: `{id, index}`
- **Width at Point** `stroke.width_at`
  Parameters: `{x, y, id? (default: the topmost stroke there on the active layer), slop?}`
- **Stroke Style** `stroke.set_style` · changes the document
  Parameters: `{cap?: none|round|square, join?: miter|round|bevel, miter? (limit, 1..=100; a corner whose point is longer than this many widths is bevelled), style?: solid|dashed|dotted, dash? ([on, off, ..] lengths in the shape's units; implies dashed), dash_offset?, dot_spacing? (between dots, edge to edge; implies dotted), id? (default: the selected shapes)}`
- **Sample Colour** `paint.sample`
  Parameters: `{x, y, scale? (the view's zoom, 0.01..=64, default 1: the colour of one screen pixel there)} the colour drawn at a point of what is being edited, over the stage colour: fills, gradients, bitmaps, lines, symbols and effects alike, as the CPU renderer draws them (the colour picker's eyedropper, #288) → {color: "#rrggbb", r, g, b}`
- **Run Plug-in** `plugin.run` · changes the document
  Parameters: `{id, params?: {…} (see plugin.list; missing ones take their defaults)} one undo step`
- **Remove Plug-in** `plugin.remove`
  Parameters: `{id, confirm? (when it deletes the plug-in's file from the plug-ins folder)}`
- **Place Sound** `sound.place` · changes the document
  Parameters: `{sound, layer?, frame? (a blank keyframe is made there if the frame is empty), sync?: event|start|stop|stream, repeat?, loop?, in_sec?, out_sec? (as sound.set takes them), effect?, envelope?, extend? (lengthen the layer's last span to the length of one play)}`
- **Sound Settings** `sound.set` · changes the document
  Parameters: `{layer?, frame?, sound?: id | null (null takes the sound off), sync?, repeat?, loop?, in_sec? (the in point: seconds into the sound where each play starts; null = its start), out_sec? (the out point: seconds into the sound where each play ends, after the in point; null = its end), effect?: none|left_channel|right_channel|fade_left_to_right|fade_right_to_left|fade_in|fade_out|custom (presets shape over the time the sound is heard; custom starts from the effect before), envelope?: [{at (seconds from where the sound is first heard), left (0–1), right (0–1)}…] (1–16 points; makes the effect custom)}`
- **Mute/Unmute Layer** `layer.toggle_mute` · changes the document
  Parameters: `{layer?} (its sounds, and those in the symbols on it, go silent in playback and every export)`
- **Layer Volume** `layer.set_volume` · changes the document
  Parameters: `{volume? (0–1: the layer's sounds and those in the symbols on it), muted?, layer?}`
- **Remove Sound** `sound.remove` · changes the document
  Parameters: `{layer?, frame?}`
- **Delete Sound** `sound.delete` · changes the document
  Parameters: `{sound} (from the library and every keyframe that uses it)`
- **Rename Sound** `sound.rename` · changes the document
  Parameters: `{sound, name}`
- **Analyse Sound** `sound.analyse`
  Parameters: `{what?: levels|visemes (default levels), sound_layer?, sound_frame?, from?, to?, threshold?, smoothing?, channel? (levels), hold? (visemes)} → {sound, name, layer, keyframe, from, to, fps, levels (each frame's loudness, 0–1 of the loudest) and values (gated and smoothed), or visemes (rest|open|wide|round|closed per frame)}`
- **Video Information** `file.video_info`
  Parameters: `{path, step?, max_edge?, start?, length?, max_frames?, ffmpeg?} what importing the video with these settings would take, before anything is decoded → {width, height, seconds, fps, audio, plan: {frames, width, height, limit, truncated, memory (bytes of decoded pixels)}}`
- **Reference Video** `layer.set_video` · changes the document
  Parameters: `{layer?, path? (relink: another file, or the same one where it moved), start? (the timeline frame, from 0, where the video begins), offset? (seconds into the video shown there), remove? (true: the layer keeps its artwork and loses the video), ffmpeg?} changes a layer's reference video (ADR 0116) → {layer, video}`
- **Set Actions** `actions.set` · changes the document
  Parameters: `{actions: [{op: stop|play|goto_and_play|goto_and_stop|next_frame|prev_frame|next_scene|prev_scene|trace|set_property, target?, frame?, scene?, message?, property?, value?}] | plugin: id, entry?, symbol?: id (a movie clip's timeline), layer?, frame?} sets what the keyframe at the frame runs; or {element, event: click|press|release|over|out, actions} (or event: change on an input text field: what it does when the viewer changes its text, ADR 0107) sets an instance's event handler. An empty list clears it`
- **Clear Actions** `actions.clear` · changes the document
  Parameters: `{symbol?, layer?, frame?} clears the keyframe's actions; {element, event?} clears an instance's handlers (one event, or all)`
- **List Actions** `actions.list`
  Parameters: `{} every keyframe with actions or a frame script and every instance with event handlers, in every scene and symbol`
- **Instance Name** `instance.set_name` · changes the document
  Parameters: `{element?: id (default: the selected instance), name: letters, digits, _ or $, not starting with a digit; "" clears} names a movie clip or button instance, or a dynamic or input text field, for actions and scripts`
- **Set Frame Script** `script.set` · changes the document
  Parameters: ``{text?: the script, verbatim ("" clears; at most 1 MiB), language?: actionscript3|actionscript1or2|other (default: the script's, else actionscript3), symbol?: id, layer?, frame?} keeps a script on the keyframe at the frame (it replaces actions there); ActionScript 3.0 in the subset runs in Test Movie and the HTML export, the rest is kept and not run (`runs`, `problems` say which)``
- **Clear Frame Script** `script.clear` · changes the document
  Parameters: `{symbol?, layer?, frame?} removes the keyframe's kept script (actions are left alone: actions.clear)`
- **List Frame Scripts** `script.list`
  Parameters: `{text?: bool (default true)} every kept script in every scene and symbol, with its text, whether it runs and its problems, plus symbol linkage classes and the document class`
- **Check Frame Script** `script.check`
  Parameters: ``{text: the script, language?: actionscript3|actionscript1or2|other (default actionscript3)} whether it would run (the ActionScript 3.0 subset, ADR 0013), its problems with line and column, what is ignored, the names it takes from other frames of its timeline (`uses`), and what it compiles to (`steps`, `program`); changes nothing``
- **Set Script Class** `script.set_class` · changes the document
  Parameters: `{symbol?: id (default: the document), class: dotted class name ("" clears), base?: the class it extends} sets a symbol's linkage class, or the document class; kept as text, not run`
- **List History Steps** `macro.history`
  Parameters: ``{} → {steps: [{index, label, undone, keep, commands?, why?, rewritten?}]}: every undo-history step as Save As Command keeps it: `keep` false says `why` it can't be kept; `rewritten` names params dropped so the step acts on the selection or active layer``
- **Save As Command…** `macro.save`
  Parameters: `{folder, name, history: [index, ..] (as macro.history lists them) | steps: [{cmd, params?, label?}], confirm? (to replace a saved command of that name)} → {name, path, steps, rewritten}: keeps the steps as <folder>/<name>.json, last in the list`
- **Rename Saved Command** `macro.rename`
  Parameters: `{folder, name, to} → {name, from, path}: renames a saved command (its file); its place in the list stays`
- **Delete Saved Command** `macro.delete`
  Parameters: `{folder, name, confirm}: deletes a saved command's file (cannot be undone)`
- **Move Saved Command** `macro.move`
  Parameters: `{folder, name, index (its new place in the list, 0-based)}`
- **Add Saved Command from File** `macro.import`
  Parameters: `{folder, path (a saved command's file), name? (default: the file's), confirm? (to replace one of that name)} → {name, path, steps}: checks it and copies it in, last in the list`
