# ADR 0141: Effects on a layer and on a keyframe, and the Frame Picker

* Status: accepted (2026-11-28)
* Relates to: backlog items P-026 and P-027 in `docs/roadmap.md`; issues #452, #656, #464, #60;
  outside pull request #619; [ADR 0025](0025-bevel-and-gradient-filters.md),
  [ADR 0056](0056-colour-effects.md), [ADR 0091](0091-filter-presets-order-on-off-and-tweens.md),
  [ADR 0111](0111-the-transformation-point-a-turning-box-and-layer-opacity.md),
  [ADR 0131](0131-layer-selection-the-ruler-and-new-masks.md),
  [ADR 0072](0072-filters-subtract-and-invert-in-html-canvas-export.md)

## Context

Artists coming from the reference app select a layer, or a frame on it, and give it a colour
effect, a blend mode and filters in Properties; the effect shows on everything the layer draws
(#464, #60). They pose a graphic symbol (a mouth, a hand) by choosing one of its frames from a
panel of pictures instead of opening the symbol (#452, #656). AniCraft had the three properties
on instances only, opacity on a layer, and a First frame number field.

Outside PR #619 attempted both inside one commit of twenty features. It could not be merged
(see the roadmap's notes under its row), but its shape was a good start: the three properties
on `Layer` and on `Keyframe`, and a dockable panel of thumbnails. This ADR records what was
kept, what was changed and why.

Behaviour was learned from Adobe's public help pages on layer effects and on the frame picker,
and from the descriptions in the issues. Nothing was copied.

## Decisions

### 1. One type, `Effects`, on the layer and on the keyframe

`Effects { color: ColorEffect, blend: BlendMode, filters: Vec<FilterEntry> }` is
`Layer::effects` (the whole layer, every frame) and `Keyframe::effects` (that keyframe's
span). Both are left out of a file when empty, so documents without them are written byte for
byte as before, and older files open with none.

The reference app has the frame's effects only: selecting a layer selects its frames, and the
effect is written on each. We keep a level for the layer as well, because "this whole layer
glows" is then one value that new keyframes can't lose and a script can set with one command,
and because it is what #464 describes. The keyframe's level is what gives an effect a start,
an end and a tween.

Only layers that draw artwork take effects (`takes_effects`: normal and armature layers). A
folder holds layers; the camera layer's tint is the camera's own (ADR 0082); a mask's artwork
only reveals; a guide's is never in the movie. Commands skip those layers and say which they
skipped, and evaluation ignores effects a file gives them.

### 2. The two levels and the layer's opacity make one group

`Timeline::layer_look(index, frame)` is the one place they are put together, and its result is
the layer's group in the display list (`Group`), the same group layer opacity already made
(ADR 0111):

* the colour effects nest, the layer's outside the keyframe's. Alpha that is only multiplied
  joins the group's fade with the layer's opacity; the rest colours each item, as an
  instance's colour effect does;
* the filters run in order: the keyframe's, then the layer's;
* the blend mode is the keyframe's, unless that is Normal: then the layer's.

Two nested groups would be the literal reading, and would differ only when an inner fade meets
an outer filter. One group costs one offscreen surface in place of two, in every renderer, and
keeps the page of the HTML export a mirror of the evaluator with one rule in place of two.

Because the result is an ordinary `Group`, the CPU oracle, the GPU stage, PNG and video
frames, SVG and Lottie draw it with the code that draws an instance's blend and filters, and
report what they can't carry the same way (Lottie has no filters and says so). Nothing was
added to any of them.

The HTML export does not read the display list: it bakes each timeline's frames and a page
script evaluates them. It now asks `layer_look` for each layer of each baked frame and writes
the fade, blend mode, filters and colour (`o`, `bl`, `fx`/`fm`, `lc`); the page makes the same
group. A test runs the page's script beside the Rust player on a document with effects on
every layer and compares the groups and every item's colour on every frame.

### 3. A classic or shape tween carries a keyframe's effects

Between two keyframes joined by a classic or shape tween, the colour effect and the filters
travel as an instance's do (ADR 0081, 0099), each by the tween's ease for its property group;
the blend mode is the first keyframe's. A motion tween animates its one target and leaves the
frame's effects held. A keyframe inserted on the way (F6, or an edit inside a tween) holds the
effects that frame showed, so the frames around it look as they did; a blank keyframe starts
with none.

### 4. Commands, and the filter commands' `of`

`layer.set_effects` and `timeline.set_frame_effects` take the values the instance's commands
take, act on every layer selected in the layer list (ADR 0131) as one undo step, and answer
with the layers changed and skipped. `layer.effects` reads them, with what shows at a frame.

The filter list's own commands (`filter.move`, `enable`, `remove`, `copy`, `paste`,
`preset_apply`, `preset_save`) gain `of: selection | layer | frame`. A second family of
commands for the layers' lists would have doubled the registry for the same edits; with `of`,
Properties draws one set of rows for an instance's, a layer's and a keyframe's filters, and
whatever those rows do a script can do.

### 5. Properties holds the effects; Layer Properties is for several layers

Effects change while the artist looks at the stage, so they are in Properties (**Layer
effects**, with **Whole layer** or **This keyframe**), live, as in the reference app. The
Layer Properties window, which applies on OK, does not edit them and says where they are: the
#619 version listed filters there with no way to edit their values.

With several layers selected, Layer Properties is their window: it shows the first one's
values, marks the rows where they differ as mixed, and OK sets what was changed in the window
on all of them (`layer.set_properties {layers}`), never the rows left alone. A name is one
layer's, so the field is off.

### 6. Filters on graphic symbols stay out

ADR 0091 keeps filters and blend modes off graphic instances: a graphic is drawn as part of
its parent's frame, and the reference app does the same. Nothing here changes that. An artist
who wants a filter on a graphic now has two ways that need no new rule: put it on a layer of
its own and filter the layer, or set the symbol's type to Movie clip.

### 7. The Frame Picker is a view of two commands

* `library.symbol_frames` lists a symbol's frames a page at a time (at most 1000, with where
  the next page starts), each with whether a keyframe starts there and its label; `keyframes`
  lists only those. A symbol may be as long as a movie, so there is no call that answers with
  all of it, and each lookup is a binary search per layer with a cap on the page for
  timelines with very many layers.
* The pick is `element.set_loop {first_frame}`. **Create keyframe** is its new option
  `keyframe: true`: the change starts at the playhead, and the frames before keep what they
  showed. There is no second command that repeats `set_loop`.

The panel asks for its page again only when the document, the symbol, the filter or the page
changes. Pictures are drawn by the CPU oracle for the frames in view, a few per repaint within
a time allowance, all framed on the symbol's box so they line up. It opens floating, as the
reference app's does, and docks like any panel.

Keyboard and assistive technology: each frame is a button with a name ("Frame 3: smile") and a
selected state for the instance's first frame; the arrow keys, Home and End move egui's focus
through the grid; Enter or Space picks; the pick is said in the status line. The selected
frame is marked by a heavier border and a filled caption, not by colour alone.

The name "Frame Picker" is two ordinary words for what the panel does, recorded in
`docs/feature-names.md`.

## Not in this slice

* **Animate files.** The XFL corpus has no file with an effect on a frame or a layer (checked:
  no `DOMFrame` or `DOMLayer` in it carries one), and Flash 8 to CS4 files predate the feature.
  The clean-room rule allows only what a specification or the corpus shows, so nothing is
  read yet. A corpus file with layer effects, made under fixture rule 3, unblocks it.
* A mark on the timeline row of a layer or span that has effects.
* Effects on a folder, applied to the layers in it as one.
* A keyframe's effects as curves in the Motion Editor.
* The Frame Picker: several panels at once, and pictures for the list of a symbol being edited
  in place.

## Consequences

* `Layer` and `Keyframe` each gain one defaulted field; `Keyframe::new` and `Layer::new` fill
  it, and both `PartialEq` impls name it.
* A layer with a blend mode or filters costs one offscreen group per frame drawn, as a movie
  clip with the same does.
* The HTML page's frame data grows by the four keys on layers that have effects, and by
  nothing elsewhere.
