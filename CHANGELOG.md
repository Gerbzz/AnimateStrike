# Changelog

## Unreleased

* **MP4 video without ffmpeg** (#1073, ADR 0149). **Export Video**, Publish, the command line and
  assistants make MP4 (and, by file name, M4V and MOV through Export Video) with AniCraft's own
  H.264 and AAC encoders, so there is nothing to install. MP4 is now the default for new exports
  and Publish settings; saved file names don't change, but a saved Publish name with no extension
  now makes an MP4 instead of a WebM. MP4 colour is now BT.709, limited range, and tagged, so
  colours can shift slightly from earlier exports. ffmpeg is still used for WebM, for video
  import, when the `ffmpeg` parameter names one, and for video larger or faster than the built-in
  encoder takes at its quality (without it, that export is refused before any frame is drawn). The
  encoder settings (quality, bitrate limit, keyframes, profile) apply to the built-in encoder too;
  lossless, 4:2:2 and 4:4:4 colour, their profiles, and a quality together with a bitrate limit
  need ffmpeg. The result's `encoder` says which one ran.
* **Ctrl-C during a CLI video export no longer leaves a hidden temporary file** (#1097).
  Interrupting `anicraft-cli` while it exports video (or ending it with a termination
  signal) removes the `.anicraft-video-…` file beside the output, and the process still
  exits as interrupted.
* **A damaged agent settings file says why agents can't connect.** When `agents.json` in the
  settings folder can't be read as the agent settings, agents stay out and the status bar now
  shows "AI agents can't connect" with the reason on hover, instead of showing nothing.
* **Saving through a symbolic link keeps the link.** Saving a document whose file is a symbolic
  link now writes the file the link points at, instead of replacing the link with a regular file
  and leaving its target unchanged. A save that fails partway also removes its temporary file
  instead of leaving it beside the document.
* **Help and guide corrections.** `anicraft-cli run --help` now says that a bare script array is
  not rolled back when a step fails (earlier exports stay), while a saved command leaves the
  document unchanged; the guide names Slovak and Brazilian Portuguese as the interface languages
  release builds include, explains that the window offers 1 to 120 fps while `doc.set_stage`
  accepts up to 240, and lists all six MCP tools including `agent_folders`. The release and web
  pages now say that releases carry the web zip and the FreeBSD `.pkg` packages.
* **Find Next from the Find field, panels reopening where they were, and the zoom field
  selecting its number** (#1094). **F3** and **Shift+F3** now step through the results while
  the cursor is in the Find field, instead of doing nothing there. A panel that was alone in
  its dock group reopens in a group of its own where it was, instead of as a tab of the next
  group. Clicking the zoom field selects the number already there, so typing replaces it.
* **AI agents and autosave keep working while the window is covered** (#1096). With AniCraft
  behind another window, an agent's edit no longer waits out its 60 seconds and fails
  unapplied, and a recovery copy that falls due while the window is covered, minimized or in
  the background is still written, so a crash then no longer loses work autosave should have
  protected. Only painting waits for the window to be shown again.

## 0.4.0 (2026-12-28)

* **Selecting a frame selects its artwork for Edit Multiple Frames** (#1025, #1077). Clicking a
  frame cell with **Edit Multiple Frames** on now takes its artwork as the multi-frame selection,
  including a shape tween's outline that only its end keyframe holds: **Delete** removes it from
  that keyframe, and reports how many items it actually removed. Artwork on an armature layer no
  longer disappears from the selection, and a bone, width point or pin picked with a tool no
  longer takes **Delete** ahead of the artwork. Edit Multiple Frames changes only the keyframes
  between its markers: an outline that shows inside them but belongs to a keyframe past them is
  left alone, and Clear, Cut, Move and the other multi-frame edits report how many items they left.
  A frame click on a blank frame lets go of the earlier multi-frame selection, so Delete no longer
  reaches artwork that was selected before it. Selecting frames says in the status line how many
  elements it selected, or that no artwork is selected on a blank frame.
* **A step-by-step guide to setting up ffmpeg for video** (#1064, in part). The guide's Video
  section now has **Setting up ffmpeg** for Windows, macOS, Linux and FreeBSD: where to get it,
  how to put it on your path or set `ANICRAFT_FFMPEG`, how to check for the encoders WebM and
  MP4 need, and why WebM is the royalty-free default. The troubleshooting page lists
  the causes of a failed video export or import. The message AniCraft shows when ffmpeg can't be
  started now names that section.
* **A background for the Frame Picker's pictures** (#984; reported by ssyah00). Frames now sit
  on the document's Stage colour instead of the panel's, so black artwork shows in a dark theme
  and white artwork in a light one. **Background** in the panel also offers Light, Dark and
  Checkerboard; the choice is kept from session to session and changes neither the artwork nor
  exports.
* **Ink Bottle on a raw fill restyles its outline instead of adding one behind it** (#1041, reported by aaronzuefeldt).
  Clicking inside a merge-drawing fill with the **Ink Bottle** (**S**) now updates the lines
  running along its outer outline and holes in place (and adds raw line work for any missing
  part of the outline) instead of stroking the fill element underneath the existing lines.
  A line that continues past the outline is restyled as a whole, tail included.
* **Document Settings from the stage menu** (#1023, reported by viktorbob). Right-click an empty
  spot of the stage and choose **Document Settings** (also Modify › Document Settings, Ctrl+J).
* **Create Classic Tween, Create Shape Tween and Remove Tween act on every selected layer** (#985).
  Selecting frames across layers and choosing **Insert › Create Classic Tween**,
  **Insert › Create Shape Tween** or **Insert › Remove Tween** (or from the timeline's menus)
  now creates or removes tweens on every selected layer whose span meets the selection, in one
  undo step. **Remove Tween** stays available whenever at least one selected layer has a tween
  in the selection, leaving layers without tweens unchanged.
* **Shapes with a single gap in their outline fill whole** (#1018). A Flash (.fla) or XFL shape
  whose outline has one gap, such as one that stops short of a corner, now fills its whole area;
  only that gap is bridged, instead of the fill cutting straight across the shape. An outline
  with several gaps still closes each run on its own, so its fill can still cut across the shape.
* **Encoder settings for video export** (#752, reported by henok-ts): `file.export_video` and
  Publish Settings › Video set the quality (crf), a bitrate limit for the picture, the most frames
  between keyframes, the H.264 profile and the colour detail (4:2:0, 4:2:2, 4:4:4). Each is
  optional, and left out the video is made as before. Settings that can't make a video are
  refused before ffmpeg starts. A document that sets any of them is saved as format version 7,
  so an older build refuses to open it instead of dropping the settings; with none set it is
  written as before.
* **Raw artwork keeps its place in the stacking order** (#961). Local brush edits and
  partial merges no longer hide or erase distant strokes, and moving raw artwork keeps it
  beneath Drawing Objects, groups and symbol instances instead of bringing it in front of them.

**Known issue:** importing a legacy .fla file drops Classic tween easing, so eased tweens
become linear (#1053).

* Brush strokes respond to shared tablet pressure on Windows, macOS, X11, Xwayland,
  and native Wayland. On native Wayland, once a pen is first used over the editor, floating panels
  and Test Movie stay inside the editor so the pen can still operate them; mouse-only sessions
  keep their windows. Client-side title bars
  still need a mouse.
* **Tool flyouts** (#887, backlog P-024). Click a grouped button to use its displayed tool,
  or hold and drag to choose another. The corner triangle, right-click, and keyboard also
  open the choices. Each group remembers its last-used tool across restarts, including
  tools chosen by shortcut. Snap to Objects and the fill and stroke swatches stay visible
  while the tool list scrolls.

* **Agents in the open window without the launcher.** Preferences › Agents › **Let AI agents
  use this window** (off until you turn it on) lets agents edit the AniCraft window you have open through
  plain `anicraft-cli mcp`, as the launcher's switch does with the suite's `AI-MCP` flag: the
  same loopback link, token and agent folders. With the flag the launcher's switch still decides.
  `--control` with `mcp --bridge` still works for now (deprecated). docs/mcp.md now starts with
  how to set up the CLI, for the open window and headless.
* **A failed or cancelled video export now leaves an existing file in place.** `file.export_video`
  writes to a sibling temporary file and moves it into place only after ffmpeg succeeds, removing
  the temporary file on failure or cancel.
* **Array panel** (Window › Array): preview and commit Linear, Grid, and Radial
  layouts, including Circle and Spiral. Property stops and easing vary transforms,
  colour effects, and filters across instances. Spatial output can give each
  instance a unique Symbol with its own timeline. Linear Arrays can create an
  editable Classic Tween or Hold Keyframes. Circle and Spiral Arrays can create
  editable Motion Tweens with independent property and path easing. Preview
  edits have their own Undo/Redo, and each commit is one document undo step.
* **Run-only `--theme` and `--scale` are no longer saved by unrelated preference writes** (#800).
  Starting AniCraft with `--theme` or `--scale` now keeps your previously saved theme and
  interface scale on disk when other settings (recent files, brushes, workspaces, rulers,
  preferences) are saved; only choosing a theme or scale in Preferences replaces the saved value.
* **Opening Lottie animations** (backlog P-062, ADR 0146; a user request). **File › Open…**
  opens a Lottie `.json` or dotLottie `.lottie` file as a new, unsaved document (`file.open`):
  layers in their order with their names and the frames they show, shapes with their fills,
  strokes and gradients, precompositions as graphic symbols, and layers that move as motion
  tweens that keep each key's ease and holds. What doesn't come across yet (animated paths,
  mattes, images, text, trim paths and other modifiers, expressions) is named in the report.
* **AI agents in the open window** (#818). With the ArtCraft Launcher's AI agents switch on, an
  agent such as Claude edits the AniCraft window you have open, through plain
  `anicraft-cli mcp`, with no port or token to set up; while AniCraft is closed it starts it,
  works headless or says so (`--when-closed`). Agents open and save files only in the agent
  folders (`Documents/ArtCraft/Agents/AniCraft` unless `agents.json` names others), which the new
  `agent_folders` tool names. The status bar says "AI agents on". `mcp --bridge` is deprecated
  and goes in a later release; `--headless` keeps a document of its own. Every craft-libs crate is
  now at one revision, with egui on the storytold fork craft-libs builds on.

* **Pointing at a swatch previews it** (backlog P-025, #436). While the colour picker is open,
  the swatch under the pointer shows on the selected shapes' fills or strokes (from Properties or
  the Colour panel) or, from the Stage swatch, on the stage, until the pointer leaves. Only the
  stage's picture changes: the document, undo and saving never see it, and a click commits
  through the usual command.

* **Distort, the primitive tools, Advanced Smooth, and the Lasso's Polygon and Magic Wand
  modes** (M1, ADR 0142; backlog P-020 and P-018; #555, #638, #531, #538).
  * **Modify › Transform › Distort** puts a frame round the selected shapes and drawing
    objects: drag a corner (Shift tapers) or a side's handle. A gradient or bitmap fill follows
    a frame with parallel sides exactly; under any other frame it stays where it was, and the
    status bar says so instead of approximating (`modify.distort`, `modify.distort_move`).
  * **Rectangle Primitive and Oval Primitive** tools draw shapes whose corner radii (each its
    own, negative turns a corner inwards), start and end angle, inner radius and Close path
    stay editable in Properties after they are drawn, until the outline is reshaped by hand
    (`draw.rect_primitive`, `draw.oval_primitive`, `modify.primitive`). Files from before open
    as they did.
  * **Advanced Smooth…** smooths only the corners below or above an angle, and **Advanced
    Straighten…** asks for its strength (`modify.smooth {below, above}`).
  * **The Lasso has modes** in its options: **Polygon** (click corners; double-click, Enter or
    the first corner closes) and **Magic Wand**, which selects the joined area of near colour
    in a broken-apart bitmap, with Threshold and Smoothing (`raw.select_wand`). The wand is
    bounded: bitmaps up to 4096 × 4096, and an edge too ragged is evened out and said so, or
    refused.
  * **A lasso that can't cut a shape says so**: when a shape is too complex to cut along the
    loop and is selected whole, the status bar and the command's result (`whole`) report it.
  * The icons of the Polygon and Magic Wand modes and the polygon's keys are by DadStay, from
    outside PR #619.
* **Timeline and symbol commands, and a sound's in and out points** (M2, ADR 0140; backlog
  P-021 and P-022; #527, #517, #502). The commands and the sound fields were first attempted by
  DadStay in #619.
  * **Reverse Frames** (Modify › Timeline, and the frames' menu) plays the chosen frames
    backwards, frame for frame. Tweens run the other way with their eases played backwards,
    motion tweens are reversed inside their spans (curves, path, pinned anchors), and a long
    last hold stays at the end unless all of it is selected (`timeline.reverse_frames`).
  * **Convert to Frame-by-Frame Animation** turns classic, shape and motion tweens into
    keyframes that hold what each frame showed (`timeline.convert_to_frame_by_frame`, `every`
    for twos and threes).
  * **Distribute to Keyframes** gives each selected object a keyframe of its own and never
    overwrites a later one (`modify.distribute_to_keyframes`).
  * **Break Apart Symbol to Layers** puts a symbol's layers, with their keyframes and tweens,
    in a folder above the instance's layer, and **Convert Layers to Symbol** is the way back
    (`modify.break_apart_to_layers`, `modify.layers_to_symbol`).
  * **A sound's in and out points**: two handles in Edit Envelope, and `in_sec` and `out_sec`
    on `sound.set` and `sound.place`. The WAV and video exports, the HTML page, playback and
    Test Movie play the part between them, and Convert Audio to Keyframes and Auto Lip-Sync
    read it.
  * **Split Audio** cuts a Stream sound at the playhead into two keyframes that sound as the
    one did; a sound that repeats or loops goes on repeating, and a fade is divided between
    the halves (`sound.split`).
  * Animate files' sound in and out points are read (XFL and the legacy format) instead of
    reported.
  * On the HTML page a Stream sound that doesn't loop now stops after its repeats, as it does
    everywhere else, instead of looping to the end of its span.
* **BMP, WebP and GIF bitmap import** (backlog P-037). **File › Import › Import to Stage…**
  (`file.import`), **Import to Library…** (`file.import_to_library`), drag-and-drop (`file.drop`)
  and the file dialogs now read `.bmp`, `.webp` and `.gif` images in addition to PNG and JPEG,
  converting them losslessly to PNG in the document (first frame only for animated GIF and WebP;
  **Import Video…** still imports an animated GIF's frames through ffmpeg).
* **Curves on either side of a crossing line stay independent** (#749): dragging a curve handle or
  bending a curve at a junction where three or more edges meet (such as a straight line crossing a
  curve) no longer turns the opposite curve's handle; smooth two-edge anchors still couple as before.
* **Layer effects and the Frame Picker** (M7, ADR 0141; backlog P-026 and P-027; #464, #60,
  #452, #656). Both follow first versions by DadStay in outside PR #619, rebuilt.
  * **A colour effect, a blend mode and filters on a layer or on a keyframe.** Properties ›
    **Layer effects** has the rows an instance has, for the **Whole layer** or **This
    keyframe**. They apply to everything the layer draws, as one picture; a classic or shape
    tween carries a keyframe's colour effect and filters to the next keyframe's. They show on
    the stage, in Test Movie and in every export, the HTML page included (Lottie has no
    filters and says so). `layer.set_effects`, `timeline.set_frame_effects`, `layer.effects`,
    and the `filter.*` commands with `of: layer | frame`. Not yet: reading them from Animate
    files (no corpus file has them).
  * **Layer Properties for several layers.** With several layers selected the window sets
    what you change on all of them, says "mixed" where they differ, and leaves the rest
    (`layer.set_properties {layers}`).
  * **The Frame Picker** (Window › Frame Picker): a graphic's frames as pictures or a list,
    all frames or keyframes only, with labels; click one to start the selected instance on it.
    Create keyframe, the loop mode, a size slider and a pin. The arrow keys move through the
    frames and Enter picks. `library.symbol_frames` lists a symbol's frames a page at a time,
    and `element.set_loop` takes `keyframe: true`.
* **Lottie export includes placed bitmaps** (#755, reported by henok-ts): imported images and
  other placed bitmaps become image layers with embedded PNG assets, keeping their tweens,
  opacity and masks. Bitmap fills are still named in the export report.
* **A first-use hint that a fill and its outline are separate pieces** (#343, backlog P-017):
  the first time a click with the Selection tool takes one piece of merged drawing that has
  others joined to it, the status bar says that a double-click selects them all. It is said
  once; a preference remembers it.
* **Moving artwork leaves a faint ghost and hides the selection box** (#592, #586, backlog P-057):
  dragging a selection with the Selection tool, Free Transform (by its body), Subselection or Edit
  Multiple Frames now keeps a faint picture of the artwork at its press position underneath the
  live artwork until you let go. The Selection tool also hides the selection box and raw
  selection stipple while the button is held (symbol instances and groups show a small unfilled
  circle at their transformation point instead); Free Transform keeps its box and handles.
* **Selected and IME composition text is readable in every theme** (#765, reported by JoeBut):
  highlighted text and Input Method Editor preedit characters in text fields now use the
  palette's main text colour over the selection highlight instead of the accent colour. The text
  cursor and the underlines under preedit characters now use theme colours too, and a focused text
  field's outline is drawn in the text colour.

* **Lottie export keeps slow-starting eases after a hold as Bézier keys** (#757, reported by
  henok-ts): when a held property starts moving gently with a slow-starting ease (such as Quad In,
  Cubic In or Back In), Lottie export no longer swallows the ease's first frame into the hold and
  breaks the motion into extra keys.
* **Guide layers inside a symbol stay inside the symbol** (#761, reported by T3rragon): plain
  and motion-guide layers on a symbol's timeline no longer show or answer clicks on a parent
  timeline's stage; they appear only while editing that symbol (including edit-in-place, on the
  edited instance alone) and still steer guided tweens inside it.

* **Third issue batch** (M8, ADR 0136; backlog P-012, P-018, P-020, P-021). Fifteen pull
  requests from outside, merged with their commits and listed below, by Yusuf Mantam (YusufMntm),
  Ap3pp3rs94 and Will Makes (WillMakes), with these fixes on top:
  * **A gradient edited from a script stays a gradient** (#626). `paint.set_fill` with no
    `type` gave the fill swatch's kind to every selected shape, so adding a colour stop to a
    selected radial fill made it a solid colour whenever the swatch was solid. Each fill now
    keeps its own kind, and the fill swatch becomes the gradient the picker shows.
  * **Fill alpha changes only the opacity** (#645): with several shapes selected each keeps
    its own colour, and gradient and bitmap fills are left alone (`element.set_fill {alpha}`).
  * **Straighten keeps a thin closed fill** instead of flattening it to a line with no area,
    and **Optimize Curves says how many curves it removed** in the status bar (#510).
  * **Pulling handles out of a point where more than two lines meet** says why nothing
    happened (#615).
  * **Save… in the Brush row** offers a name only for one of your own brushes (#632), and
    **New Symbol** offers the symbol types in Convert to Symbol's order, starting from the
    type you last chose (#655).
  * **Create Motion Tween asks before it makes a symbol** (#604, ADR 0136): raw artwork, a
    bitmap, a group or several objects become one symbol, of the type you pick; from the
    command line the command converts and reports the symbol it made.
  * `camera.set` documents that an edit on a held frame lands on the keyframe that holds it
    (#673), and `library.new_symbol` answers `{symbol}`.
  * **A click in History while an edit is still open** (a slider held) no longer fails with
    "nothing to redo": the open edit becomes its step first.
  * Not in this batch: stroke joins where separately drawn lines meet (#589, outside PR #620,
    backlog P-058): the fix is held until its work for each frame is bounded.
* **Adding a colour stop to a gradient keeps it a gradient** (#626): clicking the colour-stop bar
  (or changing Overflow, Linear RGB or Focal point) on a selected linear or radial fill when the
  tool's fill swatch held a different fill type no longer switches the fill to the swatch's type.
* **Free Transform: Alt-drag moves a copy** (#643). The Selection tool already did this; now a
  move with Free Transform also leaves the original artwork unchanged and drags its duplicate.
  The duplicate and the whole move are one undo step, for drawing objects and raw artwork alike.
* **Fill alpha in Properties** (#645): selecting a shape with a solid fill now shows a **Fill
  alpha** slider (0–100 %) directly under **Fill** in the Properties panel, keeping the fill's RGB
  colour as you drag in one undo step and showing **mixed** when selected shapes differ in opacity.
* **Alt draws a rectangle or oval from its centre** (#637): holding Alt while dragging with the
  Rectangle or Oval tool grows the shape symmetrically about the press point, and combines with
  Shift for a centred square or circle.

* **Alt while rotating with Free Transform turns about the opposite corner** (#629): holding Alt
  while dragging just outside a corner rotates the selection about the corner diagonally opposite
  the one grabbed instead of the transformation point, and works together with Shift's 15° snap.
* **Save a brush from Properties** (#632): the **Brush** row in Properties now has a **Save…**
  button beside **Library…** that opens the Brush Library with the name field focused (and
  pre-filled with the active preset's name, if any), ready to name and save the current Brush
  or Paint Brush settings.
* **Eraser: Match Brush tip** (#636): ticking **Match Brush tip** in the Eraser's options erases
  with the Brush tool's size, shape, angle and roundness, previews the Brush's tip on the stage,
  and edits the shared size and shape from either tool (including `[` and `]`).
* **View Only the Active Layer keeps an active folder's contents and clears the header icons**
  (#653): with the toggle on and a folder active, the layers inside it (nested folders included,
  respecting closed folders) stay listed; in a narrow layers column the **Layers** heading steps
  aside so the toggle never overlaps the all-layers eye.

* **Insert › New Symbol…** (Ctrl+F8, #655): creates a new, empty graphic, movie clip or button
  symbol in the Library (optionally inside a folder) and opens it for editing without placing an
  instance on the stage. Also available from the Library panel's New Symbol button and as
  `library.new_symbol`.
* **Create Object in Properties** (#614). With raw (merge-drawing) shapes selected, Properties
  now shows a **Create Object** button (also **Modify › Combine Objects › Create Object**,
  `modify.create_object`) that turns one or more selected raw shapes on the active layer—including
  a partial marquee selection—into a drawing object in one undo step (or a group of the merged
  pieces when they have several colours or keep lines, as Union does).
* **Subselection: Alt-drag an anchor to pull out curve handles** (#615). Holding **Alt** and
  dragging from an anchor point pulls out mirrored Bézier handles live on both drawing objects
  and merged drawings (**Shift** constrains to 45° steps; one undo step). An **Alt**-click
  without dragging leaves the shape unchanged, and **Alt** on a handle still moves that handle
  alone. Headless: optional `handle: [dx, dy]` on `path.convert_point` and `raw.convert_points`
  (plus `merge?: bool` on `raw.convert_points`).
* **Modify › Shape: Smooth, Straighten and Optimize Curves** (#510).
  * **Smooth** (`modify.smooth`) softens curves and evens out small bumps on selected lines and
    fill outlines, repeatable and keeping open endpoints fixed.
  * **Straighten** (`modify.straighten`) turns nearly straight segments into lines, flattens
    gentle curves toward their chord and collapses nearly collinear line runs.
  * **Optimize Curves…** (`modify.optimize`) removes extra points while keeping sharp corners and
    the shape's look, with a strength slider (0–100 %) and optional multiple passes, returning the
    before and after point counts.
* **Lasso tool (L)** (#515, backlog P-018). Draw a freehand loop on the stage to cut out and
  select the parts of merged fills and lines inside it and pick objects wholly inside it, across
  every visible, unlocked layer (**Shift** adds, **Esc** cancels, a click on empty stage clears).
  Headless: `raw.select_area {points, add?}` (even-odd rule for self-intersecting loops; ready
  for a straight-edged Polygon mode to call the same command).


* **Create Motion Tween asks before converting raw artwork to a symbol** (#604).
  * Running **Insert › Create Motion Tween** (or the timeline, Properties or Motion Editor buttons)
    on raw shapes, a bitmap, a group or several objects now asks before converting the artwork to
    a symbol, lets you choose the symbol type (reusing Convert to Symbol's choices and default),
    and leaves the document unchanged on Cancel. A keyframe that already holds a single symbol
    instance creates the tween directly with no dialog.
  * Headless `timeline.create_motion_tween` now accepts an optional `kind` (`graphic`,
    `movie_clip` or `button`, default `graphic`) and reports the created `symbol`, `symbol_name`
    and `symbol_kind` whenever it converts artwork, still in one undo step.

* **Previous Keyframe and Next Keyframe** (backlog P-026, #51; by DadStay, from #619): Control ›
  Previous Keyframe (Alt+,) and Next Keyframe (Alt+.) move the playhead to the active layer's
  nearest keyframe that way, and stay put when there is none. From the command line and MCP,
  `timeline.prev_keyframe` and `timeline.next_keyframe` also take `layer`, `layers` or
  `all_layers`.
* **Eased tweens from Animate files ease the right way** (#163; by rcoenen, #663). A classic or
  shape tween's ease in an imported `.fla` or XFL file played back the wrong way round: one
  that should start slowly and speed up started quickly and slowed down, and the other way
  about. Both importers now read the ease as Flash draws it, checked against the frames the
  maker of a Flash 8 test file published beside it. A document imported before this keeps the
  old direction; open the Animate file again.
* **A genuine Flash 8 file is tested on every change** (by rcoenen, #661; the file by
  goodtestingtube, MIT): the legacy `.fla` import was checked only against published samples
  that can't be committed. Not a change you will see.

* **The web editor, tried in a real browser** (M8, backlog P-007, ADR 0137; #55, #56). We ran
  the browser build in Chrome the way an artist would and fixed what broke.
  * **F5 inserts a frame instead of reloading the page.** The browser used to act on the
    editor's shortcuts first: F5 and Ctrl+R (Import to Stage) reloaded the page, Ctrl+D
    bookmarked it, Alt+F opened the browser's menu. The editor now keeps the keys it uses;
    the rest (F12, Ctrl+T, Alt+D) stay the browser's. Ctrl+N and Ctrl+W can't be had by any
    page: use the File menu or the command palette.
  * **A PNG or SVG sequence arrives whole, as one ZIP.** It used to be one download per frame,
    and the browser quietly dropped most of them (10 to 18 of 48). A sprite sheet with its
    frame map is one ZIP too.
  * **A file with the name of an open document opens**, in its own tab. It was refused as
    "already open", so a backup from another folder couldn't be opened.
  * Saving, opening, importing and exporting (#55) and preferences kept across a reload (#56)
    are now checked in headless Chrome by `scripts/web-check.sh`. Releases don't carry the web
    build yet (#316): the zip is made, the release workflow has to be told to attach it.

* **No line of the stage between merged fills** (backlog P-013, ADR 0138, #182). Two fills of
  one merged drawing that share an edge, such as a shape cut by a curve, showed a hairline of
  whatever was below along it: each was anti-aliased on its own and drawn over the other.
  Fills of one drawing are now added up where they meet, on the stage (CPU and GPU), in Test
  Movie and in every picture and video export; a mask drawn as several fills no longer leaks
  along their edges. The same frame takes the same time to draw (2.4 ms for 1,000 joined fills
  at 1280 × 720). Not yet in SVG, HTML and Lottie exports, where the viewer draws each fill.
* **A preference for the marquee** (Preferences › Stage): **The marquee takes objects it
  touches**, on as before. Off, a box dragged with the Selection tool takes only the objects
  wholly inside it. Headless: `view.select_touching {on}`, and `touch` on `raw.select_rect`.
* **The guide tells the truth** (backlog P-016). Every "not yet" in the guide was checked
  against the code. "Coming from Animate" no longer lists as missing what has shipped (moving
  the Tools panel, Asset Warp, the Paint Brush, Ctrl+J and the panel keys, saved workspaces,
  document tabs, Envelope, bone springs, the brush library and pressure curves, per-character
  styles, text on a path), and the drawing chapter covers the Paint Brush, pressure curves and
  the Brush Library.
* **From outside** (M8): leaving the zoom field without typing
  keeps a fitted view, and the view's centre is right at very small zooms (ViktorBystrov72,
  #633); no fragments of an older picture show on the pasteboard while stage tiles are
  replaced (Untoldent, #669); the GPU counts the scratch memory of filtered work still in
  flight and hands a tile to the CPU instead of running out (Untoldent, #664; in the browser,
  where that can't be counted, filtered layers still draw on the GPU).
* **A test that failed now and then** (`stage_work_is_submitted_only_inside_the_frame`): it
  watched the window's submit gate, which every other test that draws a frame opens and closes
  from its own thread. It now has a gate of its own; nothing in the app changed.
## 0.3.0 (2026-11-28)

The first release since 0.2.1 (2026-11-12). It carries everything listed below, from the Flash 8 to
CS4 `.fla` import to the start-up fixes (#430) that address the "app won't open" reports. The
entries between here and the `.fla` import are the last changes before the release.

* **`anicraft-cli` follows RFC-0018** (#662, #665; storytold/craft-contrib#95): the same exit codes,
  help, errors, completions and man pages as the other Craft CLIs.
  * **Scripts to check.** A usage error (an unknown flag, a bad number, malformed JSON in `--options`
    or in `exec`'s parameters) now exits 2 with the usage on stderr, before anything is opened or
    written; it was 1, or silently ignored. A malformed script file given to `run` still exits 1,
    after the document is opened.
    A flag the subcommand does not take is refused instead of dropped, a flag given twice is
    refused, and `anicraft-cli` with no arguments prints the help on stderr and exits 2. The
    `version` word is gone; `--version` and `-V` work everywhere.
  * **Nothing replaces an input by accident.** `render`, `render-seq`, `gif`, `apng`, `webp` and
    `export` refuse an output that is the document they render, and `run` and `exec` refuse
    `--save` onto the document they opened unless `--in-place` is given.
  * `--overwrite`, `--background` and `guide search --json` take an optional `yes|no`
    (`--overwrite yes` still works). A non-Unicode document path opens.
  * The Linux tarball, deb and rpm install bash, zsh and fish completions and a man page per
    subcommand.
* **Filtered GPU renders count their temporary memory** (#664, extracted from #660 by Untoldent):
  overlapping filtered renders no longer hold GPU scratch buffers beyond the limits; one render
  falls back to the CPU under pressure instead of disabling a healthy GPU.
* **Stale pasteboard fragments no longer show while a tile redraws** (#669 by Untoldent): dragging
  across the stage edge or zooming keeps one placeholder per missing tile and stops painting it once
  its replacement is ready.
* **Fit zoom survives leaving the Zoom field, and panning is right at very small zoom** (#633 by
  ViktorBystrov72, follow-up to #590): focus loss applies the Zoom field only if it was edited, and
  the centre conversion uses the real zoom below 0.1 %.
* **A batch taken just before `forget_pictures` is always thrown away** (#672, M8).

* **Flash 8 to CS4 `.fla` files open** (backlog P-039, ADR 0120, #163; by rcoenen, #478 and
  #481): the binary `.fla` of the Flash 8 to CS4 era, which AniCraft used to refuse, now opens
  like an Animate file, untitled, so Save asks for a new `.anicraft` name.
  * **What comes across**: scenes, layers and folders, keyframes with their timing, shapes with
    curves, gradients and strokes (dashed and dotted ones with their pattern), groups, symbol
    instances (matrix, loop, first frame, colour effect), classic and shape tweens with their
    eases and shape hints, static and dynamic text, bitmaps, sounds on frames, button names,
    frame scripts (kept, never run), library folders and the stage size and frame rate.
  * **Checked against the same documents saved by Animate**: on nine published sample rigs and
    templates every timeline, layer, keyframe and instance matches (337 timelines, 1,628
    layers, 6,993 keyframes, 4,457 instances), and against a Flash 8 file a community member
    made, which reads to its end with one thing left out and named.
  * **Not yet**, and named in the import report: filters, movie clip component settings, bitmap
    fills and sound in and out points; ragged, stipple and hatched strokes are drawn solid, as
    from Animate documents. Files from Flash MX 2004 and earlier are refused with the reason.
  * **A damaged or hostile file can't crash or stall the import**: it is refused with a
    one-sentence reason, or opens with what was left out counted. One import reads at most
    twice the file's size in streams, decoding a stream costs at most 64 times its length,
    and keyframes, text and bitmap pixels count against allowances for the whole document.
  * `anicraft-cli fla-dump <file> [--stream name]` lists a legacy file's streams and records.
  * Animate's own lossless bitmaps and uncompressed sounds (`bin/*.dat`) now decode in modern
    `.fla` and XFL files too, instead of being reported as unreadable.
* **Small fixes from outside, second batch** (M8, backlog P-012 and P-016). Fifteen pull
  requests by Mex (MMexicann), merged with their commits.
  * **The command line says when an option is wrong.** `anicraft-cli render --frmae 12` wrote
    frame 1 without a word; now every subcommand refuses an option it doesn't read, with its
    usage and exit code 2, before anything is opened (outside PR #552, widened from `render` to
    all of them). `export --out` wins over a `path` or `dir` inside `--options` (#542). `serve`
    stops at a `quit` line that starts with a byte-order mark (#544). On the app's own command
    line, the last `--theme` wins whether it names a built-in theme or a file (#556), and
    `--open` and `--renderer` say they need a value instead of swallowing the next option (#554).
  * **Cut Frames that fails leaves the clipboard alone** (#545): the frames copied before are
    still there to paste.
  * **F5 with a folder selected past the end of the timeline** says a folder holds no frames,
    instead of giving the folder a keyframe (#548).
  * **Deleting a scene before the one you are in keeps your place** (#541): the frame, the
    layer, the selection and the symbol you are editing stay as they were.
  * **A swatch dropped outside the grid stays where it was** (#553), and the drop mark shows
    only where a drop would land.
  * **An update waits for unsaved work in every tab**, not only the one in front (#540).
  * **`.wave` and `.oga` files show in the import pickers** (#550); AniCraft already read them.
  * **On macOS, a backslash in a file name is part of the name** in Recent Files and its
    thumbnails, not a folder separator (#543).
  * Docs: the README and the guide list the packages a release has (no 32-bit Windows build;
    Arch Linux, RISC-V deb and rpm, FreeBSD ARM64) (#549); where a portable copy keeps its
    settings (#551); `formats` and `export` in the headless chapter (#539).
* **Nineteen outside pull requests: parity and editing fixes** (M8, ADR 0134). Their commits
  are merged here; what was added on top is said with each.
  * **Closing the window no longer crashes on macOS** (#594, rcoenen): see the entry below.
    Added: the rest of this batch ported to egui 0.37, and the pseudo-locale sweep knows the
    names egui's colour mixer gives its own parts.
  * **An imported Animate file keeps its name** (#596, rcoenen): see the entry below. Added:
    the path it resolves goes through `engine::vfs`, so an agent's roots apply.
  * **100 % zoom is one stage pixel on one screen pixel** (#590, ViktorBystrov72; #565),
    whatever the display's scale or the interface scale; Fit in Window may go below 5 %.
  * **View › Hide Edges** (Ctrl+Shift+E; #588, ViktorBystrov72; #298) hides the selection's
    marks and keeps the selection. Added: every toggling menu item, not only this one, is a
    check item with its state to a screen reader.
  * **`file.import {match_stage: true}`** sets the stage to an imported SVG's size (#587,
    ViktorBystrov72; #155).
  * **Timeline** (AyberkA0): a button beside Layers shows only the active layer's row (#584,
    #529); Next and Previous Frame stop at the ends instead of going round (#583), a press
    selects at once and the playhead follows a drag (#582; both #561); a click on an empty
    cell past a layer's frames selects it again (#573, #567).
  * **Selecting and aligning** (AyberkA0): the marquee takes the instances, groups and objects
    it touches (#580, #522); Match Width, Match Height, Match Width and Height, and Space
    Evenly in the Align panel and Modify › Align (#578, #566); align and distribute line up
    outlines, not stroke edges (#574, #569); To Stage inside a symbol aligns to its
    registration point (#575, #568). Added: Match Size and Space Evenly measure outlines as
    align does, a group opened inside a symbol counts as inside it, and the Align panel is
    tall enough by default to show its new row.
  * **Modify › Timeline › Distribute to Layers** (Ctrl+Shift+D; #579, AyberkA0; #517).
  * **Export Frame as PNG and Export PNG Sequence take `background: false`** for real
    transparency, also in Publish Settings (#581, AyberkA0; #536). Added: joined with the
    note of what a frame left out (ADR 0128).
  * **Properties** (AyberkA0): each filter is a card that folds (#577, #533, #534); raw shapes
    moved, sized or turned by the fields merge when deselected, as after a drag (#576, #571);
    a swatch picked closes the colour picker (#572, #570).
  * **Convert Lines to Fills at the top of a shape's properties** (#562, Neel Patel; #530).

* **An imported Animate file keeps its name** (ADR 0009 note; outside PR #596 by rcoenen): a `.fla`, `.xfl` or XFL folder
  opens with its own name on its tab and in the window title instead of "Untitled", marked as
  imported (a dim "Imported" on the tab, "(imported)" in the title, where it came from in the
  tooltip). Saving still never writes over it: Save asks for a new name, suggesting an
  `.anicraft` of the same name beside the original, and from then on the tab shows that file.
  Opening the same Animate file again shows its tab. Save dialogs now open in the suggested
  file's folder.

* **Closing the window no longer crashes on macOS** (outside PR #594 by rcoenen). Quitting, closing the window and the end of
  a `--screenshot` run could stop with `NSRangeException` (`Cannot remove an observer
  <_NSTouchBarFinderObservation …> for the key path "nextResponder"`) and exit code 134. The
  accessibility layer put the window's view back to its own class on close, after macOS had
  given it another class to watch it for the Touch Bar. eframe and egui go to 0.37, which
  brings AccessKit 0.27.2 with the fix (AccessKit/accesskit#835). Single-line text fields are now
  as tall as the buttons beside them, as egui 0.37 draws them.

* **An Animate drawing no longer loses lines without a word** (M4, ADR 0133, #498, #347,
  backlog P-006).
  * A stroke in a style AniCraft doesn't know was dropped, and the report still said
    "Imported everything in the file". It is now drawn as a solid line with its weight, colour,
    caps and joints, and counted.
  * One unreadable command in a shape's outline lost everything after it on that edge. An
    outline is written as runs, each starting at its own point: the command now costs the
    rest of its own run only, the runs after it are drawn, and the report counts the run that
    was cut short.
  * The report also counts fills whose outline has a gap (they are closed straight across,
    which can fill in more than the fill covered), fills of a kind AniCraft doesn't know, and
    lines and fills in a style their shape doesn't have.
  * The corpus has a package for these (`unknowns`), with its report, a golden frame and
    probes.
  * #498 came without a file, so which of these its drawing runs into is not confirmed: the
    report line it now gets, or the file, will say. The merge of raw shapes on opening and the
    GPU stage were ruled out with generated sketches.
  * #347 (a `.fla` refused on macOS with the system's "cannot open files in this format"):
    v0.2.1 did not take documents the system hands over; `main` has since ADR 0062. Not
    re-tested on a Mac here.
  * Not yet: the same recovery in the shared reader (storytold/craft-libs#3282).
* **Memory and frame time stay flat** (M8, P-004, ADR 0132;
  [#314](https://github.com/storytold/anicraft/issues/314),
  [#477](https://github.com/storytold/anicraft/issues/477)).
  * **Memory follows what is on screen, not how long you have been editing.** Dragging
    something made a new picture of the stage on every pointer move, and each one stayed in
    memory until hundreds of megabytes were in use (the "900 MB for a 24-frame move" of #314).
    AniCraft now keeps the pictures of the document as it is and as it was one step ago, at
    the zoom on screen and the one before, plus the frames you have played; a long drag or a
    long zoom ends with the memory it started with.
  * **Zooming with Ctrl+wheel or a pinch no longer redraws the stage for every step of the
    zoom.** The picture on screen is scaled while the zoom changes and drawn sharp once it
    rests. In the web version, which draws on the interface's own thread, this was the
    stutter of #477; there, moving around the stage now also draws for at most 8 ms of a
    frame and fills in the rest over the next frames.
  * **Zoomed far into a large drawing, a stage tile no longer goes through the whole
    drawing.** The parts of a filled shape above, below and to the right of the tile are left
    out before drawing. The pictures are the same to the last bit (tests compare them).
  * **What is on screen is drawn before look-ahead.** A visible tile used to wait for up to
    31 tiles being drawn ahead around the view or along the timeline.
  * One step further back in the undo history is redrawn when you return to it (a few
    milliseconds) instead of being found in memory.

* **Timeline and panel bugs from the tracker** (M8, backlog P-009 and P-010, ADR 0131).
  * **Several layers selected at once** (#512). **Ctrl**-click a layer's name to add it or take
    it out, **Shift**-click for every layer from the active one, or **Shift+Up** and
    **Shift+Down** on the focused timeline. Drag any one of them and they all move, landing
    together in the order they had; the folder button puts them in a new folder; Delete Layer
    takes them all and asks once. Each is one undo step. Headless: `add: toggle | range` on
    `layer.select`, `layers: [ids]` on `layer.move` and `layer.delete`, `wrap` on
    `layer.new_folder`, `layer_selection` in the session state.
  * **A click on the frame ruler leaves no frames selected** (#195; jayzed80, outside PR #222),
    also when the playhead stays inside the selection, so **F5** then adds frames on every
    layer as in Animate. **F6** and **F7** stay on the layer you're on.
  * **A new mask is locked**, as Animate leaves it (#429): the result shows without the mask's
    edge in the layer colour. Unlock the mask layer to see the edge and reshape it.
  * **The "1–9 of 16 layers" count no longer lies over the buttons** in the layer list's header
    (#523; Mex, outside PR #535). In a column too narrow for it, the heading shows it on hover.
  * **The Movie Explorer's list uses the whole height of its pane** (#513; Mex, outside PR
    #532) instead of stopping at about ten rows.
  * Tests now pin two reports that `main` no longer shows: a click on the fill or stroke square
    under the tools opens its colour picker (#246), and the docks keep their size while the
    pointer moves over them at every interface scale (#159, not reproduced; the issue stays
    open for a retest).
* **Text reads right: mixed directions, and letters from a fallback face** (M5, backlog P-008,
  ADR 0130). With outside pull requests #39 and #40 by SoldierPePe, whose commits are merged
  here and rebuilt on styled text.
  * **Hebrew and Arabic with Latin words and numbers read the right way round.** Text follows
    the Unicode bidi algorithm: a number or a Latin word inside right-to-left text keeps its
    order ("2026" was drawn as "6202"), a right-to-left paragraph runs from the right, and a
    wrapped one starts with its first words. Styled runs keep their style, colour and underline
    through the reordering. It is the same in static text, text on a path and text fields, and
    so in every export.
  * **Letters your font doesn't have come from another font** instead of showing as boxes:
    Arabic in Consolas, Japanese in Arial. The rest of the block keeps your font, a letter
    takes its marks along, and the line keeps its height. `text.create` and `text.edit` say
    which font lent the letters, and how many characters no installed font has.
  * **In a text field in Test Movie, Left and Right move the caret the way they point** through
    text that mixes directions, and a selection across a change of direction is highlighted in
    its separate stretches.
  * Arabic letters join across a change of style inside a word. Letter spacing follows a
    letter with its marks instead of each glyph. A stretch of text in another script is shaped
    with that script's rules.
  * Not yet: a direction setting for a paragraph (it is the first letter's) and alignment to
    its start; the typing field beside the stage still shows right-to-left text unordered
    while the block on the stage is right; right-to-left text a script sets in the HTML page.
* **A long Brush stroke no longer freezes the window** (M8, ADR 0129, #519, backlog P-003).
  * A stroke drawn for a long time, over itself again and again, took longer to turn into a
    shape the longer it was, and a part of it selected over the rest cost seconds on every
    frame. The outline's tracing is now bounded however long the stroke is (a fast scribble of
    60 000 samples: 1.5 s before, 0.4 s now, of which the trace is at most 0.3 s), and the
    selection's stipple is cut row by row (seconds a frame before, a few milliseconds now).
  * In the editor a long stroke's outline is traced off the window's thread: the stroke stays
    on the stage as you drew it, you can go on painting at once, and it becomes a shape, in
    one undo step, a moment later. Anything else you do waits for it first, so strokes and
    edits always happen in the order you made them.
  * `anicraft-cli bench --stroke <samples>` measures a long stroke (painting, picking, moving,
    the merge on deselect), and `bench --stroke-file <file>` a document's own artwork.
  * Not yet: the Subselection tool, the Paint Bucket and the shape tools' snapping are still
    slow on a single shape of ten thousand points and more.
* **Free Transform on a skewed symbol** (M8, #117, backlog P-005): scaling from a corner,
  turning from outside it and skewing from an edge are now covered end to end by a test on a
  slanted instance (the fix itself came with ADR 0111). The guide says what a handle scales
  from (#193). Rotation on Windows and FreeBSD (#479) could not be reproduced on Windows 10
  and stays open.
* **Documents too large to draw, shape-tween outlines on a guide, and small fixes from outside**
  (M8, backlog P-002, P-011 and P-012; ADR 0128).
  * **Security: no nesting of symbols hangs AniCraft.** The allowance of work one frame has
    (a million elements) now also counts the layers looked at, the size of each outline and
    how far into a long library a symbol is, so a file can multiply none of them by nesting.
    **Test Movie** has an allowance for each step: it used to look at every element of up to
    10,000 instances after every change, and give every button a whole frame's allowance at
    every move of the pointer (ideas from Agapenor's #13).
  * **A frame with artwork left out says so.** The status bar tells you once ("Some artwork
    on this frame is left out…"), Test Movie's Output panel says why a
    step stopped, and the commands that write frames (PNG, SVG, sequences, sprite sheet, GIF,
    animated PNG and WebP, video) add `"left_out": true` and a `"warning"` to their result
    instead of passing a partial picture off as the whole one. `anicraft-cli info` and the MCP
    `anicraft_render` caption say it too.
  * **Shape tweens along a motion guide keep their outlines** (jayzed80, #238). A raw shape's
    line pieces used to follow the guide one by one and cross the fill. Each piece now rides
    with the fill it edges, also when both keyframes have as many pieces; an edge two fills
    share goes with the lower fill. Outlines are no longer joined through a point where three
    or more lines meet, dashed and variable-width outlines keep their pieces, and a piece
    selected on a keyframe stays selected through the tween.
  * **Colours:** the Eyedropper's result names the colour it picked with its opacity
    (`#rrggbbaa`); `Rgba::to_hex_alpha` is the hex form that reads back as the same colour,
    and `to_hex` stays six digits for the exporters (NetterSilver, #233).
  * **Never crash:** the length of a vector with components past 1.8e19 is no longer infinite,
    so its direction is no longer lost (NetterSilver, #142; taken only out of range, so drawing
    costs the same); a private-use language tag such as `x-Arab` is not read as right-to-left
    (Hagai Baram, #486).
  * **Tests:** SVG path numbers past `f32` are refused (NetterSilver, #130); linked artwork
    survives SVG export and re-import with its link sanitised (FredApps, #500).
* **Reliability pass on the tests** (M8). Twelve runs of the whole suite after the review's
  fixes (the picture cache race and the split command fuzz) found no further flaky test. Tests
  that wait for another thread (a save, a freed port, a GPU start) now give it a minute instead
  of two seconds before failing on a busy machine; none of them asserts a time.

* **Reliability fixes from the November principal-engineer review** (M8,
  `docs/reviews/2026-11-principal-review.md`).
  * **Save is flushed to the disk** before the new file replaces the old one, as the
    crash-recovery copy already was: a power cut right after a save can no longer leave an
    empty document.
  * **History picks and Save As Command stay with their document.** Showing another tab used
    to keep the picked steps (and an open Save As Command) and apply them to that document's
    history.
  * **A document put aside keeps no pictures**, also when one was still being drawn as you
    switched.
* **The roadmap is now a guideline, with a parity matrix** (M8, ADR 0125). Docs only.
  `docs/parity.md` compares AniCraft with the reference app feature by feature (done, partial,
  missing, won't do), checked against the code and the guide. `docs/roadmap.md` replaces the
  milestone timeline with a prioritised backlog (stable ids, sizes, what can run in parallel),
  bugs and reliability first, and gives every open outside pull request a backlog id and a
  state: planned, superseded, declined or held. Every pull request, ours included, gets a
  principal-engineer review before it merges.

* **Text: paths you can reshape, lines on a path, and the rest of the text-field API** (M5,
  ADR 0107).
  * **Edit the path of text on a path in place.** With the Subselection tool (or Properties ›
    Path › **Edit Path**) the path a text follows shows its points: drag points and handles and
    the text follows live, one undo step a drag; add, delete and convert points as on a shape.
    Headless, the `path.*` point commands take the text's id.
  * **Several lines on a path.** Line breaks now set further lines alongside the path, each on
    its own parallel curve with its own letter spacing, anchored by the alignment; Flip moves the
    whole block. Up to 64 lines. (Line breaks used to be drawn as spaces.)
  * **`htmlText`** on dynamic and input fields, in the subset Flash fields took (`<b>`, `<i>`,
    `<u>`, `<font face size color>`, `<a href>`, `<p align>`, `<br>`), read into styled runs
    and written back; sanitised, so no tag, script or unsafe link survives as markup.
  * **Change events**: `field.addEventListener(Event.CHANGE, …)` fires once for each edit a
    viewer makes, and input fields have a **change event** in the Actions panel
    (`actions.set {element, event: "change"}`).
  * **`maxChars` and `restrict`** can be read and set by scripts; typing a refused character no
    longer deletes the selection.
  * **Embedded characters in the HTML export**: a dynamic field's **Embed** list
    (`text.field {embed}`) carries those letters' outlines in the page, so script-set text keeps
    your font in every browser. The font's licence bits (`OS/2` `fsType`) are checked first;
    fonts that don't allow it are left out and named in the report.
  * All of it plays the same in Test Movie and the HTML page (parity tests, including 400
    generated HTML strings through both readers).

* **An AI assistant works inside the folders you give it** (M8, ADR 0124). `anicraft-cli mcp`
  now needs `--automation-read-root <folder>` and `--automation-write-root <folder>`, and does
  not start without both (exit code 2, with a message that says what to add): **add the two
  flags to your MCP client's configuration.** The assistant's commands then read files only
  inside the read root (which may be given several times) and write only inside the write root.
  Every file a command touches is checked as the file it really is, with `..` removed, symbolic
  links and Windows junctions followed and, on Windows, letter case ignored; that includes files
  a command picks itself (a plain Save, Publish's outputs, the steps of a saved command, a
  linked video). A refusal comes before any file is touched and names the root. With
  `--bridge`, the window applies the roots to the assistant's commands only (control protocol
  2: a call that carries no roots may touch no file, and the bridge won't drive an older
  AniCraft). `serve` takes the same flags, optionally. The app and the other subcommands are
  unchanged, and the `ffmpeg` parameter is still refused over `mcp` and `serve`.
* **Fixes from the issue tracker, second batch** (M8). Thank you to everyone who reported these.
  * **Memory no longer grows while AniCraft is left running** (#454). The list of commands
    was rebuilt for the menu bar on every frame, and four of its texts were made afresh and
    never freed: about 1.5 kB a frame, 2.6 GB over a night of playback or a blinking cursor.
    Measured: looping playback grew 220.7 to 246.5 MB in five minutes before; the texts are
    now made once.
  * **A selection you move no longer cuts what it is dropped on until you deselect it**
    (#487, ADR 0122), as in Animate: a fill or stroke moved onto another stays whole and
    selected, can be moved on or back, and joins the drawing when the selection lets go.
    Undo takes back the move and the cut together. Scripts keep `draw.drop`; the editor uses
    the new `draw.float`.
  * **Modify › Document Settings opens** (#505): the stage's size, frame rate and colour in
    a dialog, with Animate's Ctrl+J. The menu item did nothing before.
  * **A motion guide with sharp corners is followed to its end** (#490). A zigzag drawn with
    the Line tool is one stroke per straight run, and only the first was the path, so the
    object stopped at the first peak or valley. Strokes that meet end to end are one path.
  * **Shift+F5 and Shift+F6 with no frames selected act on every layer** (#438), as F5 does:
    the frames F5 added to all layers come off all of them, and holding the key keeps going.
  * **Japanese, Chinese, Korean, Arabic, Thai and other scripts show in the interface**
    (#482): the Movie Explorer, the timeline, the Library and Properties drew them as empty
    boxes with the bundled fonts. A font of your computer that has the letters is added
    behind the interface's fonts the first time such text is shown.
  * **A long layer name stops before the layer's eye, lock and outline buttons** (#440),
    with an ellipsis, instead of running under them.
  * **CMYK JPEGs import in their own colours** (#447): already right since the picture
    decoders moved to the shared library; a test now keeps it so.
* **Requests from artists, second batch** (M8).
  * **Export SVG Sequence** (File › Export, `file.export_svg_sequence`, and
    `anicraft-cli export --format svg-sequence`): one `frame_00001.svg` per frame in a folder,
    each the same drawing Export Frame as SVG makes, for programs that read vector frames
    (#504).
  * **The timeline's current frame and frame rate are fields.** Click the frame number and type
    a frame to go there (a number past the end goes to the last frame), or drag it to scrub;
    click the frame rate to type a new one. Both are in the timeline's header, next to the
    transport (#462, #461).
  * **Every panel opens and closes from the keyboard**, with Animate's keys where they were
    free: Timeline Ctrl+Alt+T, Tools Ctrl+F2, Properties Ctrl+F3, Library Ctrl+L, Output F2,
    Colour Ctrl+Shift+F9, Swatches Ctrl+F9, History Ctrl+F10 (Actions stays F9), and **F4**
    hides every panel and brings them back exactly where they were. Align, Layer Depth and the
    Motion Editor take a key of your choice in the shortcut editor; the Window menu shows each
    panel's key (#456).
  * **With a menu open, pointing at another menu's title opens it**, as menu bars do everywhere
    (#455).
  * **Scroll bars are always there.** Wherever a panel or list holds more than fits, its scroll
    bar shows at rest, in a lane of its own, 10 points wide, with a handle that is easy to see
    and to grab; it no longer appears only when the pointer comes near (#483).
  * **The colour picker, as Animate's is laid out.** The colour and its hex are along the top
    and follow the swatch under the pointer, so you read a colour before you pick it; one
    button at the top right (a colour wheel, then a grid of swatches) turns the palette into
    the mixer and back; and the web-safe palette is in the order Animate users know, green
    across each block and blue down it (#434, #435, #437, #432).
  * A bitmap imported to the stage turns about the centre of its box (already so since the
    transformation point of ADR 0111; a test now keeps it, #466).

* **Fixes and hardening from the community** (M8). Thank you to everyone named here.
  * **Double-click the Hand tool to fit the stage in the window**, as in Animate; a single click
    still only selects the tool (#457, Wilder Ccasa).
  * **A new oval has eight points**, one every 45°, as Animate draws it (#459, NetterSilver).
  * **Bending an oval's edge with the Selection tool keeps its ends smooth**: the curves beside
    the one you drag turn with it, as when a handle is dragged (#460, NetterSilver).
  * **Animate documents**, each learned from files Animate saved (rcoenen): shape hints come
    across (Animate writes them as `morphHintsList`, which the importer didn't read); text that
    leaves `lineSpacing` out gets Animate's 2 px between its lines, not 0; and a dashed stroke
    that doesn't name its gap gets Animate's 6 px, not 3.
  * **Security: an assistant can't choose the program that makes or reads video.** Over `serve`
    and `mcp` (the live bridge too), Export Video, Import Video and every other command refuse
    an `ffmpeg` param: set
    `ANICRAFT_FFMPEG` yourself. `exec` and `run` keep it. A request line over 64 MiB is answered
    with an error instead of growing without bound (Dylan M. Taylor).
  * **Security: XFL folders.** A reference that climbs out of the package with backslashes
    (`..\x.xml`) is no longer read on Windows (Agapenor); only regular files are read, and never
    more than the size cap, however large a file claims to be (Dylan M. Taylor).
  * **Security: hostile documents stay bounded.** A file whose keyframes sit past frame 100,000
    opens with them trimmed to the limit commands already keep (Agapenor). A library whose
    symbols double at every level (2^32 shapes from 32 symbols) no longer hangs the stage or
    runs out of memory: one frame, or one bounds query, visits at most a million elements and
    draws what it reached (reported by Agapenor).
  * **Never crash:** a scene index or SVG frame number at the top of its range is an error, not
    an overflow; a rotation tween between huge or non-finite angles no longer hangs; `--fps` and
    `--scale` refuse `NaN`, infinities and numbers too large instead of quietly using the
    default (Mex, NetterSilver).
  * **Files:** brush sets, filter presets and swatch files saved with a byte-order mark by
    Windows editors import. A document that somehow holds a number that isn't finite still
    saves to a file that opens again: such a number is written as 0, and a ruined transform as
    no transform, where before it made the file unreadable (Mex, NetterSilver).
  * **Small things put right:** a colour such as `#+1+2+3` is no longer read as a colour; a
    script's Set Property values are clamped whenever a document loads; an object with a zero
    x scale keeps its direction when taken apart and put back; guide headings such as "Foo",
    "Foo", "Foo-1" get three different links (NetterSilver, Mex).
  * **Building on Windows:** the web build and the signing script work from a folder with
    square brackets in its name; `i18n-extract.ps1` gives back the caller's
    `ANICRAFT_I18N_OUT`; `guide-shots.ps1` takes the document tabs picture too (Mex).
* **From outside contributors** (M8; thank you).
  * **Trace Bitmap and Convert to Bitmap** (by NetterSilver, #489; fixes #463). **Modify ›
    Bitmap › Trace Bitmap…** turns a placed bitmap into filled raw shapes, one per area of
    colour, with Animate's colour threshold, minimum area, curve fit and corner threshold. The
    shapes are lines and quadratic curves that share their edges, so they tile without gaps and
    merge with raw shapes they touch. **Modify › Convert to Bitmap** draws the selection into a
    new Library bitmap and puts it in the selection's place. Both are one undo step, and
    `modify.trace_bitmap` and `modify.convert_to_bitmap` for scripts. A trace is bounded: a
    bitmap of up to 4096 × 4096 pixels, at most 20,000 shapes, and a picture that is all
    speckle at a low threshold is refused in a sentence instead of using gigabytes of memory.
    A 2048 × 2048 photo-like image traces in about 0.2 s, a 4096 × 4096 one in about 0.9 s.
  * **Selection dots follow a gradient's detail** (by Untoldent, #404, for #295). The stipple on
    a selected gradient fill now shows narrow bands, hard stops and a small radial centre in
    their own contrasting colour instead of blending across them, within a fixed budget of work
    per frame, so a screen-sized gradient costs about a fifth more than before
    (`docs/performance.md`).
  * **Hebrew letters draw, and `iw` means Hebrew** (by Hagai Baram, #486; ADR 0040). Builds with
    craft-fonts embed Noto Sans Hebrew as a fallback face, so Hebrew in layer, symbol and file
    names no longer shows as empty boxes; the legacy language code `iw` (`iw_IL`) is read as
    `he`. The interface is not offered in Hebrew yet: right-to-left layout waits for egui, and
    `i18n::is_rtl_code` is ready for it.

* **Data-driven animation** (#416, #417, #418, ADR 0118, M6): keep the numbers behind an
  animation in the document and let them drive it.
  * **Data tables in the Library.** **File › Import › Import Data Table…** reads CSV, TSV or
    JSON: the first line names the columns, cells that aren't numbers become gaps, and columns
    with no numbers are left out (the status bar says which). A table is looked up by row
    number, a row per frame, or by a **key column** such as an age or a time. **View Table**
    shows every row and column. Tables are saved in the `.anicraft` file.
  * **Bind to Data** (Modify › Data, or the Data section of a symbol instance's Properties): a
    column drives the instance's **X**, **Y**, **Scale X**, **Scale Y**, **Rotation**, **Alpha**
    or **the frame a graphic symbol shows**, over a span of frames. Set the frames, the rows or
    keys the span runs between (backwards too), a scale and an offset, and **Linear** or
    **Step** between rows; the stage follows as you change them. The stage, Test Movie and
    every export that draws frames show the same thing.
  * **Import Again** replaces a table's values from a revised file, and everything bound to it
    follows with no keyframes to redo.
  * **Bake to Keyframes** writes what the bindings show as ordinary keyframes; every frame
    looks as it did. Use it before Lottie export, which writes keys.
  * Headless: `data.import_table`, `data.set_table`, `data.list`, `data.get`, `data.set_cell`,
    `data.set_key`, `data.remove`, `data.bind`, `data.unbind`, `data.bindings` and `data.bake`,
    over the CLI and MCP; plug-ins may use all but reading a file.
  * Not yet: bindings don't follow copy, paste or duplicate; cells aren't edited in the viewer;
    baking inside a motion tween.

* **Import Video** (#369, ADR 0116, M5): **File › Import › Import Video…** brings in MP4, MOV,
  WebM and any other video the ffmpeg on your computer reads, for reference and rotoscoping.
  * **Frames in the document**: the video's frames become bitmaps on a new layer from the
    playhead, one keyframe per frame at the document's frame rate, kept together in a Library
    folder, with the video's sound on a layer of its own in time with them. Choose a frame
    step (2 animates on twos), the largest size, and where to start and how much to take.
  * **Reference layer for tracing**: a locked guide layer right under the layer you are on shows
    the video beneath what you draw as you scrub and play. The video stays a file, adds nothing to the document
    and is never in the movie or an export. Fade it with the layer's opacity; relink a moved
    file or remove the video in Layer Properties.
  * **Told up front**: before anything starts, the window says how many pictures of what size
    will come in and how much memory they take, and where a long video is cut short (2000
    pictures or 1 GB at a time) with what to change. A progress window with **Cancel**;
    cancelling leaves the document exactly as it was, and the whole import is one undo step.
  * AniCraft still holds no video codec: your own ffmpeg does the decoding (the one Export
    Video uses). Without ffmpeg, the window says how to install it.
  * Headless: `file.import_video`, `file.video_info`, `layer.set_video`.

* **Themes of your own** (#340, ADR 0117, M8): a theme is a small JSON file that names colours
  for the interface's roles, kept in `themes` in the settings folder (`data/themes` in a
  portable copy).
  * **Preferences › Appearance › Theme** lists your themes under the built-in ones and applies
    one as soon as you click it. **Export Current Theme** writes the look in use as a file to
    start from, **Open Themes Folder** shows where they are, and **Reload** reads them again, so
    an edit shows at once without restarting or rebuilding.
  * **A theme that would be hard to read is not used.** Contrast is measured for every pair of
    colours drawn together: text needs 4.5:1 and icons and the focus ring 3:1 (WCAG AA). A theme
    that falls short, names a role that doesn't exist or has a colour that can't be read is
    refused whole, never applied in part, and says what to change, such as "text_dim on panel
    has a contrast of 2.47:1; it needs 4.5:1".
  * **Colour in icons and accent gradients**, from the theme: `icon_accent` fills an icon's
    closed shapes under its outline, and `accent_end` turns the accent bars beside panel titles
    and under the active tab into a gradient. The built-in themes are unchanged.
  * `anicraft --check-theme <file>` checks a theme without opening a window, and
    `anicraft --theme <file>.json` uses one for a single run.

* **Convert Audio to Keyframes and Auto Lip-Sync say when a sound can drift** (ADR 0114
  follow-up, M8): with a sound whose sync is Event or Start, the dialog notes that the keys
  can drift from what is heard after a jump on the timeline, and that Stream keeps them locked.

* **Convert Audio to Keyframes and Auto Lip-Sync** (ADR 0114, #332, M5).
  * **Convert Audio to Keyframes** (Modify › Timeline, or **To Keyframes…** in a sound
    keyframe's Properties): the sound's loudness on each frame drives an object on another
    layer. Pick its **scale**, **alpha**, **X** or **Y offset**, **rotation**, or a graphic
    symbol's **first frame**, and the value in silence and at the loudest frame. **Threshold**
    ignores background noise, **Smoothing** calms the movement without moving the beat,
    **Key every** animates on twos or threes, and stereo sounds can be measured by channel. The
    keys are written as **keyframes**, or as a **motion tween's property curve** that the
    Motion Editor shows.
  * **Auto Lip-Sync** (Modify › Timeline, or **Lip Sync…** beside Looping for a graphic
    instance): speech picks the frame of a graphic symbol of mouth poses for every frame, from
    five mouth shapes (rest, open, wide, round, closed). Mouths are found by the symbol's frame
    labels, as the Lip-sync mouth chart template names them, and can be changed. It listens to
    where each frame's energy lies, with no speech recognition and nothing sent anywhere; it
    is a first pass to polish by hand.
  * **Everything previews live**: a graph of the sound's loudness with the threshold, the
    value the keys follow and where each key lands (or a row per mouth), and the keys
    themselves on the stage and the timeline. OK is one undo step; Cancel leaves nothing.
  * Headless: `sound.to_keyframes`, `sound.lip_sync` and `sound.analyse` (levels or mouth
    shapes per frame), in `anicraft-cli`, MCP and plug-ins. The same sound always gives the
    same keys.
  * Fixed: a test of the graphics-failure handling could fail at random when another test was
    running the app at the same moment; it no longer shares state with them.
* **Pen tool improvements** (fixes #319, ADR 0115, M1): the Pen now does what Animate's does
  on the point you just placed and on paths you drew earlier.
  * **Click the last point** to make it a corner, so the next segment leaves it sharp; click
    it again, double-click, or press Enter or Esc to finish. **Drag from it** for a new
    handle. **Alt-drag it** to draw its curve again, with the old curve in view until you
    let go.
  * **Shift** keeps new points and handles on steps of 45°, and the segment your next click
    would add is previewed as it will curve.
  * **On a selected path**: click a smooth point to make it a corner and a corner to delete
    it, click the outline to add a point, and click an open end to carry on drawing the same
    path (its other end closes it). **Ctrl-click** (⌘) selects a path with the Pen.
  * A mark beside the pointer says what a click will do: plus, minus, caret, ring, slash or
    square.
  * Headless, CLI and MCP: `path.extend` continues an open path from either end.
  * Not yet: continuing a merged line as the same stroke, and real pen cursors.
* **Keep area for squash and stretch** (fixes #408, ADR 0115, M1): a **Keep area** checkbox
  on classic, shape and motion tweens (Properties › Frame, and the Motion Editor). The tween
  scales width and height geometrically, so a squash from 100 × 100 % to 200 × 50 % passes
  through 141 × 71 % and keeps its area on every frame, where it used to bulge by 12.5 %.
  * On a motion tween, stretch one direction and the other follows by itself; the Motion
    Editor draws the curve it follows. Key it yourself at any time.
  * Off by default and per tween. Tweens without it, and older files, play exactly as before.
  * Every export shows it. Headless, CLI and MCP: `timeline.set_keep_area`.

* **Bitmaps and sounds kept in Animate's own data format** come across from `.fla` and XFL
  files. Animate often keeps a library image or sound only as its own data file in `bin/`
  (no PNG, JPEG or WAV beside it); these used to be reported as "stored in Animate's own
  format" and left out. Lossless bitmaps now decode with their transparency, and raw 16-bit
  sounds come across as WAV, with the frames that play them. Variants not yet seen in real
  files (other pixel formats, uncompressed or JPEG-backed bitmaps, compressed or 8-bit sounds)
  are still named in the report with why. The decoder (`anicraft-flamedia`) is shared with the
  Flash 8–CS4 importer, whose media streams hold the same bytes.
* **Layer parenting** (fixes #388, ADR 0113, M7): a layer can follow another layer, as in
  Animate, so a forearm moves with the upper arm while each keeps its own tweens.
  * **Parenting view** in the timeline: the tree button beside **Layers** (or View › Parenting
    View) shows a dot for every layer. Drag from a layer's dot to the layer it should follow;
    a line joins them and chains step in like a tree. Click a dot, or right-click a layer and
    choose **Parent**, to pick the parent from a menu or choose **No Parent**. Modify ›
    Timeline › Remove Parent. The dots work from the keyboard and with screen readers.
  * **The layer stays where it is** when you parent, re-parent or unparent it, in one undo
    step. Deleting a parent layer leaves its followers in place.
  * It follows the first object on the parent layer at every frame: position, rotation, scale
    and skew, through tweens, motion guides and bones. Not colour effects, filters, opacity or
    visibility. Chains can be as long as you need; a layer can't follow its own follower.
  * You edit a parented layer on the stage as always: moving, transforming, typing a position
    and drawing all go where you put them.
  * The stage, Test Movie and every export show the same thing; the camera, layer depth, masks
    and folders work as before. Files without parenting are unchanged.
  * Headless, CLI and MCP: `layer.set_parent`, `layer.remove_parent`, `layer.parents`, and
    `file.new_sample {"which": "arm"}` for an arm of three parented layers.
  * Not yet: changing the parent part-way through the timeline; Edit Multiple Frames and
    motion path editing in stage space on a follower; importing parenting from Animate files
    (the format isn't publicly described).
* **Several documents open at once, each in a tab** (ADR 0112, #420, M8).
  * **Document tabs** below the menu bar: the file's name, a dot while it has unsaved
    changes, and a × to close it. Click a tab to show its document, middle-click to close it,
    drag it to reorder, right-click for Close, Close Others, Close All and showing the file
    in your file manager. **Ctrl+Tab** / **Ctrl+Shift+Tab** and **Ctrl+PageDown** /
    **Ctrl+PageUp** switch; **File › Close** (**Ctrl+W**) and **Close All** (**Ctrl+Alt+W**)
    as in Animate; the Window menu lists the open documents.
  * **Each document is its own**: undo history, selection, playhead, zoom and pan, timeline
    scroll, Library and Motion Editor state are kept per tab; tools, colours and the panel
    layout stay as they are.
  * **New, Open, recent files, dropped files and restored copies open in a new tab**, so
    opening a document no longer asks about (or replaces) the one you were in. A file that is
    already open is shown instead. The untouched sample makes way for the first document.
  * **Unsaved changes**: closing a tab asks about that document; quitting asks once and
    lists every unsaved document, with Save All.
  * **Autosave and crash recovery** keep one copy per open document and restore each into
    its own tab.
  * **Copy and paste between documents** brings the symbols, images and sounds the artwork
    uses into the other Library, renamed when a name is taken ("Ball 2"); pasting again reuses
    them. Before, a pasted instance could show a different symbol that happened to have the
    same id, and images didn't come at all.
  * Screen readers get a tab list of the open documents. A document that isn't shown keeps no
    render caches.

* **Lines are drawn once, with no darker edges where their pieces overlapped** (ADR 0110, M3).
  A line used to be filled as many small overlapping pieces, and pixels on its edge where two
  pieces met came out up to half a pixel too dark: along wide curves, at round corners and
  ends, where dashes' round ends ran together, and as dark knots at the corners of outlined
  rectangles at small sizes. A line is now filled as one outline, on the stage (GPU and CPU)
  and in every render and export of pixels, so it looks the same as the fill Convert Lines to
  Fills makes from it: identical with corners, flat or square ends and dashes on straight
  runs, and within the renderer's 0.1 px flattening on curves and round ends.
  * A see-through line that crosses itself, folds back, or has overlapping dashes is covered
    once everywhere, as before, and now also exactly at the edges of the overlap.
  * SVG and HTML exports of variable-width lines write one clean outline instead of hundreds
    of overlapping pieces.
  * Render time is unchanged for ordinary outlined artwork (2,000 outlined shapes at 1080p:
    9.3 to 9.0 ms; the renderers get 3 to 4 times fewer edges) and 4 to 8 % more for scenes
    made only of lines that cross themselves.
* **The transformation point, a box that turns with the object, and layer opacity, from user
  reports** (ADR 0111, M1).
  * **Move the transformation point** (#302, #280, #178, #183): with Free Transform, drag the
    white circle to where the object should turn; it snaps to the box's corners, sides and
    centre (Alt places it freely) and can sit outside the box. Double-click it to centre it
    again. Rotating turns about it, and Alt scales and skews about it.
  * **A symbol instance keeps its point**: it is saved with the instance and used by Free
    Transform, Rotate 90° and Flip, the Scale and Rotation fields in Properties, and classic
    and motion tweens, so an arm keyed at two angles swings from its shoulder. Properties
    shows it as **Pivot** with **Reset**; Modify › Transform › Reset Transformation Point.
    Shapes, groups, text and several objects have a point while they stay selected with Free
    Transform. Files and tweens made before this are unchanged.
  * **The box turns with the object** (#175): one selected object shows its own box, turned,
    scaled and skewed as it is, and its handles stretch it along its own sides.
  * **Layer opacity** (#279): 0 to 100 % in Layer Properties and in the layer's right-click
    menu, shown beside the layer's name. The layer fades as one (overlapping shapes don't show
    through each other), a folder fades the layers in it, and it is in the movie: the stage,
    Test Movie and every export.
  * Headless, CLI and MCP: `modify.transformation_point`, `modify.reset_transformation_point`,
    `layer.set_opacity`, and `opacity` on `layer.set_properties` and `layer.properties`.
  * Changed: with Free Transform, a press on the very centre of the box now takes the
    transformation point; drag anywhere else inside the box to move the object.

* **Fixes from your reports: drawing, selection, transform and the timeline** (M1, ADR 0108).
  * **Fixed: a drawing could vanish under a new brush stroke** (fixes #308). Where a stroke
    crossed an older one at a shallow angle, the merge could lose the older fill, sometimes
    the whole drawing. Such a merge is now refused and the new stroke stays whole on top, so
    nothing drawn is lost.
  * **Pasted merge-drawing shapes float** (fixes #391): Paste in Center and Paste in Place leave
    them whole and selected, as in Animate, so a copy can be dragged off its original. They
    join the drawing when deselected or let go after a move; Undo takes the paste back in one
    step.
  * **Paste takes a picture copied in another app** (fixes #263): a paint program's pixels or a
    screenshot lands in the middle of the view as a bitmap, from the menu and with
    **Ctrl+V**. Desktop app only; vectors from other apps are not read yet.
  * **Timeline**: with several frames selected, **F6** and **F7** key every frame of the range,
    not only the first (fixes #272). Selected keyframes show a hand pointer and drag away, a
    press on the left of a keyframe no longer resizes the span before it, and a drag from an
    unselected keyframe says how to move one (fixes #344). F7 on a keyframe keeps its drawing
    and makes the blank keyframe on the next frame (fixes #372, already in 0.3.0).
  * **Fill and Stroke in Properties**: turning a fill off and on brings back its colour or
    gradient instead of white (fixes #292); with only an outline selected, Fill fills what it
    surrounds (fixes #291); Stroke has a checkbox too, and the width stops at a hairline (0.1)
    instead of removing the stroke (fixes #393).
  * **Free Transform shows a rotate cursor** just outside the corners (fixes #194), so the
    rotate zone can be found.
  * **A relaxed double-click counts** (fixes #192): two clicks up to half a second apart are a
    double-click, as on the desktop; before, selecting a fill with its outline often took
    several tries.
  * **A dragged edge bends into an even arc** wherever it is grabbed (fixes #186), instead of
    bulging beside the pointer.
  * **Resizing the Timeline or a dock keeps the artwork where it is on screen** (fixes #423;
    after Call4han's #424). A view still as Fit in Window left it goes on fitting.
  * **Selection dots hide behind masked artwork** only where its mask shows it (after
    Untoldent's follow-up to #404), at the same speed.
  * Checked and kept fixed with tests: a flipped symbol or image is no longer squashed by the
    Properties panel, and undoes (fixes #310, #371); Break Apart works on an imported image
    and a second time on text (fixes #341, #299).

* **Modify › Shape, the colour picker's eyedropper and transformation origins, from user
  reports** (ADR 0109, M1).
  * **Convert Lines to Fills** (#179): each selected line becomes a fill of its exact outline
    in the line's colour, with its caps, joins, dashes, dots and width profile. The outline is
    made of curves, not flattened points: a straight line becomes four corners. In merged
    drawing the fill joins the drawing; a drawing object keeps its fill and gets the outline
    above it. Measured against what the renderer strokes: the same area to within a pixel.
  * **Expand Fill…**: grow or inset the selected fills by a distance in stage pixels. Growing
    rounds corners, insetting keeps them.
  * **Soften Fill Edges…**: a soft edge of 1 to 50 bands of the fill's colour or gradient,
    fainter outwards, added round the fill or taken from it.
  * **The colour picker is an eyedropper** (#288): while any colour picker is open, click the
    stage to take the colour drawn there, from gradients, bitmaps, lines and symbols alike; a
    chip by the pointer shows it first, and Esc closes the picker without picking.
  * **Transform about** (#296): with Free Transform, several selected objects turn, scale and
    skew as one arrangement (as before), each about its own registration point, or each about
    its own centre. The stage marks each point; Rotate 90° and Flip follow the choice; Modify ›
    Transform › Next Transformation Origin can be given a key.
  * Headless, CLI and MCP: `modify.lines_to_fills`, `modify.expand_fill`,
    `modify.soften_fill_edges`, `paint.sample`, `modify.transform_origin`, and `origin` on
    `modify.transform`, `modify.rotate_cw/ccw` and `modify.flip_h/v`.
  * Fixed: zoomed in past about 2000 % on a wide dashed or tapering curved line, a stray disc
    could appear on the line.

* **Requests from the issue tracker: layers by drag, all-layer buttons, sizes and more** (M8).
  * **Drag a layer to reorder it** (#407, and part of #241 and #331): drag a layer by its name;
    a line shows where it lands, a folder lights up when the layer goes inside it, **Esc**
    cancels. Folders, masks and guides move with everything in them, a drop is one undo step,
    and the list scrolls when the drag nears its top or bottom. Headless: `layer.move {layer?,
    before | after | into}`. The up and down buttons and menu items stay for the keyboard.
  * **The eye, padlock and outline square above the layer names** show, lock or outline every
    layer at once, as in Animate (#422); `all: true` (and `on`) on `layer.toggle_visible`,
    `layer.toggle_lock` and `layer.toggle_outline`. The camera layer is left alone.
  * **The line between the layer names and the frames drags** (#384), from 150 to 600 points;
    double-click it to put it back. The width is kept in the preferences.
  * **Symbol types are listed as Movie clip, Button, Graphic**, and Convert to Symbol offers a
    movie clip the first time, as Animate does (#419). The `modify.convert_to_symbol` command's
    own default is still a graphic, so scripts make what they made.
  * **Size in Properties** (#294): the selection's width and height in stage pixels; a new
    value stretches it from its top-left corner.
  * **The Brush and the Paint Brush keep their settings between sessions** (#331): size, tip,
    smoothing, pressure, taper and texture, each tool its own.
* **Fixed: start-up, graphics and opening Flash files, from user reports** (ADR 0105, M8).
  * Fixed: most `.fla` files saved by Flash CS5 to Animate were refused with "the archive is
    damaged: the central directory is outside the archive" (#356, #385). Flash writes the
    archive's closing record with the file list's size 54 bytes too large whenever `mimetype`
    isn't the first file; AniCraft now reads those as Animate does. Archives that really are
    damaged are still refused.
  * Fixed: the cause of AniCraft closing as it opened or when its window was resized (#264,
    #309, and most "won't open" reports: #421, #412, #313, #286, #285, #268, #164). The stage
    handed its drawing to the graphics card while the window was setting itself up, which the
    graphics library refuses ("Failed to wait for GPU to come idle before reconfiguring the
    Surface"). 0.2.1 closed on that error; later builds survived it with a skipped frame and a
    line about the graphics driver. Now it doesn't happen: stage drawing is handed over only
    while a frame is being drawn. Measured: the error in 3 of 20 starts before, 0 of 20 after.
  * Fixed: on a computer whose graphics driver crashes AniCraft as it starts, AniCraft opened
    only every second time (#335). The way of drawing the window that crashed now stays last for
    the next five starts, then gets one more chance, and is held back longer each time it fails
    again (25, then 100 starts). `--renderer` still tries what you ask for first.
  * Fixed: on Linux, after **Add to Applications Menu**, the menu and dock could keep showing a
    generic icon when another installer had left an icon cache in `~/.local/share/icons`
    (#348). The cache is brought up to date.
  * The web version keeps fewer drawn frames in memory: 256 MB at most instead of 768 MB (#314:
    900 MB for a short animation). The desktop is unchanged; idle, it uses no CPU.

* **Fixes and polish from outside contributors** (M8). Thank you all.
  * **Fixed: no menus on macOS** (fixes #187, #247, #398; Oskar Raszkiewicz). The window keeps
    the standard macOS title bar and the menu row sits under it; before, the title bar covered
    File, Edit and the rest unless the window was full screen (ADR 0006).
  * **Fixed: Ctrl+C, Ctrl+X, Ctrl+V and Ctrl+Shift+V did nothing on the stage** on desktop builds
    (fixes #197; jayzed80). They copy, cut, paste and paste in place again; text fields keep
    their own copy and paste.
  * **Fixed: grouped artwork in Animate documents came in scaled and moved twice** (fixes #411;
    Vincent Agerbech, with the nested-group test from NetterSilver). A 50% instance in a group
    drew at 25%; group members now land where Animate puts them.
  * **Selected raw artwork is easier to read** (fixes #295; Untoldent): finer, staggered dots in
    a colour that contrasts with each fill, stroke or gradient instead of blue and white ones,
    thin selected lines stay visible, and artwork on top hides the dots under it.
  * **Raw drawings act as one shape** (scks1): Align and Distribute keep a fill and its outline
    together (fixes #301), Rotation and Scale in Properties turn and scale a selected raw
    drawing about its centre (fixes #297), and changing the stroke of a whole raw drawing no
    longer gives its fills a second outline (the doubled stroke of #389).
  * **A group's registration point is the centre of what was grouped** (Koolskull, ADR 0073),
    not the corner of the stage, so Rotation and Scale in Properties turn it about itself. The
    artwork stays where it was; edit the group to move the point.
  * **Edit bar** (Untoldent, gmrmad1): inside a symbol, group or drawing object, one click on the
    scene name goes back to the scene and the arrow beside it opens the scene menu (fixes #353);
    scene rows in that menu are clickable across their whole width; Insert › Scene is now
    **New Scene**. The zoom percentage is a field you can type in, with its presets on the
    arrow beside it (fixes #43).
  * **Properties › Scale has a lock** (fixes #304; gmrmad1): with it on, changing one of width
    or height changes the other in proportion.
  * **Names are selected when a dialog opens** (fixes #196, #322; Untoldent): Convert to Symbol,
    Rename Layer, Rename Scene, Layer Properties and the other name prompts, so typing replaces
    the name.
  * **Timeline** (gmrmad1): dragging the playhead on the ruler stops at the last frame that has
    material (fixes #352), and a playhead past the end of a scene no longer shows the next
    scene's artwork on the stage (fixes #305).
  * **Camera** (Kushagra Kumar): with the camera layer hidden, Preview Through Camera no longer
    blocks drawing on the stage (fixes #126).
* **From outside contributors** (M8; thank you).
  * **Free Transform skews** (by mypenc, #176, for #174). Drag the line between two handles
    of the selection box to shear the artwork along that edge, as in Animate: the opposite edge
    stays put, **Alt** skews about the centre, and the cursor shows the direction. One undo
    step per drag; works with Edit Multiple Frames.
  * **Fill and stroke alpha** (by Koolskull, #354, ADR 0102). The colour picker has a labelled
    **Alpha** row (a slider and a percent) for a solid fill and for a stroke, on the Tools
    squares, the Colour panel and Properties; hex takes `#rrggbbaa`. A clear fill is still a
    fill; no fill is the type None. Each stop of a gradient keeps its own alpha and its marker
    shows it. A brush stroke that isn't fully opaque stays its own shape over what is behind
    it, so crossings darken, and the ink is drawn at that alpha while the pen is down. Opaque
    strokes join as before.
  * **Remote control: an assistant edits the window you have open** (by lienatanael-dev, #216,
    ADR 0104, `docs/control-protocol.md`). `anicraft --control 9878` (or
    `ANICRAFT_CONTROL_PORT`) lets an assistant edit the open document through a port on this
    computer only; `anicraft-cli mcp --bridge 9878` is the MCP server's five tools acting on
    that window. Edits show at once and undo with Ctrl+Z; they wait while you drag, so undo
    steps never mix; the status bar says "Remote control on (port 9878)". Off unless you start
    AniCraft this way. Each run has a fresh token in `control.json` in the settings folder
    (readable only by you; `ANICRAFT_CONTROL_TOKEN` overrides it); anything that isn't a JSON
    request with that token is refused. Added in review: the port closes with the window, a
    connection that sends nothing is dropped after 10 s, the token file is always created new
    and owner-only, and a portable install keeps it in its own folder
    (`ANICRAFT_CONTROL_FILE` tells the bridge where).
  * **Georgian, ready for its translation** (by Davit Matchakhelidze, #160). Builds made with
    craft-fonts embed Noto Sans Georgian as a fallback face and offer Georgian (`ka`) once its
    catalog is in craft-i18n; a build without the face doesn't offer it, and a damaged font
    file is never loaded.
* **Fixes and polish from outside contributors.** Thank you all.
  * **Shape tweens carry a raw shape's line with its fill** (#119, NetterSilver): when the two keyframes' lines have different numbers of pieces (a triangle into a hexagon), the pieces join into outlines that morph as the fill does, with no side left bare and no line left standing; a line on one keyframe only grows in or shrinks away, and shape hints steer the line too.
  * **Flipping no longer squashes a shape to 1 %** (#116, jayzed80): the Scale fields in Properties show a mirrored scale as a negative percentage and never rewrite a value they only show.
  * **SVG path data**: long runs of implicit line, curve and move commands keep every point (Mex).
  * **Scripts**: `Math.round` keeps negative zero and `Math.min`/`Math.max` order signed zeros as ECMAScript does, in Test Movie and the HTML player alike (Mex); a surrogate pair written as two `\u` escapes in a string makes one character (NetterSilver).
  * **Strokes**: an odd dash list of 9 to 15 lengths repeats whole instead of being cut mid-pattern, and a dotted line's spacing stays in range under overshooting eases (NetterSilver).
  * **Geometry**: a rounded rectangle with a negative size is the same box as the plain one (NetterSilver), and a matrix whose inverse would overflow has none (Mex).
  * **Commands**: a `bezier` ease with a malformed entry is refused rather than half-read, and a colour starting with `##` is not a colour (NetterSilver).
  * **CLI and MCP**: `anicraft-cli <subcommand> --help` (and `help <subcommand>`) print that subcommand's usage (#153, jayzed80); the usage says which frame numbers are 1-based and which 0-based (#152, jayzed80); the MCP render caption reads `1280×720` (#311, Efe Şahinbaş); `--help` lists the light theme (Mex).
  * **Docs**: plug-in element kinds and `null` bounds, opening Animate files directly from the CLI, and status notes that had gone out of date (Mex). Localisation tests for Hebrew dual plurals and the product name (nocturney).
* **Licences: the shared libraries' exceptions, and the licence check back in CI.** `symphonia` (MPL-2.0, sound decoding through `craft-audio`) and `jpeg-encoder` (IJG, JPEG export through `craft-image-codecs`) are accepted as crate-scoped exceptions, named in `NOTICE` and `ATTRIBUTION.md`, with the reasons in `docs/legal/compliance.md`. CI runs `cargo deny check licenses bans sources` in its own job again, since the shared gate doesn't.
* **Filters: animated colours and switches, built-in presets, and filters on text** (ADR 0099,
  M5).
  * **Filter colours animate** in a motion tween: a glow's or shadow's colour, a bevel's shadow
    and highlight, and each stop of a gradient filter's ramp. The Motion Editor has a row per
    colour with a swatch (pick a colour to key it at the playhead); click the row for its Red,
    Green, Blue and Alpha curves. Colours change the way a Tint does.
  * **Quality, Inner, Knockout and Hide object animate as steps**: a key holds until the next
    one, so a switch turns on exactly at its frame.
  * Editing a filter's colour or a switch in Properties inside a tween keys it, like its numbers.
  * **Classic tweens between different filter lists** now fade: a filter only one keyframe has
    fades in or out, and the ones both have change from one to the other (before, the first
    keyframe's filters held).
  * **Built-in filter presets**: Soft Shadow, Hard Shadow, Neon Glow, Outline, Emboss, Engrave,
    Soft Focus and Greyscale. They can't be deleted; untick one under **Built-in Presets** to
    take it off the menu (`filter.preset_hide`).
  * **Filters on text**: static, dynamic and input text take filters in Properties as movie
    clips do, on the stage, in Test Movie and in every export, and they tween. Animate files'
    filters on text fields now come in instead of being reported.
  * Headless: `motion.set_key {property: "filter.0.color", color: "#ff3ea5"}` keys a whole
    colour; channels and switches are `filter.0.color_red`, `filter.0.knockout` and so on.

* **Mixed armatures: symbols and shapes in one armature** (ADR 0098, M7).
  * A body drawn as a shape that bends can carry a head, hands or props that are symbol
    instances, and an instance's bone can end on a shape that then gets bones of its own. One
    armature can hold several shapes with bones.
  * With the **Bone tool**, drag from a shape's bone end onto a symbol instance, or from an
    instance onto a shape and on inside it. The **Selection tool** poses the whole chain by IK;
    poses tween, and springs and joint translation act across both kinds.
  * The **Bind tool** binds and paints the points of the shape the picked bone is inside.
  * **Remove Bone** frees the instances and shapes the bone moved, as they look.
  * Headless: `bone.add` takes `parent` (a bone to continue from) and shapes as `to`;
    `bone.info` lists `members`, `shapes` and whether the armature is `mixed`.
  * Files: a document with a mixed armature is saved as format version 4, which earlier
    versions refuse with a clear message. Every other document is saved exactly as before.
  * Fixed: duplicating a symbol that holds a shape armature kept the copy's shape from bending.
* **Styled text: per-character and paragraph styles** (ADR 0085, M5).
  * Select characters while typing on the stage and set their **font, size, colour, bold,
    italic, letter spacing, superscript or subscript, underline and link** in Properties; the
    section shows what the selection shares and marks the rest **mixed**.
  * **Paragraph styles**: alignment, first-line indent, left and right margins and line spacing
    per paragraph.
  * Typing continues the style before the caret; copy and paste inside AniCraft keeps styles,
    text from other apps pastes plain.
  * Each run is shaped on its own and lines wrap across runs; outlines are stored as before, so
    older files open and save unchanged. Every export draws each colour; SVG writes links.
    Break Apart gives one shape per colour.
  * **Animate files** keep their `DOMTextRun` styles in one block per field (they were split into
    a block per style before), with superscripts, indents, margins and links.
  * Headless: `text.style`, `text.paragraph`, `text.styles`; `text.create` and `text.edit` take
    `runs` and `paragraphs`.
* **Floating windows open below the menu bar**: no dialog (the Custom Ease window among them) can
  cover File, Edit and View any more.
* **Security: safer reads and temp files.** Import to Library checks an image's size (256 MiB) before reading it, and saves, audio exports and the video soundtrack write their temporary files under unguessable names, created exclusively.

* **Saved commands (command macros)** (ADR 0097, M6).
  * In the **History** panel, **Ctrl+click** steps (Shift+click a range) and choose **Save As
    Command…**: the steps come back at the end of the **Commands** menu, to run on whatever is
    selected as **one undo step**. Steps that name a layer or object of this document act on the
    active layer or the selection instead; a step that can't be kept (the clipboard, particular
    path points or Library items) is named with the reason.
  * A run that fails at a step changes nothing and says which step stopped it.
  * **Commands › Manage Saved Commands…**: run, reorder, rename, delete, give a **shortcut** (the
    Keyboard Shortcuts editor, under Commands) and add one from a file. **Commands › Run
    Command…** runs a saved command file.
  * Saved commands are small JSON files in the settings folder's `Commands`, easy to share. They
    may do only what a plug-in may (no files, clipboard or preferences), and plug-ins can't run
    them. `anicraft-cli run` takes them; `macro.*` commands work headless and over MCP.
* **Search the user guide, and help for what you are working on** (ADR 0096, M8).
  * **Search** in every page of the bundled guide, offline: results as you type with the
    chapter, heading and a passage with your words marked; `/` goes to the field, arrows move
    through results, Enter opens one. `anicraft-cli guide search <words>` prints the same results.
  * **F1** opens the guide at the section for the dialog in front, the panel or tool under the
    pointer, the focused panel or the tool in hand (F1 on the Bone tool: building an armature).
    Also **Help › Help for This**, **Help › Search the User Guide**, **? Help for…** in every
    panel menu, and F1 on a command in the command palette.
  * The keyboard shortcut editor moves from F1 to **Ctrl+Alt+Shift+K**, as in Animate.
  * A new chapter, **Using this guide**.

* **Sound output polish** (ADR 0095, M5).
  * The playhead follows the sound being **heard**: the device's latency is taken off and slow
    frames are dropped rather than drifting (within a frame over an hour of play in tests).
  * **Event sounds play to their end** when Loop Playback goes round and after the playhead stops
    on the last frame; pressing Enter stops all sound.
  * **Volume and mute** in the timeline header (also **Control › Mute Sounds** and **Preferences ›
    Sound**): for listening only, kept in your preferences, never in exports.
  * **Control › Audio Scrubbing** turns scrubbing off or on; a scrub plays at least 1/20 s.
  * No sound device, or one unplugged mid-play, never crashes: playback carries on silently with a
    notice and a log line, and the next play opens the device again.
  * The **web version plays sound** through Web Audio.
* **Portable copies and AppImage desktop integration** (ADR 0094, M8).
  * **The Windows zip and the Linux tar.gz are portable**: preferences, autosaved work, logs,
    plug-ins, templates, brushes, filter presets, workspaces and recent files stay in a `data`
    folder beside AniCraft. A file named `anicraft-portable` next to the program (or next to
    `AniCraft.app` or an `.AppImage`) is what makes a copy portable; delete it to use your user
    folder. A portable folder that can't be written falls back to your user folder and says so.
  * **Preferences › About** shows the version, whether this copy is installed or portable, and
    every folder AniCraft keeps things in, each with an Open button.
  * **AppImage: Add to Menu.** The first start from an AppImage offers once, in a card that
    nothing waits on, to add AniCraft to your applications menu and open `.anicraft`, `.fla` and
    `.xfl` files with it. Only `~/.local/share` changes; Preferences › About removes it again,
    and the entry follows the AppImage when you move or update it. Headless:
    `desktop.integrate`, `desktop.remove`, `desktop.status`.
  * **Store readiness:** a Packaging lint job validates the Flatpak manifests, the AppStream
    metainfo (`appstreamcli validate`), the desktop entry and any winget or MSIX manifests.
    Nothing is submitted.

* **Brushes and erasing, second slice: tilt, textured brushes, erasing inside symbols, profiles
  in the merge** (ADR 0093, M7).
  * **Pen tilt** shapes the Brush: it turns the tip with the way the pen leans and paints up
    to twice as wide as it lies down (the Paint Brush too). A mouse is never affected. Desktop
    systems don't pass tilt on to AniCraft yet, so the Tilt options stay hidden in Properties
    until a pen reports it; scripts and MCP send it in `draw.brush` points as
    `[x, y, pressure, altitude, azimuth]`.
  * **Textured brushes**, still vector: **Texture** lets a fixed paper grain show through the
    paint, **Scatter** throws dabs either side of the stroke. New built-in brushes **Charcoal**
    and **Spatter**.
  * **Variable-width lines are merged drawing**: a line across one, or the Eraser, cuts it, and
    each piece keeps the widths it had there. Pressured Paint Brush lines are raw now.
  * **Erased gradients** keep their gradient in place in every piece.
  * **Erasing inside symbols**: open a symbol or drawing object (double-click) and the Eraser
    erases its lines and fills; on the stage it keeps them and the status bar says how.
  * Fix: the curve fitter could send a handle far off on a tiny, nearly closed stretch.
* **Surviving graphics card failures, and filters in the Motion Editor** (ADR 0092, M3).
  * **The stage keeps drawing when the graphics card fails mid-session**: the CPU takes it over
    at once, the status bar says so, and the graphics card is tried again after 3, 15, 60 and
    300 seconds (sooner when the window is resized). Preferences › Stage says why.
  * **A graphics driver error no longer closes AniCraft** (#255: `Surface::configure` "Failed to
    wait for GPU to come idle"): the error goes to the log, unsaved work is autosaved at once,
    and a surface that fails is reconfigured, then made anew. If the window loses its graphics
    device, AniCraft saves the work, reopens the window a safer way and offers the work back;
    the next three starts try that safer way first (#207).
  * **Filters animate in the Motion Editor**: each filter of a movie clip in a motion tween lists
    its numbers (Blur X/Y, Strength, Angle, Distance, Adjust Color's four) under its name, with
    curves, keys, eases and retiming like the other properties. Changing a filter in Properties
    with the playhead inside the tween keys it; reordering or removing filters takes their keys
    along. Headless: `motion.set_key {"property": "filter.0.blur_x", …}`; files keep the tracks
    under `filter_tracks`, so older builds still open them.

* **Shape armatures, second slice: painted weights and reshaping** (ADR 0090, M7).
  * The **Bind** tool's **Paint Weights** (Properties › Bone) brushes a bone's influence onto
    the points of its shape: **Add**, **Subtract** or **Smooth**, with a size (`[` and `]`)
    and a strength, fading to the brush's rim. The bone's share shows live as a heat map on the
    outline and its points, blue (none) to red (all). Each point's weights always add up to
    100 %, painted points stay as painted when bones are added, and a stroke is one undo step.
  * **Weights as numbers**: Properties › Bone shows a point's share of the bone as a field to
    type in, and every bone the point follows. Click a point or type its number.
  * **Reshaping a shape with bones**: at the rest pose, Subselection moves, adds, deletes and
    converts its points. The bones keep their binding: new points blend their neighbours'
    weights, deleted ones drop theirs, and every pose bends the new outline.
  * Headless: `bone.paint_weights`, `bone.set_weight`; the `path.*` point commands reshape a
    bound shape at rest.
* **Filters, second slice: order, on/off, copy and paste, presets** (ADR 0091, M5).
  * **Reorder filters** in Properties › Filters: drag a filter by its grip, or focus the grip
    and press Alt+Up/Alt+Down, or right-click for Move Up/Down. The order changes the picture
    (filters apply from the top down).
  * **Switch a filter off** with its eye: it keeps its settings and draws nothing, on the
    stage and in every export (SVG, HTML canvas, Lottie, video, images). Enable All and
    Disable All in the **…** menu. Animate files' switched-off filters now come in switched
    off instead of being dropped.
  * **Copy and paste filters** between movie clips and buttons (Copy All Filters, Copy Filter,
    Paste Filters).
  * **Filter presets**: Save as Preset…, apply by name (replaces the filters, undoable),
    rename, delete (asks), and export or import them as a small JSON file. Presets are kept in
    your preferences, for any document.
  * Classic tweens keep tweening filter values when a filter is switched off; tests cover a
    blur and a glow at a tween's midpoint.
  * Headless: `filter.move`, `filter.enable`, `filter.remove`, `filter.copy`,
    `filter.paste`, `filter.preset_list/save/apply/rename/delete/export/import`, and
    `enabled` in `element.set_filters`.
* **Lottie export with real keyframes and eases** (ADR 0089, M4).
  * Tweens become **Lottie keyframes with Lottie's own Bézier eases** instead of a key at every
    frame: No Ease, Classic Ease, Bézier handles, Quad, Cubic, Back and Bounce, and custom
    curves (a key per piece) come across exactly, and the motion is smooth on any screen.
  * Objects that move, turn or scale keep their outline and move as a whole (an animated group
    transform: position, rotation, skew, scale); shape tweens between outlines of one
    structure are shape keys; colours, gradients, strokes, opacity and masks are keyed the
    same way.
  * Every frame still shows exactly what AniCraft shows: each eased span is checked at every
    frame, and what no Lottie ease draws (Elastic, Sine, curved motion guides, tweens inside
    tweening symbols) stays frame by frame and is reported once.
  * Files are much smaller: the demo 46.7 → 10.4 kB, a 240-frame stress movie 14.5 → 1.45 MB
    (and it exports in 360 ms instead of 931 ms).
  * A playback parity test plays the exported file with a Lottie player written from the
    public format description through the CPU oracle at every frame, for the sample scenes, a
    movie of every tween and ease, and the XFL corpus.

* **Plug-ins, second slice: export formats and eases** (ADR 0088, M6).
  * **Export-format plug-ins** appear in **File › Export** below the built-in formats. Their
    **Export** window has the plug-in's options, the frames and the file, then a progress bar
    and **Cancel** while the export runs in the background. The plug-in gets the movie's
    evaluated frames, never the document, and AniCraft writes the file it returns (at most
    64 MB). Replacing a file asks first.
  * **Ease plug-ins** add eases to every ease menu, under **Plug-in eases**. AniCraft samples
    each ease once when the plug-in loads, and a tween keeps the curve, so the movie plays the
    same without the plug-in.
  * Hostile plug-ins stop with a clear message: endless loops, huge or misplaced output, eases
    that give NaN, leave −10..10 or miss 0 and 1 at their ends.
  * Samples: **Plain Text Frames** (an exporter) and **Stepped Eases** (Stepped 2, 4, 8, Smooth
    Steps 4), built and run in CI; the guest SDK gains `exporter!`, `ease!`, `movie()` and
    `frame()`.
  * Headless: `file.export_plugin`, `file.export_formats`, `{"plugin", "ease"}` and
    `{"sampled"}` easing params, plug-in eases in `ease.list`; `anicraft-cli export --format
    <id>` (built-in formats too) and `anicraft-cli formats`.
* **Dockable panels, second slice** (ADR 0087, M8).
  * **The tools move like any panel**: drag the grip at the top of the tools (or use its
    menu) to put them in a slim bar on any side, as a tab in a dock (laid out in as many
    columns as fit), or floating. Older preferences keep them on the left.
  * **Floating windows hold several tabs**: drop a tab on a floating window, or use the panel
    menu's **Stack With**. **Drag a floating window back into a dock** by its grip (or its
    title bar inside the editor), with the same drop targets as a tab; **Dock** puts each
    panel back where it came from.
  * **Docks collapse to icons**: the » button (or the panel menu) shrinks a dock to a strip
    of panel icons, names as tooltips; a click opens the panel over the stage, Esc or a click
    outside closes it. Ctrl+F6 and the Window menu reach panels there.
  * **Manage Workspaces…**: rename and delete your own workspaces (delete asks with a second
    click); built-in ones can be reset but not deleted.
  * **Panels fit narrow docks**: at the narrowest side dock (now 200 pt) form rows put their
    value under the label and fields shrink, so nothing runs off the edge (Properties' "Snap
    to objects", the stage size, the Align buttons and "To stage" did); a test checks every
    panel at that width in English and the pseudo-locale. Long section titles end in "…".
  * Fixed: clicking a tab above or below the stage could start a drag instead of showing it.

* **Animate files: sounds, videos and more archive layouts** (ADR 0086, M4).
  * Frame sounds keep their **effect**: Left or Right Channel, the fades, or a custom envelope.
  * Sounds and videos that don't come across are **named in the report** with the reason
    ("theme.aif: AIFF", "voice.wav: WAV in IMA ADPCM", "intro.flv: FLV, On2 VP6, 4.5 s");
    `file.open` returns them as `named`.
  * A **Screen Video** comes in as a still of its first frame, in the Library and where the
    video was placed; other videos are named with their format and length.
  * A **zipped XFL folder** (one top folder, `__MACOSX` ignored) and a **self-extracting
    archive** renamed to `.fla` open like any `.fla`.
  * The corpus gains `sounds` and `video` packages and six archive layouts.
* **Motion Editor and timeline retiming** (ADR 0083, M2).
  * **Moving keys in time** in the Motion Editor: drag a key sideways. It snaps to frames and
    stops next to its neighbours, and the value and ease go with it. Shift-click picks keys
    across properties, the new **All** lane picks every property's keys on a frame, and with
    the curve focused Left and Right (Shift: ten frames) move the picked keys. One undo step
    per drag.
  * **Stretching tweens**: dragging a span's end stretches a motion tween's property keys in
    proportion, as in Animate (Shift keeps them in place). Classic and shape tween spans
    stretch too.
  * **Moving and copying tween spans**: a click picks a whole motion tween span, and dragging
    it (or a selection of whole tween spans) moves it at its length. **Alt-drag** copies it.
  * **Split Motion** and **Join Motion** in the span's context menu and in Modify ›
    Timeline. Splitting and then joining gives the original tween back.
  * **Dock tabs** never run under a panel's menu button: they shrink with an ellipsis (the
    full name is in the tooltip), and at the narrowest the strip scrolls.
  * Headless: `motion.move_keys`, `timeline.resize_span`, `timeline.move_spans`,
    `motion.split`, `motion.join`.

* **Bones, second slice: springs, joint translation and editing members** (ADR 0084, M7).
  * **Joint translation**: Properties › Bone › X/Y translation lets a joint slide along the
    axes of what the bone starts on, freely or within limits (pixels). Slides are part of each
    pose and tween with it; the Selection tool's IK turns joints first and slides them only to
    reach where turning can't.
  * **Springs**: per-bone Spring (strength) and Damping, 0 to 100. A sprung bone lags behind
    and swings past its pose as the bones it hangs from move, then settles, chaining down a
    tail. Evaluated as a pure function of the motion up to the frame (no stored state, bounded
    replay of at most six seconds), so seeking equals playing bit for bit, and the stage, Test
    Movie and every export show it. Springs: Enable turns an armature's springs off for posing.
  * **Members edited in place**: picking a bone selects the instance it moves; its colour
    effect, blending and filters change on every pose, one undo step, the armature intact.
  * Headless: `bone.set_translation`, `bone.set_spring`, `bone.enable_springs`, `slide_x` /
    `slide_y` on `bone.pose`; `bone.info` reports slides, springs and each bone's swing.
* **Ease presets, custom eases and saved eases** (ADR 0081, M7).
  * One ease menu in the timeline header, Properties › Frame and the Motion Editor: No Ease,
    **Classic Ease** with a strength, and **Quad, Cubic, Quart, Quint, Sine, Back, Circ, Bounce
    and Elastic**, each In, Out and In Out, drawn as curves; then your saved eases.
  * **Custom Ease** window: click the curve to add a point, drag points and handles (one undo
    step per drag), double-click for smooth or corner, right-click to delete, type a point's
    time and value, or use the keyboard (`[` `]`, arrows, `S`, `+`, Delete). Overshoot is
    allowed; time never runs backwards.
  * **Saved eases** live in the document and are offered to every classic tween and Motion
    Editor property; **Copy Ease** / **Paste Ease** carry an ease between tweens.
  * Classic tweens can **ease each property separately** (position, rotation, scale, colour,
    filters), and instance filters now tween.
  * Animate files: custom eases of several segments and per-property eases import exactly.
  * Headless: `ease.info`, `ease.set`, `ease.add_point`, `ease.move_point`, `ease.move_handle`,
    `ease.delete_point`, `ease.convert_point`, `ease.separate`, `ease.save`, `ease.delete`,
    `ease.rename`, `ease.list`, `ease.copy`, `ease.paste`; `timeline.set_easing` takes `group`
    and every ease (`{"saved": name}`, `{"custom": …}`).

* **Camera, second slice: layer depth, attaching layers and colour** (ADR 0082, M7).
  * **Layer depth in perspective**: through the camera, a pinhole with a fixed focal length
    (1,000 px), a deeper layer moves less when the camera pans and grows less when it zooms;
    deeper layers draw behind nearer ones (ties in timeline order). The camera at rest shows
    every layer as drawn, and depth 0 is bit-for-bit what it was. A layer the camera has passed
    isn't drawn.
  * **Depth over time**: key a layer's depth on any frame; it tweens linearly between keys.
  * **Window › Layer Depth**: the layers by depth, nearest first, each with a track to drag
    nearer or farther, its value, a key diamond and Attach.
  * **Attach Layer to Camera**: a camera toggle on each layer's timeline row; an attached layer
    stays where it is on screen while the camera moves (titles, HUDs).
  * **Camera colour effects**: Brightness, Tint and Advanced (no alpha), in Properties and
    `camera.set`, tweened, in every export.
  * **Editing while previewing**: with View › Preview Through Camera the Selection tool picks
    and moves artwork where the movie shows it, mapped back through the camera and the layer's
    depth.
  * Every export (PNG, sequences, GIF, video, SVG, Lottie, HTML canvas), Test Movie and the GPU
    stage see the same picture. Headless: `layer.set_depth {key, frame}`,
    `layer.remove_depth_key`, `layer.set_attached`, `layer.depths`, `element.pick {view:
    camera}`; `camera.info` reports `color_effect`.
  * Changed: depth now also scales under the camera's zoom (it was pan-only); files with a
    depth and a zoomed camera look different.

* **Drawing parity leftovers** (ADR 0080, M1).
  * **PolyStar options**: Shape (**Polygon** or **Star**), **Sides**/**Points** (3 to 32) and
    **Point size** (0 to 1; at 1 a star is the polygon through its tips) in the tool's options.
    It merges or draws objects like the other shape tools.
  * **Paint Selection** and **Paint Inside** brush modes: the paint is clipped exactly to the
    selected fills, or to the fill (or the empty area closed off) where the stroke starts, and
    never covers lines. Paint Selection keeps the selection for the next stroke.
  * **Double-click a drawing object** (or Ctrl+E) to edit it in place, as groups and symbols
    open: inside, its raw shapes merge only with each other. It closes as one drawing object
    again; opening and closing it without an edit changes nothing.
  * **Modify › Transform › Envelope**: corner and tangent handles bend the selected shapes and
    drawing objects through a Bézier patch, one undo step per drag. Like Animate, the bend is
    baked into the shapes, so there is no Delete Envelope.
  * Headless: `shape`, `sides`, `point_size` on `draw.star`; `selection` and `inside` modes on
    `draw.brush`; drawing objects on `symbol.edit`; `modify.envelope`,
    `modify.envelope_move`, `modify.envelope_close`.

* **Asset Warp** (M7, ADR 0079; refs #213).
  * **Added**: the **Asset Warp** tool (**Shift+Q**). Click a shape or a bitmap to pin it (the
    first pin covers it with a warp mesh), drag a pin to bend the artwork around the others,
    live, one undo step per drag; Delete removes the picked pin. Bending is rigid moving least
    squares, so the artwork stays as rigid as it can near the pins.
  * **Added**: pin poses per keyframe, tweened with classic tweens and their easing; a pin added
    later lands on every keyframe of the artwork. Properties › Asset Warp sets the mesh's
    resolution and removes pins or the whole warp (also in Modify › Asset Warp).
  * **Added**: bitmaps bend in the renderer and on the GPU stage (the same prepared image, so
    they match exactly) and in every raster export; SVG writes a bent bitmap as an image; HTML
    and Lottie report it. Warped shapes are bent outlines everywhere.
  * **Added**: commands `warp.add`, `warp.pin_add`, `warp.pin_move`, `warp.pin_remove`,
    `warp.remove` and `warp.info`, for scripts, plug-ins, the CLI and MCP.
* **Swatches panel** (M1, ADR 0078).
  * **Added**: **Window › Swatches**, the document's saved colours and gradients, saved in the
    document (new documents and older files start with a default set). Click a swatch to apply
    it to the selection and the tool colour, to the stroke or the fill, whichever is active
    (the Tools panel's and Colour panel's squares choose, or the panel's own toggle); gradients
    go to the fill. Add the current colour or gradient, Duplicate, Delete, drag to reorder
    (Alt+arrows from the keyboard), names on hover, Clear and Load Default Swatches. Every
    change is one undo step.
  * **Added**: Import and Export Swatches as a small JSON swatch file, and import of GIMP `.gpl`
    palettes. Adobe's `.aco`, `.ase` and `.clr` are proprietary and not read.
  * **Added**: the colour picker shows the document's swatches, and the fill picker its gradient
    swatches.
  * **Added**: commands `swatch.list`, `swatch.add`, `swatch.remove`, `swatch.move`,
    `swatch.duplicate`, `swatch.rename`, `swatch.apply`, `swatch.clear`, `swatch.reset`,
    `swatch.import` and `swatch.export`, for scripts, the CLI and MCP (plug-ins may edit swatches
    but not read or write swatch files).
  * **Fixed**: the timeline's layer footer cut **Delete** to "Del…" at the default window size
    since docking. Its buttons are now icon buttons (New Layer, Delete, New Folder, Up, Down),
    named for screen readers, that fit at any size and in any language.
* **Rulers, grid and guides** (ADR 0076, M1).
  * **View › Rulers** (**Ctrl+Alt+Shift+R**): rulers along the top and left of the stage, in
    pixels from its corner, following zoom and pan and marking the pointer.
  * **Guides**: drag one out of a ruler; drag it with the Selection tool to move it, or back
    onto a ruler to delete it. Each scene keeps its guides in the document. **View › Guides**:
    Show (**Ctrl+;**), Lock (**Ctrl+Alt+;**), Snap to Guides (**Ctrl+Shift+;**), Edit Guides
    (**Ctrl+Alt+Shift+G**: colour, accuracy, and every guide by position, so the keyboard can
    add, move and delete them), Add Guide and Clear Guides.
  * **Grid**: **View › Grid** › Show Grid (**Ctrl+'**), Snap to Grid (**Ctrl+Shift+'**), Edit
    Grid (**Ctrl+Alt+G**: spacing, colour, show over objects, accuracy up to Always snap).
  * **Snap to Pixels** in View › Snapping, next to Snap to Objects, Grid and Guides.
  * One snap engine for every drawing tool, the Selection tool's moves (symbols, text and
    bitmaps now snap by their box's corners and centre) and Free Transform's handles, in a
    fixed order: point, guide, line, grid, pixel.
  * Shown on the stage only, never in Test Movie or exports.
  * Headless: `view.*` commands (`view.guide_add`, `view.grid_set`, `view.guides_clear`, …)
    and `view.aids`.

* **A light theme** (ADR 0077, M8). Fixes #227.
  * **Preferences › Appearance › Theme** offers **Light** beside **Dark (Graphite)** and **High
    contrast**: light grey panels, near-black text, hairline-edged buttons and fields, soft
    shadows, and the timeline's mint, violet, amber and sky blocks in deeper tones made for a light
    background. Applied as you click, no restart.
  * **Follow system** now follows your system's light or dark mode as well as its
    contrast setting: Windows' app mode, macOS' Appearance, the Linux desktop's colour scheme and
    the browser's `prefers-color-scheme`. The window's title bar follows too.
  * `anicraft --theme light` (also `dark`, `high-contrast`) previews a theme for one run.
  * Every palette is checked by the contrast test (WCAG AA text, 3:1 controls and focus).

* **Gradient editor, the Gradient Transform tool and Lock Fill** (M1, ADR 0074; #208, #203).
  * **Added**: gradients in the colour picker. The fill's picker (the Tools panel's Fill square,
    and every Fill swatch in Properties) starts with the fill's type: None, Solid, Linear,
    Radial or Bitmap. A gradient shows a bar of colour stops (click to add, drag to move, drag
    off to remove; arrow keys and Delete on a focused stop), overflow (Extend, Reflect, Repeat),
    Linear RGB and a radial gradient's focal point, above the same swatches, mixer and hex
    field, which then set the picked stop's colour and opacity. A gradient's swatch in
    Properties shows its ramp. One picker, as Animate has one Color panel; the fill's No Colour
    is its type None.
  * **Added**: the **Gradient Transform** tool (**F**): move, turn, stretch and resize a gradient,
    move a radial gradient's focal point, and scale, turn and skew a bitmap fill. Each drag is
    one undo step.
  * **Added**: **Lock Fill** for the Paint Bucket and the Brush. Without it, gradients and bitmaps
    are fitted to each shape, as in Animate; the Eyedropper turns it on for what it picks.
  * **Added**: commands `paint.set_fill`, `paint.transform_fill` and `paint.lock_fill`, for
    scripts, the CLI and MCP.
  * **Improved**: gradients keep their overflow, Linear RGB, focal point and elliptical shape
    from Animate files and SVG drawings, on the GPU stage and in SVG export (HTML canvas draws
    them as near as canvas can). Radial gradients on skewed shapes are now drawn exactly.
* **Dockable panels and workspaces** (M8, ADR 0075, fixes #249).
  * Drag any panel's tab to dock it on any side of the stage (the timeline above the stage, for
    example), stack it with other panels as a tab, or float it in a window of its own (inside
    the editor where a system can't open one). Docks and the lines between panel groups resize,
    groups fold, and every panel has a menu (☰, or right-click its tab) to dock, float or close
    it from the keyboard.
  * **Window** lists every panel; choosing one brings it forward, reopening it where it was.
  * **Window › Workspace**: Essentials (the layout so far), Animator and Designer, your own with
    **Save Workspace…**, and **Reset**. Where everything is is kept in your preferences.
  * New **Colour** (stroke and fill, Swap, Black and White) and **Output** (Test Movie's lines,
    kept after it closes) panels. Ctrl+F6 visits every docked panel in the order they are docked.
* **Groups and Combine Objects** (ADR 0073, M1; issues #206, #229).
  * **Modify › Group** (**Ctrl+G**) and **Ungroup** (**Ctrl+Shift+G**): keep artwork together
    without a Library symbol. Double-click a group to edit it in place (the rest dims, the edit
    bar says `Scene 1 › Group`); groups nest; merged drawing inside a group only cuts and joins
    the shapes in that group. Ungroup puts everything back exactly where it showed. Break Apart
    on a group ungroups it.
  * **Modify › Combine Objects › Union, Intersect, Punch, Crop** on two or more selected shapes,
    with the exact geometry of merge drawing.
  * **Selection tool**: **Alt-drag** (Option-drag) to drag a copy away; **Shift** keeps a move
    horizontal, vertical or at 45°.
  * **Break Apart** on a group ungroups it; its merged drawing merges with the drawing below.
  * Animate files keep their groups (`DOMGroup` used to be flattened).
  * Headless: `modify.group`, `modify.ungroup`, `modify.combine {op}`, `symbol.edit {id}` on a
    group.

* **Fixed: start-up, files and display, from user reports** (M8).
  * Fixed: Flash files that opened in 0.1 no longer opening (#226). One damaged or unreadable
    part of a `.fla` (a bitmap, a sound, a library symbol) no longer stops the whole file from
    opening: the rest opens and the report says what was left out. A file double-clicked or
    opened with **Open With** that can't be opened now says why in the status bar instead of
    quietly showing the sample, and `anicraft-cli info`, `render` and the export commands open
    `.fla` and `.xfl` files too.
  * Fixed: Animate documents opening on a black stage instead of white (#163).
  * Fixed: AniCraft not opening at all on some laptops with two graphics chips, such as the
    Surface Book 2 (#207). If a way of drawing the window fails, AniCraft now tries the next one
    (on Windows: DirectX 12 on the built-in chip, then OpenGL) instead of exiting, and a start that
    crashed inside a graphics driver tries that way last next time. If nothing works, a message
    says so. A start-up log in the settings folder (`Logs/anicraft.log`) records what was tried,
    to attach to a bug report.
  * New: **Preferences › Stage › Window graphics** chooses how the window is drawn (Automatic,
    DirectX 12, Vulkan, Metal or OpenGL), for windows that flicker or flash black (#255).
    `--renderer dx12`, `vulkan` and `metal` now pick that interface; before, they all meant the
    default.
  * Fixed: the selection shading on shapes stopping part way down when zoomed in or on a big
    shape (#204). The dot pattern now covers the whole shape and its outline at any zoom, and
    costs the same however much of the screen it covers.
  * The web version's download is now built by `packaging/web/package.sh` and checked in CI; the
    README no longer suggests releases carry it yet (#210).
* **Drawing tools and colour fixes from user reports** (M1).
  * **Fixed**: the Fill and Stroke colour squares in the Tools panel did nothing when clicked.
    They open the colour picker now, with No Colour, and recolour selected shapes (#246).
  * **Fixed**: the colour picker had no hex field. Every colour swatch's picker shows the colour
    as `#rrggbb` and takes one you type (#201).
  * **Fixed**: the colour picker had no web-safe palette. It opens on Animate's 216 web-safe
    swatches, with greys and primaries beside them and the colours you mix or type in a row
    below; **Mixer** has the full picker (#248).
  * **Fixed**: the Pencil's Properties showed a Fill swatch, though the Pencil only draws lines.
    The Pencil and the Line tool show only the stroke now (#252).
  * **Fixed**: a squiggle drawn with Object Drawing on was trapped in its object. **Modify ›
    Break Apart** (Ctrl+B) now turns a drawing object into merged drawing you can edit (#253).
  * **Fixed**: the Width tool didn't thicken a line when you dragged on it, the pointer didn't
    change, and the marker was a tiny dark box. A drag on the line widens it there, the pointer
    is a crosshair (an add pointer over a line), and the marker is a white box with handles
    (#250).
  * **Fixed**: every new line segment came with a scale gizmo whose handles couldn't be dragged,
    and a box appeared after every brush or pencil stroke. As in Animate, what you draw isn't
    left selected, and the Selection tool's box no longer shows handles that do nothing (#205,
    #243).
  * **Fixed**: Ctrl-dragging a shape's edge made a smooth curve. It adds a corner point where you
    pressed, with straight sides on a straight edge (#200).
* **Filters, Subtract and Invert in HTML canvas export** (ADR 0072, M6). Exported web pages now
  show every filter (Drop Shadow, Blur, Glow, Bevel, Gradient Glow, Gradient Bevel and Adjust
  Color, with inner, knockout, hide object and Inner/Outer/Full) and the Subtract and Invert blend
  modes as AniCraft draws them, in every browser: the page runs a port of AniCraft's own filters
  over the symbol's pixels instead of the browser's effects, and shadows and glows reach onto the
  stage from symbols beside it. A filtered symbol that doesn't change is filtered once. Tested
  against AniCraft's renderer pixel by pixel (35 filter set-ups at three view scales, within
  1/1000) and checked in a browser. At 1080p the demo's filtered symbols cost 3.4 ms a frame while
  they change; one covering the whole frame 50 to 150 ms. The export report no longer lists them.
* **Timeline, bones, menus and stage fixes from user reports** (M1).
  * **Fixed**: F5 with no frames selected only extended the active layer. It now extends every
    layer that has frames at or after the playhead, as in Animate, and leaves the layers that end
    before it alone (#242).
  * **Fixed**: after F5, F6 or F7 you had to select the next frame by hand. F5 now moves onto the
    frame it adds, and F6 or F7 on a keyframe makes the new keyframe on the next frame and moves
    there, so draw, F6, draw keeps going (#254). F7 on a keyframe no longer clears its drawing.
  * **Fixed**: the timeline's Frame, Keyframe and Blank buttons took a lot of room. They are icons
    now (a frame, a filled dot and a hollow dot, each with a plus), named in their tooltips (#240).
  * **Fixed**: bone chains looked broken and jumped while posing. A bone started anywhere on an
    instance now starts at the end of the bone before it, so the chain stays joined, and dragging
    a bone along its length moves it from where you grabbed it instead of snapping its end to the
    pointer (#239).
  * **Fixed**: on macOS there were no menus (no File, no Save). The title bar covered the menu
    row; it is see-through now, as designed (#247).
  * **Fixed**: you couldn't draw outside the stage; anything past its edge was hidden. The
    pasteboard now shows your artwork, as in Animate, and **Clip content outside the stage**
    (beside the zoom menu, and in the View menu) hides it again when you want (#245, #251).
* **Soft masks and text on a path** (ADR 0070, M4).
  * **Soft masks**: Layer Properties › **Mask type** on a mask layer: *Shape* (as in Animate),
    *Alpha* (the mask's opacity reveals: a gradient to transparent fades the artwork out) or
    *Luminance* (the mask's brightness reveals: white shows, black hides). On the stage, on the
    GPU stage, in Test Movie and in every export: SVG writes a `mask`, Lottie a track matte, the
    HTML canvas composites it. `layer.set_mask` does it headless.
  * **Text on a path**: Properties › Path › **Attach to Path**, then click a shape: static text
    follows its outline (a copy of it; the shape stays). Move it along with **Offset**, put it on
    the other side with **Flip**, and **Release** it back to lines of text. The alignment says
    whether the text starts, is centred or ends at the offset. Editing the words, the font or
    the size keeps it on its path. Also Modify › Text › Attach Text to Path.
  * **SVG import**: soft masks come in as soft mask layers (luminance, or alpha with
    `mask-type: alpha`) instead of being drawn unmasked; `textPath` comes in as text on a path;
    per-character `x`, `y`, `dx`, `dy` and `rotate` are kept where they are simple.
* **Bones inside shapes** (ADR 0071, M7).
  * The **Bone** tool now also draws bones inside a shape, so the shape itself bends like a tail
    or a tentacle. Its points follow the nearest bones, and the bend stays smooth through the
    joints. Lines keep their width, and the shape as drawn comes back exactly at rest.
  * Pose by dragging bones with the Selection tool. Poses key per frame and tween with easing,
    as symbol armatures do, and every export, Test Movie and the stage show the bend.
  * The new **Bind** tool (**Shift+M**) shows which points follow which bone, and changes it by
    click, Shift-click, Ctrl-click or a box. **Properties › Bone** counts the bone's points and
    has **Rebind All**.
  * Headless: `bone.add_in_shape`, `bone.bind`, and `bone.info` with `points`.
* **CI on macOS and Windows** (ADR 0067, M8). Every pull request that changes code now builds,
  tests and lints the workspace on macOS (arm64) and Windows (x64) runners as well as Linux, so
  macOS-only and Windows-only code is checked before it merges. Documentation-only changes skip
  them, and a newer push cancels the older run. Their first run
  found one macOS-only failure: the screen-reader translation tests treated the macOS app
  menu's title, the product name, as untranslated.
* **The user guide** (ADR 0069, M8).
  * **Help › User Guide** opens AniCraft's guide in your browser. It comes with the app, so it
    works offline; the web editor serves it beside the editor. It is also in the command palette.
  * Eighteen chapters written for artists, from getting started, drawing, symbols, the timeline and
    tweens to masks, the camera and bones, text, images and sound, interactivity, exporting and
    Publish, opening Animate files, preferences and accessibility, plug-ins, working headless, and
    troubleshooting, plus **Coming from Animate**, which maps Animate's panels, tools and shortcuts
    to AniCraft's.
  * A **command reference** and a **shortcut reference** (with the macOS keys beside the others),
    generated from AniCraft itself, so they always match the version you have.
  * `anicraft-cli guide --out <folder>` writes the guide as HTML pages.
  * On macOS, the fixed keys that hold a key while dragging ("Space+Drag") keep that key in their
    label.
* **Brush library, pressure curves and the Paint Brush** (ADR 0068, M7).
  * **Window › Brush Library**: seven built-in brushes, each with a stroke preview drawn by the
    renderer: Pencil, Ink Pen, Flat Calligraphy, Round Taper, Marker, Chalk (a ragged edge that
    is the same every time) and Dotted. They are all made of parameters, with no bitmaps. A click
    sets the brush in hand.
  * **Your own brushes**: Save Brush keeps the brush in hand under a name, in your preferences.
    Right-click to rename or delete one (deleting asks first). Import… and Export… move a brush
    set between computers as a small JSON file.
  * **Pressure curves**: an editor in Properties maps pen pressure to the size and, optionally,
    to the stroke's opacity. It has Linear, Soft and Firm presets, or your own points.
  * **Shaping**: tapers at the start and end, dab spacing and a rough edge, in Properties.
  * **Velocity**: without a pen, drawing faster draws thinner (off by default).
  * **Paint Brush (Y)**: draws a line in the stroke colour whose width follows the pressure and
    tapers, as a width profile you can reshape with the Width tool.
  * Headless: `brush.preset_list`, `brush.preset_save`, `brush.preset_rename`,
    `brush.preset_delete`, `brush.preset_export`, `brush.preset_import`; `preset`, `curve`,
    `pressure_size`, `pressure_opacity`, `taper_start`, `taper_end`, `spacing`, `jitter` and
    `as_stroke` on `draw.brush`.
  * Pen tilt isn't read yet: egui doesn't report it.

* **Dynamic and input text fields** (ADR 0066, M5).
  * **Properties › Text type**: Static, Dynamic or Input text, as in Animate. Dynamic and input
    fields have an **instance name**, a **line type** (single line, multiline, multiline no wrap,
    password), a fixed **box**, **Show border**, **Selectable** and **Max characters**.
  * **Scripts** set and read fields: `score_txt.text = "Score: " + n`, `appendText`, `.length`.
  * **Test Movie**: click an input field and type. Caret, selection with Shift and the pointer,
    Backspace, Delete, the arrows, Home, End, Enter in multiline fields, Tab to the next field,
    Select All, Copy, paste and input methods. Screen readers find fields as text inputs.
  * **HTML canvas export**: input fields are real text inputs over the movie (input methods, the
    on-screen keyboard and the clipboard work), and text that scripts set is drawn in the
    browser. Authored text is drawn exactly as in AniCraft.
  * **Animate files**: dynamic and input fields come across as fields, with their names, boxes,
    borders and line types (they used to become static text).
  * Every other export and the stage draw fields with their authored text, box and border.
  * `text.field`, `text.create {type}` and `control.test_movie` `text` and `select_all` events
    for agents and the CLI.
* **Templates, SVG into the Library, and drops on the timeline** (ADR 0065, M8).
  * **File › New from Template** and the start screen's new **Templates** row: Leaderboard banner
    728 × 90, Rectangle banner 300 × 250, Social square 1080 × 1080 at 30 fps, Storyboard 16:9 (six
    labelled panels), Character turnaround and a Lip-sync mouth chart. Each has named layers and
    guides on a locked guide layer (they show while drawing and never export). They open as new,
    untitled documents with a drawing layer active.
  * **File › Save as Template** keeps the open document, with a picture, under a name and a
    category in your settings folder. It shows under "My templates" on the start screen, with
    Delete. Replacing or deleting a template asks first.
  * **SVG into the Library**: dropping an SVG on the Library, or File › Import › Import to Library,
    makes one graphic symbol named after the file, in the folder under the pointer.
  * **Drops on the timeline**: a sound dropped on a layer's frame goes onto that keyframe. An image
    or SVG goes onto that layer at that frame, in a new keyframe if needed. Either way it is one undo
    step, and a highlight shows the cell. Locked layers, folders and the camera say why they won't
    take it.
  * The timeline's layer footer keeps its Move Down button in every language.
  * Headless: `file.new_from_template`, `file.templates`, `file.save_as_template`,
    `file.delete_template`, and `file.drop` with `to: "timeline"`.
  * Exact drop positions from the desktop still wait for winit 0.31 (eframe 0.37 is still on 0.30).
* **Accessibility, second pass** (ADR 0064, M8).
  * **Select on the stage from the keyboard.** With the stage focused (Ctrl+F6), Tab goes to
    its elements, and a ring shows the focused one on the artwork.
    * Tab, Shift+Tab and the arrows move between elements.
    * Enter or Space selects one; Shift+Enter or Shift+Space adds it to the selection or
      takes it out.
    * Esc goes back to the stage.
  * **Screen readers hear what is on the stage.** While the stage has focus, its elements are
    a list ("Rectangle", "Text: Hello", "ball · Graphic: Ball"), each with its layer, place,
    size, on-screen bounds and whether it is selected.
  * **The active layer's frames are a list too.** Each item reads "Frames 1–24: keyframe ·
    motion tween · label “walk”", and activating one moves the playhead there.
  * **The timeline from the keyboard.** On the focused timeline, the arrows move the playhead
    and the active layer, and each move is announced.
  * **The menu bar from the keyboard** on Windows and Linux.
    * Press and let go of Alt, or press F10. Then the arrows, Enter and Esc work as in other
      applications.
    * Alt+F, Alt+E and the rest open a menu directly. While Alt is held, each title shows its
      letter underlined.
  * **Follow system** is the new default theme. AniCraft switches to high contrast while
    Windows uses a contrast theme, macOS has Increase Contrast on, the Linux desktop asks for
    high contrast, or the browser prefers more contrast. Choosing Graphite or High contrast
    keeps that palette.
  * Headless: `element.select` takes `toggle`.

* **Test Movie in its own window, and opening documents on macOS** (ADR 0062, M8).
  * **Control › Test Movie** (Ctrl+Enter) now opens in a **window of its own** on the desktop,
    as in Animate. It is sized to the stage at 100 % (smaller if that wouldn't fit the
    screen), titled with the document's name, and opens where it was last. It takes the
    keyboard when it opens. **Esc** or **Ctrl+W (⌘W)** closes it, Ctrl+Enter restarts it in
    place, and the editor's Ctrl and Alt shortcuts still work from it.
  * In the web build, and wherever the system can't open another window, it floats inside the
    editor as before and says why. **Preferences › Test Movie** keeps it inside the editor if
    you prefer. On Wayland the desktop places the window, so it can't come back where it was
    (Preferences says so).
  * **macOS:** double-clicking a `.anicraft`, `.fla` or `.xfl` in Finder, dropping it on the
    Dock icon, or choosing Open With › AniCraft opens it, whether AniCraft is running or
    not. If there are unsaved changes it asks first, and the Dock's Quit asks to save too.
    This uses the small `fmv-macos-events` crate (MIT OR Apache-2.0), so AniCraft's own code
    stays free of `unsafe`. Still to be checked on a Mac (the list is in ADR 0062).
  * Windows and Linux already open a double-clicked document from the command line; a test
    now covers it.

* **Timeline polish** (ADR 0061, M1).
  * A **per-layer onion skin toggle** in each layer row (Alt-click: this layer only, again:
    every layer). Layers left out show only their playhead frame; Edit Multiple Frames still
    edits them.
  * **View as Outlines** draws a layer's artwork as hairlines in its colour **on the stage
    only**. Exports, Test Movie and the player draw it as it is (before, an outlined layer
    exported as outlines). The **colour chip** on the row's edge opens the layer colour.
  * **Onion skin inside a symbol edited in place** now also shows the parent timeline's frames
    around it, dimmed.
  * **Layer Height** 100 / 200 / 300 % (right-click menu), **Layer Properties** (double-click a
    layer's icon, Properties… or Modify › Timeline), and a **Frame View** menu with frame widths
    Tiny to Large and **Short** rows. Frame zoom and Frame View sit at the right end of the
    timeline's bottom bar, as in Animate, so the header fits at the default window size again
    (the tween-kind menu was cut off).
  * Headless: `layer.set_onion`, `layer.set_color`, `layer.set_height`, `layer.set_properties`,
    `layer.properties`. Saved in the document with defaults left out, so older files open as
    before. XFL import reads a layer's height.
* **Animated PNG and animated WebP export** (ADR 0063, M4).
  * **File › Export › Export Animated PNG…** and **Export Animated WebP…** make full-colour
    animations with real transparency, for the web and chat apps, where a GIF has 256 colours
    and hard edges. WebP is lossless. Both are transparent by default; turn on the stage colour
    as background if you want it. Loop forever, play once, or play a set number of times.
  * Every frame is exactly what AniCraft renders. Frames that repeat the one before are stored
    once and shown longer, and each later frame stores only the rectangle that changed, so
    holds and small motions cost little.
  * Timing is exact: APNG delays are fractions of the frame rate (29.97 fps stays 29.97), and
    WebP's milliseconds never drift.
  * Both are in **Publish Settings** (Animated PNG, Animated WebP) with frames, scale, loop and
    background; in a browser they download. Headless: `file.export_apng`, `file.export_webp`
    and `anicraft-cli apng` / `webp`.
  * On the sample (48 frames, 1280 × 720) the APNG is 2.0 MB and the WebP 1.8 MB, against the
    GIF's 1.4 MB, which has only 256 colours; both take less time to make than the GIF.

* **Publish Settings and Publish** (ADR 0060, M8).
  * **File › Publish Settings** (Ctrl+Shift+F12) is a window that stays open while you work.
    It lists every format AniCraft exports (HTML canvas, animated GIF, video, Lottie, sprite
    sheet, PNG sequence, PNG, SVG, audio), each with a checkbox. The selected format shows
    its output name and the same options its File › Export command has. The settings are
    saved **in the document** and every change can be undone. Older files open with the HTML
    page on.
  * Output names are relative to the document's folder, and `{name}` stands for the
    document's name (`web/{name}.html`). Each name is checked as you type and the full path
    is shown below it. A name can't point outside the document's folder, and two formats
    can't write the same file.
  * **File › Publish** (Shift+F12) writes every format that is on, in the background. A
    window shows each format's progress and has a Cancel button. A single report then lists
    what each format wrote, skipped (video in a browser, audio with no sounds), left out
    (Lottie's and the HTML page's notes) or why it failed. One failing format doesn't stop
    the others.
  * Publishing over files that are already there asks once. After that, the files this
    session published are replaced without asking.
  * **Presets**: save the settings under a name, apply them to any document, or delete them.
    Presets are kept in your preferences.
  * In a browser, the files go to your downloads, as one ZIP when there are several.
  * Headless: `publish.settings_get`, `publish.settings_set` and `file.publish`, which returns
    the report. Publishing the sample in six formats takes 0.64 s.
* **Files from the desktop, recent files and a start screen** (ADR 0059, M8).
  * **Drop files onto the window**: `.anicraft`, `.fla` and `.xfl` open (asking first over
    unsaved work); SVG drawings, PNG and JPEG images and WAV, Ogg and MP3 sounds dropped on the
    **stage** go onto the active layer at the playhead, centred where they were dropped, and
    dropped on the **Library** go into the folder under the pointer. One undo step per drop.
    A highlight shows where they will land; anything AniCraft can't take gets one clear
    status line. In the web editor too.
  * **File › Open Recent**: the last 10 documents opened or saved, with pinned favourites on
    top, missing files greyed out with Remove, and Clear Recent Files. Kept in the
    preferences (browser storage on the web).
  * **Start screen** when AniCraft starts without a document: New with HD, Full HD, square
    and vertical presets or a custom size and frame rate, Open, the sample animation, and the
    recent files with a picture of their first frame (captured on save). Esc goes back to the
    document; File › Start Screen brings it back; it can be switched off.
  * New commands for the CLI and MCP: `file.drop`, `file.open_recent`, `file.recent_list`,
    `prefs.recent_pin`, `prefs.recent_remove`, `prefs.recent_clear`; `file.import` takes
    `cx`/`cy` and `layer: "active"`.

* **Buttons, complete: sounds on button frames and hit-area editing** (ADR 0057, M5).
  * A sound on a button's **Over** or **Down** frame plays when the pointer goes over or
    presses the button, in Test Movie and in the HTML canvas page (Web Audio). As the SWF format
    keeps them, the Up frame's plays on leaving and the Hit frame's on letting go over it. A
    stream on a button frame plays as an event. Buttons stay out of the soundtrack: Export Audio
    and video are unchanged.
  * Editing a button in place, the timeline names its four frames **Up, Over, Down, Hit** (and
    widens them to fit while the button is open), and the stage draws the **Hit area**
    translucent over the other states.
  * Test Movie has a **Show hit areas** checkbox.
  * XFL and `.fla` import bring sounds whose file is in the package (WAV, Ogg Vorbis, MP3), with
    the sounds on frames that use them, buttons' states included; sounds kept only in Animate's
    own format are reported.
  * Headless: `control.test_movie` lists the sounds it started.
  * 9-slice guides switched off are now kept, and come back where they were when switched on.
* **Find and Replace, and the Movie Explorer** (ADR 0058, M8).
  * **Edit › Find and Replace** (Ctrl+F) is a window that stays open while you work. It finds
    text in text fields, frame labels, layer names, instance names and frame scripts, with
    match case, whole word and regular expressions. It also finds fonts, colours (fills,
    gradient stops, strokes, text), symbols, sounds and bitmaps. It searches this scene and
    the symbols in it, or the whole document. Results show as you type.
  * Click a result, or press **Find Next** (F3) or Find Previous (Shift+F3), to go there: the
    scene, the frame and the item selected. A symbol opens in place through the instances
    that lead to it.
  * **Replace** replaces the current result and goes on to the next. **Replace All** is one
    undo step and asks first above 100 places. Replaced text is laid out again, colours keep
    their transparency, and a symbol is never put inside itself.
  * **Window › Movie Explorer** (Alt+F3) is a tab next to the Library. It shows scenes ›
    layers › keyframes › instances, text, sounds, bitmaps and scripts, each instance opening
    into its symbol, plus the Library's symbol definitions. A Show menu filters it by kind
    and a search keeps matching rows. Double-click a row to go there.
  * Both lists draw only the rows in view, so movies with 100,000 rows stay smooth.
  * Headless: `find.search`, `find.replace`, `find.goto` and `explorer.tree` (paged).
    Patterns use a linear-time engine with size limits.
* **Colour effects, complete** (ADR 0056, M2).
  * **Properties › Colour effect**: Animate's Style menu (None, Brightness, Tint, Advanced,
    Alpha) with each style's controls: brightness −100..100 %, tint colour and amount,
    Advanced's multiplier and offset for red, green, blue and alpha. Every row says "mixed"
    when the selection differs, and a change sets only that value on all of them. Switching
    style keeps the look where it can (Advanced starts as exactly the effect before).
  * One exact colour transform behind every style: nested effects compose exactly (a
    brightness around a tint shows both), and the CPU renderer, the GPU stage (bitmaps
    included, pixel-identical), SVG (`feColorMatrix` on bitmaps), HTML canvas (bitmaps
    recoloured, no longer reported) and Lottie (baked into the colours) draw the same.
  * Classic tweens interpolate within a style (a brightness tween passes through 0) and across
    styles in the Advanced space, as Animate does.
  * Motion tweens key **Brightness**, **Tint** colour (red, green, blue) beside its amount, and
    the eight **Advanced** values; the Motion Editor lists the styles in use and adds others
    with **Add Colour Effect**. A tween has one colour effect style, as in Animate.
  * XFL/FLA import brings every `Color` style across (Advanced no longer keeps only its
    alpha); a new `colour` corpus package with goldens.
  * `element.set_color_effect` for the CLI, MCP and plug-ins; `element.set_alpha` now keeps
    the rest of the effect. Older files open unchanged, and None, Alpha and Tint effects are
    still written exactly as before.

* **9-slice scaling for symbols** (ADR 0055, M2).
  * **Enable guides for 9-slice scaling** on a symbol, in the Library's item properties or in
    Properties. A scaled instance then keeps its corners unscaled, stretches its edges one way
    and its centre both ways. Rounded buttons and panels resize without distorting, strokes
    keep their width, and rotation and skew apply after. Nested symbols, text and bitmaps
    inside scale normally, as in Animate. When there isn't room for the corners, they shrink
    together in proportion.
  * While the symbol is open for editing, its four guides are **dashed lines across the
    stage**. Drag them with the Selection tool (one undo step per drag), or type their
    positions in Properties.
  * Every export draws it from the same frames. SVG and Lottie get baked outlines. HTML canvas
    export scales such instances as a whole for now and says so in its report.
  * XFL and `.fla` import read `scaleGridLeft/Right/Top/Bottom`. Headless:
    `symbol.set_scale_grid {symbol?, on?, left?, right?, top?, bottom?}`.
* **Frame scripts in ActionScript 3.0 run small logic** (ADR 0052, M6).
  * Typed variables (`var score:int = 0;` as Number, int, uint, Boolean, String or untyped),
    kept per timeline instance across its frame scripts as Animate timelines keep them;
    expressions (arithmetic, comparison, logic, joining text, `Math.min/max/abs/floor/ceil/
    round/random`, casts); `if`/`else`, `for`, `while` and `do` loops; functions with
    parameters and results, callable from any frame of the same timeline.
  * Scripts read properties of instances and timelines (`x`, `y`, `alpha`, `visible`,
    `rotation`, `scaleX/Y`, `currentFrame`, `totalFrames`, `currentLabel`, `mouseX/Y`, `name`),
    remove listeners, and listen for `Event.ENTER_FRAME` and for keys on the stage
    (`KeyboardEvent.KEY_DOWN`/`KEY_UP`, `e.keyCode`); `e.target` and `e.currentTarget` work.
  * Test Movie sends your keys to the movie (it says so in its bar); `Math.random()` is
    seeded, so a headless `control.test_movie` with the same `seed` and events always plays the
    same; key events and `seed` there too.
  * An endless loop or an error stops only its script, with a line in Output, and the movie
    plays on. A script that uses a name no frame of its timeline declares doesn't run, and the
    Actions panel shows the name in place.
  * The HTML canvas export runs the same scripts, keys included, checked against Test Movie
    step by step.

* **Repeating bitmap fills on the GL backend** (M3): the GPU stage wrapped a repeating
  bitmap with a signed remainder, which GLSL leaves undefined for negative values, so on
  OpenGL (llvmpipe in the FreeBSD VM) the texels at the bitmap's left and top edges came out
  wrong. It now wraps without one, and a test keeps every shader free of signed remainders.
* **Library and Properties polish** (ADR 0053, M2).
  * **Drag Library items onto the stage**: symbols and bitmaps land at the pointer on the
    active layer at the playhead, a sound goes onto that layer's keyframe; drag several at once.
    One undo step, and it works inside a symbol open for editing. The stage shows where they
    land and on which layer.
  * **Place on Stage** (the Library's button, right-click, or **Enter** in the list) puts the
    selected items at the centre of the view.
  * **Swap Bitmap** in Properties › Bitmap: a placed bitmap keeps its position and transform
    and takes the new bitmap's size; a shape painted with a bitmap fill keeps its outline.
  * **Convert to Symbol** (F8) asks for a name, a type and a **Library folder**, and offers the
    folder and type you used last.
  * **"mixed" on every Properties row** when several elements differ: Symbol, Type, Filters,
    Blending, Looping, First frame, Bitmap and Width now join Scale, Rotation, Alpha, Fill,
    Stroke and Style. A change sets them all; Type sets the type of every selected instance's
    symbol.
  * Headless: `library.place {items: [..], x, y}` (and `{sound}`), `element.swap_bitmap`,
    `kind` and `folder` on `modify.convert_to_symbol`; `symbol.set_kind` without `symbol` sets
    every selected instance's symbol.
* **`.fla` files open reliably, and hostile ones safely** (ADR 0054, M4).
  * The `.fla` reader takes the layouts zip tools write: folder entries, Windows `\`
    separators, CP437 and UTF-8 names (and Info-ZIP Unicode names), data descriptors and
    ZIP64. Each entry's size and checksum are checked.
  * Damaged or hostile archives fail with a sentence that names the problem: entries sharing
    bytes, sizes or checksums that lie, compression bombs (a 1024 : 1 ratio cap, 256 MB per
    entry, 1 GiB in all), paths with `..`, absolute or drive paths, duplicate names, more than
    32 nested folders, a central directory cut short. Nothing is ever extracted to disk.
  * A renamed `.fla` opens (it is recognised by its contents), and a `.fla` saved by Flash CS4
    or earlier says to open it in Animate and save it again.
  * Every corpus package, packed nine ways, imports identically to its folder and renders the
    same golden frames; a fuzz throws 9,664 hostile archives at the reader. A 54.6 MB `.fla`
    imports in 311–328 ms (checksums by slicing by 8: reading every entry 53 ms, was 130 ms).

* **Edit Multiple Frames, complete; onion skin inside symbols** (ADR 0051, M1).
  * With Edit Multiple Frames on, **Cut, Copy, Paste, Paste in Place and Clear** act on the
    artwork selected on every keyframe between the markers. Paste in Place puts artwork copied
    from several keyframes back keyframe by keyframe, and artwork copied on one frame onto every
    keyframe; Paste puts it on the current frame.
  * **Free Transform** shows one box around the selection on every keyframe and scales, rotates
    and moves it all about one pivot, one undo step per drag. **Align** (To Stage too),
    **Rotate 90°** and **Flip** work across keyframes, and so do the arrow keys.
  * Merge-drawing shapes moved, transformed or pasted there **merge again** on their own
    keyframe, so drawings stay connected.
  * **Onion skin and Edit Multiple Frames work inside a symbol** edited in place, on the
    symbol's own timeline.
  * Headless: `frames.transform`, `frames.align`, `frames.delete`, `frames.copy`, `frames.cut`,
    `frames.paste`, `frames.merge`.

* **Library management** (ADR 0050, M2).
  * **Folders**: New Folder (the folder icon under the list, or right-click), nested as deep as
    you like (32 levels). Drag items and folders onto a folder to move them in, onto an item to
    join its folder, or below the list for the top level; right-click › Move to does the same.
    Deleting a folder that holds items asks first, and its items go with it.
  * **Rename in place** with F2 or a double-click on the name; Enter keeps it, Esc cancels.
    Names are unique within a folder (case aside), as in Animate. Convert to Symbol picks the next
    free “Symbol n”.
  * **Duplicate Symbol** (right-click): “Ball copy” in the same folder, ready to rename.
  * **Swap Symbol** in Properties › Symbol: pick another symbol for the selected instances.
    Position, colour effect, blending, filters, looping and instance name stay.
  * A **use count** for every item, **Select Unused Items** and **Delete Unused Items…** (in
    More). Unused means nothing in any scene reaches it, so one pass clears a whole unused
    branch; symbols with a linkage class count as used. Deleting an item the movie uses asks,
    and its instances go with it.
  * **Sort** by name, type, use count or date added, ascending or descending, and **search**
    by name; folders that hold a match open.
  * A **preview** of the current item (a symbol's first frame, the bitmap, or a sound's
    waveform with a play button) and its **properties**: a symbol's type and linkage class, a
    bitmap's **Allow Smoothing**. Smoothing off keeps hard pixel edges on the stage, in
    renders, in SVG and in the HTML page.
  * Animate files keep their library folders and Allow Smoothing.
  * Headless: `library.items`, `library.new_folder`, `library.rename`, `library.move`,
    `library.duplicate`, `library.delete`, `library.unused`, `library.delete_unused`,
    `library.set_smoothing`, `element.swap_symbol`.
* **The GPU stage sorts heavy frames into tiles on the graphics card, and outlines are cheap**
  (ADR 0048, M3).
  * Frames with many shapes are binned on the GPU (count, prefix sum, scatter and tile-list
    compute passes) instead of on the CPU: the CPU only lays out the shapes' points, and every
    buffer is sized up front, so nothing is read back. On Vulkan, a 10,000-shape 4K frame
    drawn as one texture takes about 5 ms instead of 22, a 50,000-shape one about 23 ms
    instead of 122, and the 50,000-shape 4K stage about 37 ms instead of 75. Frames with few
    shapes, shapes inside masks or faded symbols, and Direct3D 12 (where the passes cost more
    per stage tile) are still binned on the CPU, which stays the reference
    (`ANICRAFT_GPU_BINNING=cpu|gpu|auto` to compare).
  * **Outline mode** (an outlined layer, and onion skin's Outlines) draws true one-pixel
    hairlines, one edge per segment where the old half-pixel strokes had four and a disc at
    every bend, in the CPU renderer and on the GPU alike. On a 2,000-shape scene with ±5 onion
    frames, outlines are now as fast as tinted onion frames: 10 ms on the GPU stage at 1080p
    (was 73) and 17 ms on the CPU stage (was 34–39). Lines look the same, with smoother joins.
  * Parity with the CPU renderer is unchanged (at most 1/255 on every test scene), and a test
    checks that the GPU's tile lists are the CPU's, entry by entry and pixel by pixel.
* **Raw points, snapping while drawing, and symbols edited in place** (ADR 0045, issue #42, M1).
  * **Add a point** on a merged drawing's line or fill edge with the Pen's Alt-click or a
    Subselection double-click: every shape on that edge gets it, and the curve keeps its shape.
  * **Delete points** with Delete (or the right-click menu): the shapes that share each point are
    joined across it, so a fill and its outline stay together; deleting a line's last points
    removes it. A point where three or more lines meet is kept, and the status bar says so.
  * **Make Smooth / Make Corner** on raw points. Dragging a handle of a smooth point keeps the
    other handle in line (on drawing objects too); **Alt** moves it alone.
  * The **Line, Rectangle, Oval, PolyStar and Pen** tools snap their points to points, lines and
    fill edges within 10 screen pixels, with a ring where they will snap. **Snap to Objects** is
    now Ctrl+Shift+/, as in Animate.
  * **Double-click a symbol instance** (or press Ctrl+E, or double-click the symbol in the
    Library) to edit it in place: the rest of the stage dims, the timeline shows the symbol's
    layers, and merge drawing, the Selection and Subselection tools and every other tool work
    inside it as on the stage. The edit bar shows `Scene 1 › Symbol`; click the scene, press
    Ctrl+E or double-click empty stage to go back. Undo returns to the symbol where a change was
    made. Rotated instances open upright.
  * Headless: `raw.add_point`, `raw.delete_points`, `raw.convert_points`, `draw.snap`, `smooth`
    on `raw.move_handle` and `path.move_points`, `symbol.edit`, `symbol.exit`; `doc.info` lists
    the open symbols.
* **Motion path points pinned to frames** (ADR 0049, M2). As in Animate, a motion tween's
  position keyframes are now points on its path: move the object at a frame and the path gets a
  point there that the object passes exactly on that frame, whatever else you do to the path.
  * Moving the object between the ends adds a pinned point where you put it; after the last
    position keyframe the path carries on to the new place. The eases on X and Y time the
    object between pinned points as they did between the ends.
  * Pinned points are diamonds with their frame number on the stage, and Selection can drag
    them. With Subselection, right-click any point to **Pin to Frame** (the playhead's frame)
    or **Unpin**. Properties › Frame has **Pin Here** / **Unpin**, and F6 inside a path tween
    pins where the object is.
  * The Motion Editor draws a pinned frame's X and Y keys in blue; dragging one moves its
    point. The timeline marks pinned frames with a larger diamond.
  * Adding and deleting points keeps the pins on their points; deleting a pinned point, or
    unpinning it, removes its frame's X and Y keys and the motion flows as before.
  * Older files open and play exactly as they did (only the ends are pinned).
  * Headless: new `motion.pin_point` and `motion.unpin_point`; `motion.info` and the path
    commands report `pins`.

* **Stroke caps, joins, miter limit, and dashed and dotted lines** (ADR 0046, M7). Properties ›
  Stroke has Animate's rows: **Style** (Solid, Dashed with a dash and gap editor, Dotted with
  dot spacing), **Cap** (None, Round, Square), **Join** (Miter, Round, Bevel) and **Miter**
  (the limit past which corners are bevelled). The drawing tools' options set them for new
  strokes, the Ink Bottle gives them and the Eyedropper picks them.
  * Drawn exactly by the CPU renderer and the GPU stage: butt and square caps, miter joins with
    their limit, dashes by arc length along curves (restarting on each subpath, an offset into
    the pattern), round dots one width across, and dashes that keep a width profile's widths.
    Patterns finer than a pixel draw solid and lighter. No slower than round strokes.
  * SVG, HTML canvas and Lottie export write caps, joins, miter limit and dashes; SVG import
    reads `stroke-linecap`, `stroke-linejoin`, `stroke-miterlimit`, `stroke-dasharray` and
    `stroke-dashoffset`; Animate documents bring their caps, joins, miter limit, dashed and
    dotted strokes (ragged, stipple and hatched strokes are drawn solid and reported).
  * Merge drawing keeps a dashed line's style on every piece it is cut into; shape tweens blend
    miter limits and dash lengths. Older files open unchanged.
  * Headless: new `stroke.set_style`; `cap`, `join`, `miter`, `style`, `dash`, `dash_offset`
    and `dot_spacing` on `element.set_stroke`, the drawing commands and `paint.ink`.
* **Onion skin controls and Edit Multiple Frames** (ADR 0047, M1). Onion skin works as Animate
  users expect:
  * **Markers** on the frame ruler: drag the start and end brackets to choose how many frames
    show before and after the playhead. The onion menu (the arrow next to the timeline's onion
    buttons, a right-click on the ruler, or View › Onion Skin Options) has Always Show Markers,
    Anchor Markers (they stay put when the playhead moves), and the Onion 2, Onion 5 and Onion
    All presets.
  * Frames before the playhead are tinted blue and frames after it green, each fainter the
    farther it is. Pick your own colours or turn tinting or fading off in the menu; **Outlines**
    draws onion frames as outlines only, and **Keyframes Only** shows only keyframes. Your
    choices are remembered.
  * Onion frames now show over a background layer (they used to be hidden under it), and locked
    layers are left out, as in Animate.
  * **Edit Multiple Frames** (the timeline button next to Onion Skin) shows every keyframe
    between the markers at full strength. Click, Shift-click, marquee or Select All to select
    artwork on all of them, then drag it or use the arrow keys to move it everywhere at once:
    one undo step. A motion tween's path moves with its object.
  * Headless: `frames.artwork` lists the artwork on those keyframes and
    `frames.edit_multiple` moves it.
* **ActionScript that controls the timeline now runs** (ADR 0013 tier 2). Frame scripts in
  Animate documents, and ones you type in the Actions panel, play in Test Movie and in the
  HTML canvas export when they use the ActionScript 3.0 most animation and e-learning files
  use: `stop()`, `play()`, `gotoAndPlay`/`gotoAndStop` by frame or label (and scene),
  `nextFrame()`, `prevFrame()`, `nextScene()`, `prevScene()`, on this timeline or on named
  instances (`hero_mc.gotoAndStop("run")`, `MovieClip(parent).play()`); button and movie clip
  listeners (`btn.addEventListener(MouseEvent.CLICK, onClick)` for click, mouse down and up,
  roll over and out, with a named or inline function); `trace`; and setting `x`, `y`,
  `alpha`, `visible`, `rotation`, `scaleX` and `scaleY`.
  * A script runs whole or not at all. Anything else (variables, `if`, loops, reading
    properties) keeps it from running, and AniCraft says where: the Script view lists each
    problem with its line and column above the code and marks the lines (click one to go
    there), or says the script runs. Test Movie's Output begins with which scripts run and
    which don't, and why.
  * `navigateToURL` and other calls that reach outside the movie are ignored and noted.
  * The XFL import report lists the frame scripts that run apart from those only kept.
  * Headless: `script.set` and `script.list` say `runs` and `problems`; new `script.check`
    compiles a text without storing it. A new XFL corpus package, `interactive`, plays its
    ActionScript through the player.
* **Selection across layers** (ADR 0044, issue #42, M1). A selection can hold artwork on several
  layers, as in Animate:
  * The Selection tool's **marquee** selects on every visible, unlocked layer, cutting raw fills
    and lines at its edges on each layer (and taking the cut back when you let go of it).
    **Shift-click** adds or removes artwork on any layer; **Select All** (Ctrl+A) takes every
    unlocked layer. Locked and hidden layers are never selected; locking or hiding a layer lets
    go of what was selected on it.
  * Move, nudge, delete, duplicate, arrange (within each layer), transforms, alpha, fill and
    stroke, filters, blending, break apart and width profiles act on every selected layer, one
    undo step per gesture. Inside a tween each layer gets its own keyframe.
  * Align and distribute work across the layers; Free Transform's box covers the whole
    selection; copy keeps each layer's artwork apart, and paste puts it back on those layers
    (or on the active layer and the ones below, creating missing layers in another document).
  * **Convert to Symbol** (F8) of a selection on several layers keeps those layers inside the
    symbol and places the instance on the topmost of them.
  * The **timeline** shows a square in the layer's colour after the name of every layer with
    selected artwork. **Properties** says "6 elements on 4 layers", shows the combined box's
    position, and marks values that differ as "mixed".
  * Headless: `element.select` takes ids on any layer (and `layer?`); `doc.info` reports
    `selection_layers`; per-layer commands report the `layers` they ran on.
  * Clicking a layer's name in the timeline selects all of its artwork at the playhead and
    makes it active, as in Animate (`layer.select {select: true}`).
  * Not yet: "mixed" on every Properties row.

* **Interface languages** (ADR 0040, first slice; `docs/localisation.md`). Every string the
  window shows, and every name a screen reader announces, can now be translated.
  * Preferences › Appearance › **Language**: *System language* by default, or any language
    this build has, named in itself. A change shows at once. `--lang <code>` sets it for one
    run.
  * Translations come from the Craft family's shared **craft-i18n** catalogs, built in with
    `CRAFT_I18N_DIR`; a missing one shows the English. craft-i18n has no AniCraft catalog yet,
    so builds are English for now: `scripts/i18n-extract.sh` lists every string for
    translators (and, with a craft-i18n checkout, how much each language already covers).
  * A **pseudo-locale** (`--lang pseudo`) draws everything accented, longer and bracketed, to
    find text that skipped translation or gets cut off.
  * Messages that say how to undo show your Undo key as this computer writes it (⌘Z on a
    Mac, and a rebound key wherever it is), instead of a fixed "Ctrl+Z".
  * Menus, the command palette and the shortcut sheet translate the command registry's labels
    as they are drawn; command ids, `.anicraft` files, `anicraft-cli` and MCP stay English.
  * For developers: `tr!`, `trn!` (plurals by CLDR rules), `trc!` and `tr_noop!`; a test fails
    on new interface text that skips them. Not yet: engine messages, right-to-left languages
    (egui can't lay them out yet), Chinese, Japanese and Korean (need a font).

* **Bone tool and inverse kinematics, first slice** (ADR 0043, M7). Join symbol instances into
  an armature and pose it:
  * With the **Bone tool** (M), drag from one symbol instance to another: a bone joins them and
    both move to a new **armature layer** (bone icon in the timeline). Drag from a bone's end to
    the next instance to continue the chain; drag from any instance of the armature to branch.
  * Bones show on the stage as wedges from their round joint to their end, in the armature
    layer's colour; click one to select it (selection colour).
  * With the **Selection tool**, drag a bone or an instance to pose the armature by inverse
    kinematics: the bones above it turn so it follows the pointer; an unreachable point leaves
    the chain stretched straight toward it. Drag the root instance to move the whole armature.
    Each drag is one undo step.
  * A pose at another frame keys it; poses tween with the span's easing and are exact at their
    keyframes. Every export, the GPU stage and Test Movie show them.
  * **Properties › Bone**: the joint angle at the playhead, Constrain rotation with min and
    max (kept in every pose), Pin (the bone and those it hangs from stay put while you drag
    below it), and Remove Bone (also Delete). Removing frees the instances where they are, on
    a layer of their own; it asks first when the armature has more than one pose.
  * Headless: `bone.add`, `bone.remove`, `bone.set_limits`, `bone.pin`, `bone.pose`,
    `bone.solve` (IK) and `bone.info`; plug-ins may call them. A 64-bone chain solves in about
    5 ms from rest.
  * Not yet: shape armatures, spring, joint translation, runtime armatures, XFL import of
    armature layers, editing armature members' colour effects in place.

* **Subselection on raw drawings, Snap to Objects, and merging everywhere** (ADR 0042, issue
  #42). With Object Drawing off:
  * Click a raw line or fill with the **Subselection tool** (A) to see the points of everything
    connected to it: hollow squares, one per shared corner. Click a point to select it (Shift
    adds or removes). The curve handles of the selected points, and of the edge you clicked,
    show as lines ending in dots.
  * Drag a point to move it together with the other selected points; every shape that shares
    a point moves with it, and it snaps as with the Selection tool. Drag a handle to change the
    curve; a fill and its outline change together.
  * Drag a line or fill to move everything connected to it. A marquee shows the shapes it
    touches on the active layer and selects the points inside it. Arrow keys move the selected
    points 1 screen pixel (Shift: 10). Each drag or press is one undo step.
  * **Snap to Objects**, in View › Snapping, as the magnet under the tools and in the
    selection tools' options, turns snapping on and off. It is on by default.
  * **The Paint Bucket** fills a raw drawing exactly up to its lines and fill edges, and the
    fill joins any fill of its colour it touches. Recolouring a fill joins it to its new
    colour's neighbours.
  * **Pasted** raw shapes (Paste and Paste in Place) cut and join the drawing they land on.
  * **Animate files**: raw shapes open as raw shapes, merged into one drawing per keyframe.
    Drawing objects and groups stay objects.
  * **Gradient and bitmap fills** now merge like solid ones, each piece keeping its part of the
    gradient. Strokes with a width profile are still drawn as objects.

  Headless: `raw.subselect`, `raw.subselect_rect`, `raw.points`, `raw.move_handle`, `with` on
  `raw.move_point`, `draw.snap_to_objects`, and `object` on `paint.bucket`; plug-ins may call
  them.

* **The Selection tool on raw drawings** (ADR 0041, issue #42). With Object Drawing off, the
  Selection tool now edits raw strokes and fills the way Animate does:
  * Drag an unselected line or the edge of a fill to **bend** it. The segment becomes a curve
    through the point you drag, its ends stay put, and a fill under an outline (or next to it)
    bends with it. Straight lines stay straight until you drag them.
  * Drag an unselected **corner or end** to move it. Every raw shape that shares the point
    moves with it, so the drawing stays joined; where a line ends on an edge, the edge moves
    too.
  * Drag a fill to move only that fill, not its outline. Drag anything selected to move the
    selection.
  * A small corner or curve mark next to the pointer shows what a drag will do.
  * Dragged points and selections **snap** to corners, ends, lines and fill edges within 10
    screen pixels, at any zoom, with a ring where they snap. Arrow-key nudges join ends within
    0.2 px at their midpoint, and an end that comes within 0.2 px of a line goes onto it
    without changing the line.
  * The **marquee** selects the parts of raw fills and lines under it, cut at its edges, and
    objects wholly inside it; Shift adds more. If you click away without changing them, the
    drawing is whole again: selecting is never an undo step and leaves a saved file saved.
  * Each drag is one undo step, and what it changed merges again when you let go.

  Headless: `path.bend_segment`, `raw.move_point`, `raw.select_rect`, `raw.merge`, `raw.hit`,
  and `snap`/`from` on `element.translate`; plug-ins may call them.

* **Sound effects, layer volume and sounds inside symbols** (ADR 0039, M5 second slice).
  * Properties › Sound has an **Effect**, as in Animate: Left channel, Right channel, Fade left
    to right, Fade right to left, Fade in and Fade out, shaped over the time the sound is
    heard, or **Custom**. **Edit…** opens Edit Envelope: each channel's waveform with its volume
    line; click to add a point (up to 16), drag to move it, right-click to delete it, or type
    its time and levels. Play previews the sound with its envelope. Editing a preset makes it
    Custom. The timeline's waveform follows the envelope.
  * Layers with sounds have a **Volume** and **Mute** (Properties, and a speaker toggle in the
    timeline row). Muted layers are silent in playback and in every export.
  * **Sounds inside symbols play.** A graphic's play on its own frames as its parent shows
    them (loop mode and first frame apply; a stream reached mid-way is heard from there); a
    movie clip's on a loop from when it appears. Volumes multiply down through symbols.
  * **Test Movie has sound**: the sounds of the frames it enters, movie clips' and graphics'
    included, with the picture keeping time with the sound.
  * The HTML canvas page carries envelopes, volumes and sounds in graphics. Sounds on button
    frames are not played yet (reported). Sounds are not read from XFL files yet: Animate
    keeps their data in an undocumented form.
  * Commands: `sound.set {effect, envelope}`, `layer.set_volume`, `layer.toggle_mute`.
* **Scripts in Animate documents are kept** (ADR 0013 tier 1). Opening an `.fla` or XFL
  file used to drop its frame scripts. Now they come across as they were written, together
  with symbol linkage classes and the document class. Nothing runs them yet.
  * The scripts are frame scripts in scenes and in every symbol, in the language the
    document's publish settings name (ActionScript 3.0 unless they say otherwise). The
    import report lists them as "kept, not run". Scripts on instances, from older documents,
    are reported as left out.
  * Actions panel (F9): a keyframe's *Type* is Actions, Plug-in or **Script**. The Script view
    shows the code in a monospace editor with line numbers, shows its language, and edits it
    live. A burst of typing undoes in one step. Keyframes with a script get the same "a" on
    the timeline as keyframes with actions.
  * Properties shows a symbol's linkage *Class* and the document *Class* in documents that use
    scripts. Test Movie says how many kept scripts don't run, and the HTML canvas export
    lists them in its report.
  * Headless: `script.set`, `script.clear`, `script.list` and `script.set_class`. Plug-ins may
    call them too. Saved in `.anicraft` without a format change, so older files open as
    before.
  * A new XFL corpus package, `scripts`, has frame scripts in a scene and a movie clip, a
    linkage class and a document class, checked byte for byte and against golden renders.

* **Motion path points and moving the whole path** (ADR 0038, the second slice of motion
  paths). With the Subselection tool, double-click a motion path to add a point (the curve and
  the motion don't change), and Shift-click to select several anchors. Delete removes them: the
  path refits through the rest, and the ends stay, because they are where the motion starts and
  ends. Right-click makes points smooth or corners, or straightens the path. The Pen's
  Alt-click adds a point to a motion path or to a selected shape. Ctrl-drag (⌘-drag) the path
  or its object to move the whole path, and Properties › Path start moves it by number; the
  timing stays exactly. Headless: `motion.add_point`, `motion.delete_points`,
  `motion.convert_point`, `motion.move_path`, and `anchors` in `motion.info`. Not yet:
  anchors tied to frames (spatial keys; ADR 0038 explains why), a marquee over path anchors,
  nudging and transforming a whole path.

* **AniCraft in a web browser** (ADR 0036, first slice; `docs/web.md`). The editor builds for
  WebAssembly and runs in a page: `scripts/build-web.sh` (or `.ps1`) makes `web/`, which any
  static server can serve. The module is about 9 MB, 3.3 MB gzipped.
  * Open and import with the browser's file picker. Save and exports download the file; Save
    asks for the name once.
  * Autosave keeps recovery copies in the browser's storage. Work from a tab that closed or
    crashed is offered at the next start; a tab that is still open is left alone.
  * Preferences are kept in the browser too, and leaving the page with unsaved work asks first.
  * Not yet in the browser: sound playback, the GPU stage, video export and plug-in installs.
    The menu items that can't work there are dimmed and say why.
  * For developers: engine commands read and write files through `engine::vfs` (the disk on the
    desktop, memory in a browser). `file.open` takes `unsaved` and `untitled`. Every crate
    builds for `wasm32-unknown-unknown` in CI, and the engine's tests also run inside
    WebAssembly in Node.

* **Opening Animate files is checked against a corpus of test files** (XFL import, ADR 0035).
  Eleven hand-written Animate documents cover everything the importer brings across: shapes
  and strokes, primitives and groups, gradients, bitmaps, symbols in every loop mode, movie
  clips and buttons, colour effects, classic and shape tweens with eases and shape hints,
  masks (also in folders and symbols), guides and motion guides, text, filters, blend modes,
  scenes, labels and frame scripts. Each is imported, and chosen frames are rendered and
  compared with reference images, so a change that alters how an imported file looks is
  caught. Each file is also cut short and garbled thousands of ways to make sure opening a
  damaged file never crashes.

  Fixed while building it:
  * Symbols saved without a type now open as movie clips (Animate leaves the default out),
    not graphics.
  * Brightness on an instance now comes across (it was dropped).
  * Instance names of movie clips and buttons now come across, so actions can address them.
  * A frame comment no longer becomes a frame label.
  * A custom ease with one curve now comes across exactly.
  * The import report now also lists what is drawn differently from Animate: square and flat
    line ends and corners (drawn round), gradient strokes (one colour), repeating and
    reflecting, off-centre, stretched and linear-RGB gradients, advanced colour effects,
    reverse loop modes and extra spins on tweens.
* **Eraser and Eyedropper** (E and I, ADR 0034, first slice).
  * The Eraser sweeps the same tip as the Brush and takes what it covers out of the lines and
    fills on the active layer that were drawn with Object Drawing off. Drawing objects,
    symbols and text are kept, as in Animate.
  * Erase modes: Erase Normal, Erase Fills, Erase Lines, Erase Selected Fills and Erase Inside
    (only the fill where the stroke starts).
  * The Faucet option deletes a whole fill or line with one click.
  * Double-clicking the Eraser tool, or Erase Everything… in its options, clears the visible,
    unlocked layers at this frame. It asks first, and you can undo it.
  * The erased area shows as you drag, `[` and `]` change the size, and each stroke is one
    undo step. A stroke that erases nothing leaves no undo step.
  * The Eyedropper picks a fill's colour, gradient or bitmap into the fill swatch, or a line's
    colour, width and width profile into the stroke settings. It then becomes the Paint Bucket
    or the Ink Bottle.
  * A picked gradient stays where it is on the stage, so it carries on across the shapes you
    pour it into.
  * With shapes selected, the Eyedropper applies the picked style to them. Shift-click picks
    into the other swatch only.
  * For scripts and AI assistants: `draw.erase`, `draw.faucet`, `draw.erase_all`,
    `paint.pick` and `paint.apply_style`.
* **Brush tool** (B, ADR 0033, first slice). The brush paints filled shapes in the fill colour,
  as Animate's Brush tool does: the shape is exactly the area the tip sweeps along the drag.
  * Tip options: round or square, size, angle and roundness (for oval and flat calligraphic
    tips).
  * With a tablet, pen pressure sets the width (from 10 % to the full size); a mouse paints at
    full size.
  * Smoothing evens out a shaky hand.
  * Paint modes: Paint Normal covers lines and fills, Paint Fills leaves lines alone, and Paint
    Behind paints only empty areas.
  * With Object Drawing off, brush strokes merge with the drawing like the other tools'
    shapes; strokes of one colour join.
  * The paint shows as you drag, a click paints a dab, and `[` and `]` change the size. Each
    stroke is one undo step.
  * For scripts and AI assistants: `draw.brush`.

  Also fixed: a closed curve fit could add a straight edge across the shape when its first
  point wasn't a corner, which affected some Paint Bucket fills.
* **The stage draws on the graphics card by default** (GPU stage, third slice, ADR 0032).
  Bitmap fills and all seven filters (Drop Shadow, Blur, Glow, Bevel, Gradient Glow, Gradient
  Bevel, Adjust Color) are now drawn on the GPU too, so documents imported from Animate no
  longer fall back to the CPU. A 4K stage with filtered symbols and a bitmap backdrop draws in
  about 4 ms (the CPU needs 31 ms), and 200 bitmap fills in about 4 ms (37 ms). Bitmaps are
  uploaded to the graphics card once and kept. The picture is the same as the CPU's, within
  one 8-bit step (bitmaps exactly the same). Windows that run on Direct3D 12 now get the GPU
  stage as well. The GPU stage is in every build and on by default: Preferences › Stage ›
  Renderer offers *Graphics card (GPU)* (the default) and *CPU (reference)*. The CPU still
  draws whenever there is no usable graphics card (or only a software one), anything fails, or
  a tile needs more than the GPU handles (more than 16 different images, or filtered symbols
  nested more than 4 deep); the status bar says which. Exports always use the CPU.
* **Merge drawing** (ADR 0031, issue #42). The Rectangle, Oval, PolyStar, Line, Pen and Pencil
  tools now draw as Animate does:
  * shapes on a layer cut and join each other;
  * a fill drawn on top replaces what it covers, or joins a fill of the same colour;
  * lines cut each other where they cross, and a line right across a fill splits it in two;
  * a fill hides the lines under it;
  * points within 0.2 px become one.

  Click a fill or a stroke segment to select just that; selected shapes show a dot pattern
  instead of a box. Double-click a stroke for every stroke joined to it, or a fill for the fill
  and its outline. Drag or nudge a shape and it cuts into what it lands on. Each step is one
  undo.

  **Object Drawing** (J, or the tool's options) switches back to shapes that keep to themselves.
  Arrow keys now move the selection one screen pixel (Shift: ten) at any zoom.

  Headless: the drawing commands take `object` (scripts and AI assistants still draw objects
  unless they pass `"object": false`), plus `draw.object_drawing`, `draw.drop` and
  `element.select_connected`.

  Not yet: bending segments by dragging them, snapping to points and strokes, moving shared
  points together, partial marquee selection, and merging Paint Bucket fills, pastes and raw
  shapes from Animate files.

## 0.1.0 (2026-11-09)

* **Motion paths for motion tweens** (ADR 0030). Select a motion tween's object (or a frame of
  its span) and the stage shows its path in the motion colour, with a dot for every frame.
  Drag the path with the Selection tool to bend it and its ends to move where the motion
  starts and ends; with the Subselection tool drag its points and handles (smooth points stay
  smooth; Alt breaks them). Each drag is one undo step. The object travels the path at the
  pace its X and Y curves set, so eases (overshoot included) carry over, and a straight path
  moves exactly as before. Moving the object at a later frame reshapes the path instead of
  adding keys. **Orient to path** (Properties) turns the object as the path turns; Straighten
  goes back to the straight path. Every export and Test Movie play it. Headless:
  `motion.set_path {d}`, `motion.clear_path`, `motion.orient {orient}`; `motion.info` reports
  the path and where the object is. Not yet: adding or deleting path points on the stage,
  anchors tied to frames, motion paths from Animate files.
* **GPU stage, second slice** (ADR 0029; builds with `--features gpu-stage`, Preferences ›
  Stage › Renderer › GPU (preview)). The graphics card now draws each stage tile straight into
  the picture the window shows, with no copy back to the CPU: a 4K stage with 1,000 shapes
  takes about 2 ms, and 10,000 shapes about 10 ms (the CPU needs 16–28 ms). **Mask layers**
  (nested, several shapes per mask), **symbols that fade as one** and **all 14 blend modes**
  are drawn on the GPU too, so ordinary documents no longer fall back to the CPU; masked scenes
  draw up to 7× faster than on the CPU. The picture is the CPU's within one 8-bit step.
  Filters and bitmaps still draw on the CPU (the status bar says so). When the window runs on
  OpenGL, the GPU stage uses a device of its own and copies tiles back, as before; Preferences
  says which.

* **HTML canvas export** (ADR 0028). File › Export › Export HTML Canvas… writes the movie as
  one web page that plays in any modern browser: open it from your disk, put it on a server or
  send it as one file. Everything moves exactly as on the stage, because every frame of every
  timeline is computed by AniCraft (classic, shape and motion tweens, easing, motion guides,
  shape hints); shapes, gradients, strokes (variable-width ones too), text, bitmaps, masks,
  symbols that fade or blend as one, alpha and tint all come across. It is interactive: movie
  clips play on their own timelines, buttons show Up, Over and Down and answer in their Hit
  area, and frame actions and button events (stop, play, go to a frame or label in any scene,
  next/previous frame and scene, trace, set properties, instance paths like `panel.door`)
  behave as in Test Movie: the page's player is a port of AniCraft's and the tests run both
  side by side. Sounds play with the first click (Event, Start, Stop; Stream over its span).
  The movie fits the browser window, sharp on high-density screens. The demo exports in 1 ms
  to a 59 KB page (18 KB of movie data). Filters, Subtract and Invert blending, tints on
  bitmaps and plug-in frame scripts are reported, not exported. Headless:
  `file.export_html {path, title?, sound?, fit?}`.

* **Camera layer with layer depth** (ADR 0027). Click the camera button in the timeline
  header (or pick the **Camera tool**, C) to add a camera: a Camera layer on top of the
  timeline whose frame shows on the stage as an orange outline of what the movie will show.
  With the Camera tool, drag to pan it, turn it with the round handle above the frame and zoom
  with the wheel (each drag is one undo step); Properties › Camera sets position, zoom (5–2,000
  %), rotation and a tint over the whole view, or resets it. The camera animates like any
  object: add keyframes on its layer and create a classic or motion tween (the zoom is Scale X
  in the Motion Editor). Give layers a **Depth** (Properties › Frame, once there is a camera):
  a layer behind the stage moves less as the camera pans, for parallax. **View › Preview
  Through Camera** shows the stage as the movie will look. Every export (PNG, sequences, GIF,
  video, sprite sheets, SVG, Lottie), Test Movie and the GPU stage see the camera; the stage
  stays in stage space while you edit. Hiding the camera layer turns the camera off; removing
  an animated camera asks first. Headless: `camera.add`, `camera.remove`, `camera.set`,
  `camera.info`, `layer.set_depth`.
* **Installers for Windows, macOS and Linux** (ADR 0026, `docs/release.md`). A push to the
  `release` branch now builds installable AniCraft for every platform and drafts a GitHub
  Release: a Windows **MSI** (x64 and arm64) that installs for your account without an admin
  prompt, or for everyone if you choose, with a Start menu entry; a macOS **DMG** with the
  universal app (drag to Applications); a Linux **AppImage**, **deb**, **rpm**, **Flatpak** and
  tarball. Everywhere, `.anicraft` documents get AniCraft's icon and open in AniCraft, and FLA
  and XFL files list AniCraft under "Open with" without changing your default app.
  `anicraft-cli` is installed next to the app. Windows and macOS builds are signed (macOS also
  notarized) and the Linux packages and checksums are signed when the release secrets are set.
  `anicraft --version` and `anicraft-cli --version` print the version. On Windows, AniCraft no
  longer opens a console window beside the app. On Linux the window now
  reports the app id `ai.storyteller.anicraft`, so docks show AniCraft's icon. Not yet: on macOS,
  double-clicking a document starts AniCraft but doesn't open the file.

* **Bevel, Gradient Glow and Gradient Bevel filters** (ADR 0025). Properties › Filters ›
  Add filter now offers all seven of Animate's filters on movie clip and button instances.
  **Bevel** lights the edges that face the light and shades the others (shadow and highlight
  colours with opacity, angle, distance, blur, strength, quality); **Gradient Glow** colours a
  glow by a ramp, from where it fades out to where it is strongest; **Gradient Bevel** colours
  a bevel by a ramp, highlight at the left, shadow at the right. Each can sit inside the
  artwork's edge, outside it or both (Type), and Knockout shows only the effect. The gradient
  filters open with a ramp editor: click the strip to add a colour stop, drag a marker to move
  it, pick one to change its colour and opacity or remove it; the glow's first stop and the
  bevel's middle stop stay transparent, as in Animate, so nothing is painted away from the
  edges. SVG export writes them as standard SVG filters, Animate documents keep them, and
  `.anicraft` files save them. Headless: `element.set_filters` with `bevel`, `gradient_glow`
  and `gradient_bevel` (colours as `#rrggbbaa`).
* **Fixed**: a filter reaching very far (a long drop shadow distance, or several large
  filters) could stop the whole frame from drawing; it is now cut far off the stage instead.
  Inner glows and inner shadows came out weaker near the edge of their drawing area; blurs
  of an even width were half a pixel off centre; and exported SVG cut shadows that reached
  far from small artwork.
* **Interactivity: actions, buttons and Test Movie** (ADR 0024). Make a movie stop on a
  frame, wait for a click and go on, without writing code. **Window › Actions** (F9) edits
  what a keyframe does when the playhead reaches it and what a button or movie clip does on
  Click, Press, Release, Pointer over and Pointer out: add Stop, Play, Go to and play, Go to
  and stop, Next/Previous frame or scene, Trace or Set property from a menu, and pick the
  target instance, frame, label or scene from your document. Name instances under
  **Properties › Instance** to steer movie clips by name (`hero.arm`); keyframes with actions
  show an "a" on the timeline. **Control › Test Movie** (Ctrl+Enter) plays the movie in its
  own window at its frame rate, with buttons showing their Up, Over and Down frames and
  answering clicks within their Hit area, and an **Output** panel for traces and anything
  that couldn't run; Restart, Pause and Step are at the top, and your stage stays as it was.
  **Frame scripts**: a WebAssembly plug-in of kind `frame-script` can run on a keyframe,
  read where the movie is and send actions back, within 20 million instructions per frame
  (`docs/plugins.md`). Headless: `actions.set`, `actions.clear`, `actions.list`,
  `instance.set_name`, `control.test_movie` (plays with timed clicks and returns the output),
  and `file.new_sample {"which": "interactive"}`. Exports still show the timeline as
  authored.

* **Shape hints** (Modify › Shape; ADR 0023). On a shape tween, Add Shape Hint (Ctrl+Shift+H)
  adds a lettered marker, `a` to `z`, at the shape's centre. Drag it onto an edge on the
  tween's first keyframe and onto the matching edge on its last: the morph then carries that
  point there, so a square becomes a circle without turning and letters morph without folding.
  Markers are rose until placed, amber once placed on the first keyframe and mint on the last;
  they snap to the nearest edge as you drag, and right-click removes one or all (Ctrl+Z
  undoes). Headless: `tween.add_hint`, `tween.move_hint`, `tween.remove_hint`,
  `tween.clear_hints` and `tween.hints`. Hints are saved in `.anicraft` files (older files open
  unchanged) and come across from XFL `shapeHints`.

* **Accessibility, first pass** (ADR 0022, `docs/accessibility.md`). **High contrast** theme in
  Preferences › Appearance › Theme: white text on black, yellow focus, selection and active
  tool, outlined buttons and fields, brighter timeline blocks; every text colour at 7:1 or more.
  **Screen readers** (Narrator, VoiceOver, Orca through AccessKit) now hear a name and role for
  every control: tools ("Pen tool (P)"), layer rows and their Show/Lock/Outline toggles,
  transport and icon buttons, every Properties field ("Position X", "Fill colour"), Library rows,
  the Motion Editor, every dialog; the stage reads as a canvas with the tool, frame and
  selection, and status messages are announced. **Ctrl+F6 / Ctrl+Shift+F6** (⌘F6 on macOS)
  move the keyboard between Stage, Timeline, Properties, Library and Tools, listed and
  rebindable in the shortcut sheet; shortcuts keep working while a button has focus. **Interface
  scale** holds up to 200 %: the stage refits, the tools column and timeline header scroll, the
  status bar shortens its message instead of overlapping. The default theme now meets WCAG AA
  everywhere (the playhead's frame number, the current-frame readout and faint hints were
  below it). A test walks the AccessKit tree in 23 states of the interface and fails on any
  unnamed control. `anicraft --theme high-contrast --scale 200` previews a look for one run.
  Not yet: stage elements and single frames one by one for screen readers, following the
  system's contrast setting, the menu bar from the keyboard.
* **Variable-width strokes and the Width tool** (**U**, ADR 0018). A stroke's width can now
  vary along it: pick a profile in Properties › Width (Uniform, Taper both ends, Taper start,
  Taper end, Bulge, Pinch, each with a picture), or set one in the drawing tools' options so
  new lines start tapered. With the Width tool, hover a stroke to see its width points; drag a
  point's handle to widen or narrow the line there (Alt: one side only), drag its dot to slide
  it along, or drag anywhere on the line to add a point. Delete removes the selected point, and
  each drag is one undo step. Changing the stroke width scales the whole profile. Shape tweens
  blend profiles, SVG and Lottie export write the strokes as filled outlines matching the
  stage, and `.anicraft` files keep them. Headless: `stroke.set_profile`,
  `stroke.set_width_point`, `stroke.delete_width_point`, `stroke.width_at`, and a `profile`
  param on `element.set_stroke`, the drawing commands and `paint.ink`.
* **Fixed**: perfectly horizontal or vertical lines inside a moved shape could not be picked
  (their flat bounds were not transformed).
* **GPU stage, first slice** (M3, ADR 0019; build with `--features gpu-stage`). Preferences ›
  Stage › Renderer (also View › Stage Rendering) can draw the stage on the graphics card
  instead of the CPU. It draws fills, strokes and gradients from the CPU renderer's own
  preparation and matches it to within one 8-bit step at a few edge pixels; masks, symbol
  opacity, blend modes, filters and bitmaps still draw on the CPU, and the status bar says
  which drew the stage and why. A 4K frame of 1,000 shapes takes about 9 ms instead of 18 ms.
  Exports always use the CPU renderer. `ANICRAFT_STAGE_RENDERER=gpu|cpu` overrides the choice.
* **Clip paths, masks and text in SVG drawings** (ADR 0021). Import to Stage (Ctrl+R) now
  brings clipped artwork across on mask layers: a drawing with clip paths comes in as a folder
  named after the file, with each clipped group on a masked layer under a mask layer holding
  the clip's shape, so you can move or reshape the mask afterwards. Clips that cut nothing
  (the frame clip design tools add) are dropped, and clips inside clips are combined exactly
  when they can be. Masks come across when they are solid shapes (white for luminance masks);
  soft or faded masks are drawn unmasked and reported. Text comes in as text you can edit,
  one block per positioned line, with its font, size, weight, italic, colour, letter spacing
  and anchor (start, middle, end); fonts that aren't on this computer fall back to the default
  and the status bar names them. A frame exported as SVG with masks imports back as the same
  picture. Per-character positions, text on a path and dashed strokes are reported, not yet
  imported.

* **Sound** (ADR 0020). Import WAV, Ogg Vorbis or MP3 sounds: **File › Import › Import to
  Stage** puts one on a new layer at the playhead, its span as long as the sound; **Import to
  Library** just adds it. A sound belongs to a keyframe, as in Animate: pick it under
  **Properties › Sound**, with **Sync** (Event, Start, Stop, Stream) and **Repeat ×N** or
  **Loop**. The timeline draws each sound's **waveform** over its frames. Playback plays the
  sounds in sync (the playhead follows the sound), stream sounds pick up wherever the playhead
  jumps, and dragging the playhead plays short snippets of them. The Library lists sounds with
  Preview, Place on timeline and Delete. **File › Export › Export Audio** writes the
  soundtrack as a WAV, and **Export Video** now includes it (Opus in WebM, AAC in MP4, by your
  ffmpeg). Sounds are saved inside the `.anicraft` file as imported. Headless:
  `file.import_to_library`, `sound.place`, `sound.set`, `sound.remove`, `sound.rename`,
  `sound.delete`, `file.export_audio`. Linux builds need the ALSA development package (or
  `--no-default-features` for silent playback).
* **Plug-ins** (Commands › Plug-ins; ADR 0017, `docs/plugins.md`). Plug-ins are WebAssembly
  files that add commands: generators such as the sample **Star Field**, and selection effects
  such as the sample **Jitter Selection**. A plug-in with settings opens a dialog with a live
  preview on the stage; OK keeps the result as one undo step named after the plug-in. Install
  with Commands › Install Plug-in…, see and remove them in Commands › Manage Plug-ins…; they
  load from the `plugins` folder in AniCraft's settings folder (or `ANICRAFT_PLUGINS`), and the
  command palette finds them too. Plug-ins run sandboxed: they change the open document through
  AniCraft's own commands, never files, the clipboard or the undo history, and a runaway or
  broken plug-in stops with a message and leaves the document as it was. Headless:
  `plugin.install/list/run/remove/reload`, `anicraft-cli --plugins <folder>`. The samples and a
  small Rust SDK are in `examples/plugins`.
* **Motion tweens and the Motion Editor** (ADR 0016). Insert › Create Motion Tween (also in
  the timeline header, the right-click menu and Properties) makes a span animate its object
  property by property: X, Y, scale, rotation, skew, alpha and tint each have their own curve
  with property keyframes anywhere in the span. Move, scale, rotate or fade the object at a
  later frame and it keys those properties there (no timeline keyframes); F6 inside the span
  keys every property. The Motion Editor (a tab beside the Timeline, Window › Motion Editor, or
  double-click a motion span) lists the properties with their values at the playhead (drag one
  to key it) and draws the selected property's curve: drag keys up and down, drag a segment's
  two Bézier handles to shape its ease (overshoot allowed), pick an ease preset, click to move
  the playhead, double-click to add a key. Each drag is one undo step. Motion spans are sky blue
  on the timeline with a diamond at each property keyframe. Several objects become one graphic
  symbol first, and a one-frame span grows to a second, as in Animate. Every export sees the
  motion. Headless: `timeline.create_motion_tween`, `motion.set_key`, `motion.remove_key`,
  `motion.set_ease`, `motion.info`. Not yet: motion paths on the stage, moving keys in time,
  importing motion tweens from Animate files.
* **Crash recovery.** AniCraft keeps a recovery copy of unsaved work in the background (every
  minute, or after 25 changes, whichever comes first; Preferences › Files › Autosave changes
  both or turns it off). If AniCraft closes unexpectedly, the next start shows what was left
  behind: **Restore** opens it as unsaved work, and Save puts it back where it was (or asks for
  a name if that file was saved after the copy); **Discard** deletes it after a second click;
  **Later** keeps it for File › Recover Autosaved Documents…. Copies live in the settings
  folder, are written atomically, never replace your own files, and go away when you save or
  close normally. Drawing never waits for them: the 65 MB stress document is copied in 0.18 s
  on a background thread. Headless: `file.recovery_list`, `file.recover`,
  `file.discard_recovery`, `file.autosave`.
* **App icon**: an engraved rabbit on AniCraft yellow, on the same rounded tile as the other
  Crafting Apps. It shows on the window, the macOS Dock (on Apple's icon grid), the Windows
  taskbar and `anicraft.exe`, and in Help › About. Files and how to regenerate them are in
  `assets/app-icon/`.
* **README**: screenshots of the app and the sample animation, and a quick start.
* **Text in Animate documents.** Opening a `.fla` or XFL now brings its text across as text
  you can edit: titles, captions and paragraphs keep their font, size, colour, bold and
  italic, alignment, letter and line spacing, position, and fixed width (wrapping) or
  auto-size. A field whose lines use different styles (a big title over smaller lines)
  becomes one text block per style, stacked as in Animate; a line that mixes styles takes
  the style of most of its characters, and the report counts it. Fonts that aren't on this
  computer fall back to the default, and the status bar names them ("Fonts not on this
  computer, drawn in Arial: Futura."). Dynamic and input text come across as static text and
  are reported. The import report now also shows in the status bar when a document is
  opened from the command line (ADR 0014).

* **ActionScript on the roadmap** (ADR 0013, low priority, M6): first keep the scripts in
  imported Animate files, with an Actions panel, then play the common timeline controls (stop,
  play, go to a frame or label, button clicks) in Test Movie and HTML canvas export. Until
  then, opening an Animate document now says how many frame scripts it left out instead of
  dropping them silently.
* **Filters** (Properties › Filters, on movie clip and button instances): **Drop
  Shadow**, **Blur**, **Glow** and **Adjust Color**, in any order and combination, with blur
  X/Y, quality (Low, Medium, High), strength, colour, angle and distance, and inner, knockout
  and hide object. They show on the stage and in every picture export; SVG export writes
  matching SVG filters (blur, outer shadows and glows, colour adjustments), and Lottie export
  reports them as not exported. A masked instance is filtered first, then masked, as in
  Animate. Animate documents keep their instances' filters (bevel and gradient filters are
  reported). Headless: `element.set_filters`.

* **Blend modes** (Properties › Blending, on movie clip and button instances):
  Normal, Layer, Darken, Multiply, Lighten, Screen, Overlay, Hard Light, Add, Subtract,
  Difference, Invert, Alpha and Erase. The instance is composited on its own and then blended
  with what is below, on the stage and in every export. SVG export writes the CSS blend modes
  it has, and Lottie export sets each shape's blend mode. Animate documents keep their
  instances' blend modes. Headless: `element.set_blend`.

* **Text** (the Text tool, **T**). Click on the stage and type; Esc or a click elsewhere
  finishes, and Enter starts a new line. Click text with the Text tool, or double-click it with
  the Selection tool, to edit it. Properties sets the font (any font on your computer), size,
  colour, bold, italic, alignment, letter and line spacing, and a width that wraps lines; with
  the Text tool in hand they set what new text gets, and new text keeps the last style used.
  Text moves, scales, rotates, fades, tweens and masks like any artwork, and every export
  shows it. Documents keep the letter shapes, so text looks the same on computers without its
  font. Break Apart (Ctrl+B) turns text into a shape. Headless: `text.create`, `text.edit`,
  `text.fonts`.

* **Export Lottie Animation** (File › Export, `file.export_lottie`): the movie, or a range of
  its frames, as a Lottie animation (JSON) for websites and apps. Every frame matches AniCraft:
  shapes, strokes, solid and gradient fills, colour effects, opacity and masks come across,
  each piece of artwork as its own layer that changes exactly where it changes in the movie.
  Transparent by default, or with the stage colour behind. Anything that can't come across
  exactly (images, masks inside masks, symbols fading as one, stretched round gradients) is
  named in the status bar.

* **AniCraft for AI assistants** (`anicraft-cli mcp`): a Model Context Protocol server, so an
  assistant can open a document, draw, animate, look at frames and export, through the same
  commands as the app, with undo and the same "are you sure" rules. See `docs/mcp.md`.

* **Images in Animate documents.** Opening a `.fla` or XFL now brings its bitmaps into the
  Library, with bitmap instances on the stage and bitmap fills on shapes (placed, scaled and
  tiled as in the file). Images are read when the document keeps them as PNG or JPEG (XFL
  folders keep the original files); bitmaps kept only in Animate's own internal format are
  listed in the report after opening. Bitmap fills now carry their own placement inside a
  shape (`matrix` on `Paint::Bitmap`); older files are unchanged.

* **Images in the Library.** Imported images are listed in the Library with their size, next
  to symbols, and the newest is picked. Double-click one, or press Place on stage, to add
  another copy centred on the stage; copies share the one image (`library.place` takes
  `bitmap` as well as `symbol`).

* **Images.** Import to Stage (Ctrl+R) now takes **PNG** and **JPEG** too. An image arrives on
  its own layer, centred and selected, and can be moved, scaled, rotated, faded, tweened and
  masked like any artwork. It renders smoothly at every size, on the stage and in every export
  (SVG embeds it). Images are saved inside the document as PNG, with JPEGs converted losslessly.
  The model also has **bitmap fills** (`Paint::Bitmap`, tiled or once), so any shape can show an
  image.

* **Export Video** (File › Export, `file.export_video`): the movie as **WebM** (VP9,
  royalty-free; the default) or **MP4** (H.264), made by your own installed ffmpeg. AniCraft
  bundles no video encoder. ffmpeg is found through the `ffmpeg` parameter, the
  `ANICRAFT_FFMPEG` setting, or the system path, and if it's missing you're told how to get it.
  Frames stream in order straight from the renderer; odd sizes are padded to even.

* **Movie clips and buttons behave like themselves.** A movie clip instance plays its own
  timeline on a loop from when it appears, and keeps playing across keyframes that hold the
  same instance. A graphic keeps step with the timeline it's on. A button shows its Up frame.
  Properties now sets a selected instance's symbol **Type**, and a graphic's **Looping**
  (loop, play once, single frame) and **First frame** (`symbol.set_kind`, `element.set_loop`).

* **Symbols fade as one.** A symbol instance below full opacity now composites its contents
  first and then fades the result, so overlapping parts no longer show through
  each other. This applies on the stage and in PNG, GIF, sprite sheet and SVG exports (SVG
  uses `<g opacity>`). Fully opaque instances render exactly as before.

* **Export Sprite Sheet** (File › Export, `file.export_sprite_sheet`): movie frames in a grid
  on one PNG, plus a JSON frame map beside it in the common "JSON hash" layout, with frame
  rectangles, sizes and per-frame durations, ready for game engines. Choose the frame range,
  scale, columns, padding and whether to keep the stage background (transparent by default).
  Replacing either file asks first.

* **Motion guides** (a layer's right-click menu › Add Classic Motion Guide, or Insert ›
  Timeline). Draw a line on the guide layer and the layer's classic tweens travel along it,
  from the point nearest each start keyframe to the point nearest its end. With **Orient to
  path** (Properties) the artwork turns as the path bends. The guide shows on the stage while
  you animate and never appears in exports. Plain guides, and the Guide and Guided types, are
  in the right-click menu. Animate documents keep their guided layers and orient-to-path.
* The Pen path command (`draw.path`) now reads full SVG path data, including relative
  commands, H/V, S/T and arcs.

* **Layer folders** (the folder button under the layer list, Insert › Timeline › New Folder,
  or a layer's right-click menu). Folders group layers, can nest, and open and close with
  their chevron. Hiding or locking a folder hides or locks everything in it. Move layers in
  and out with Up and Down: a layer moved in under a folder goes inside it, and moving off
  either end takes it out. A folder moves with its contents. Deleting a folder deletes what's
  in it (it asks first; undo brings it back). Masks work inside folders too. Animate
  documents keep their folders instead of flattening them. Up and Down are now icon buttons.

* **Scenes** (Insert › Scene; the scene menu at the top left of the stage): a movie is now a
  list of scenes that play in order, each with its own timeline. Switch scenes from the menu
  or with Shift+Page Up / Shift+Page Down. Add, duplicate, rename, reorder and delete scenes
  there or under Modify › Scene; deleting a scene with artwork asks first, and undo brings it
  back. PNG sequences and GIFs export the whole movie; single-frame exports use the scene
  you're in. Animate documents now import every scene, not just the first. Files are saved as
  format v3, and older files open as one scene.

* **Shape tweens** (Insert › Create Shape Tween, the timeline's Shape Tween button and
  right-click menus): one shape morphs into another between two keyframes, even with a
  different structure (a square into a star, one blob into two). Shape tweens show amber on the
  timeline; switch a span between classic and shape tween from the timeline's tween menu or
  Properties › Kind, and the easing is kept. Animate documents' shape tweens now import as
  shape tweens.

* **Import to Stage** (File › Import, **Ctrl+R**; `file.import`): SVG drawings
  come in as editable shapes on a new layer named after the file, at the playhead, centred
  and selected, as one undo step. Supported: paths and basic shapes, groups, `use` and
  symbols, transforms, `viewBox`, inline and attribute styles, opacity, and linear and radial
  gradients. Anything not supported yet (text, images, filters, clip paths, dashes…) is listed
  in the status bar.

* **SVG export** (File › Export › Export Frame as SVG…, `file.export_svg`): any frame as a
  standalone vector SVG, matching the stage. Shapes, strokes, solid and gradient fills, opacity
  and tint, masks (as clip paths, nested inside symbols) and outline-mode layers all come
  across. Replacing an existing file asks first.

## 0.1.0 (2026-11-05): early alpha

The first version: milestones M0 (foundations) and M1 (authoring core) are complete. The
repository starts here with one commit; earlier work is credited in `AUTHORS.md`.

* **Drawing**: Selection, Subselection, Free Transform, Pen, Pencil (smooth, straighten, ink),
  Rectangle, Oval, PolyStar, Line, Paint Bucket (with gap closing), Ink Bottle, Hand and Zoom.
  Also cut, copy and paste (in centre, in place), duplicate, arrange, rotate and flip, align
  and distribute, convert to symbol and break apart.
* **Timeline**: layers (show, lock, outline), keyframes, blank keyframes, frame spans, classic
  tweens with easing presets, labels, onion skin, looping playback. Frames can be selected
  across layers; cut, copy and paste frames; drag keyframes and span ends. Timeline zoom and
  scrolling.
* **Mask layers**: a mask reveals only its fill area of the layers under it, on the stage and in
  every export.
* **Files**: `.anicraft` documents, PNG frames and sequences, animated GIF. Opens Animate
  documents (`.fla`, `.xfl`), with a report of anything not yet supported.
* **Ease of use**: an editable keyboard shortcut map (F1), with the familiar animation
  defaults. Also the command palette (Ctrl+K), right-click menus everywhere, confirmations only
  before real loss, an unsaved-changes guard, Preferences, and macOS, Windows and Linux
  conventions.
* **Engine**: every action is a command, scriptable headless through `anicraft-cli`. Undo is
  cheap even on large files. The stage renders in tiles in the background, on a deterministic
  CPU renderer.

Not in this version: scenes, layer folders, motion and shape tweens, text, bitmaps, sound,
SVG/Lottie/video export, plug-ins and installers (milestones M2 to M8 in `docs/roadmap.md`).
