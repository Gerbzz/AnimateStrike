# ADR 0144: Array previews and native output

* Status: proposed for PR #660
* Relates to: ADR 0003 (native format), ADR 0015 (recovery), ADR 0016 and ADR 0030
  (Motion Tweens and paths), ADR 0083 (retiming), ADR 0098 (versioning by need),
  and the [Array design brief](../array-panel-design.md).

## Context

Artists can arrange one selected Symbol instance on the active layer and interpolate its
properties across the arrangement. The spatial modes are Linear, Grid, and Radial. Radial
supports a Circle and an open Spiral with radius and centre drift. Property stops can vary
transforms, colour effects, and supported filters. The same settings can produce an editable
timeline animation for supported layouts.

## Committed artwork and file format

* **Spatial output.** `array.create` moves the selected instance to the first sample and
  retains its element ID. The remaining samples are ordinary instances with new element
  IDs, each with its evaluated transform, colour effect and filter stack. By default every
  instance references the source Symbol. The existing document model represents the entire
  result, so spatial commit adds no Array object or native format requirement.
* **Independent definitions.** Create Unique Symbols is an optional spatial output. It
  copies the source definition for every sample, including the first, using the Library's
  existing duplication rules. The copies have fresh local identities, use numbered names
  in the source folder, and continue to share nested Symbol references and assets. The
  original definition keeps its linkage class and remains available to other instances.
  Sharing is the default so one Library edit can update all copies and a large Array does
  not duplicate its source timeline by default.
* **Timeline output.** Linear can write Classic Tweens at compatible authored stops, or
  Hold Keyframes at the sampled spatial poses. Circle and Spiral each write one native
  Motion Tween with an editable cubic path and property tracks. The outputs use the
  original instance identity and Symbol definition. Conversion requires a compatible
  exposure at the playhead on an unlocked normal layer, and checks the destination for
  occupied frames and stop or sample collisions before replacing the exposure. Later
  content keeps its frame numbers.
* **Extended Motion Tween options.** Radial conversion enables `exact_path_affine` so
  a generated path can translate or turn a source basis directly when the active tracks
  allow it. This preserves source shear and reflections that property decomposition and
  limits can change. Ordinary Motion Tweens keep their established evaluation. An eased
  Circle additionally uses `path_timing` for normalized arc-length progress. A Spiral
  uses it to map eased angular progress to distance along the fitted path. Explicit
  timing can also carry signed rotation independent of the authored Rotation track.
  A linearly paced Circle can need `exact_path_affine` alone.
* **Extending an explicitly timed path.** The former endpoint stays pinned to its frame.
  `path_timing.end_frame` records that pin as the end of the original explicit pacing
  and turn. Appended legs use their own X/Y keys for timing, so repeated extensions keep
  the poses on the original leg.
* **Version by need.** The `.anicraft` writer chooses the lowest version that preserves
  every feature in the document. The scan includes all scene and Library Symbol timelines,
  including definitions referenced through other Symbols.
  * **v6** is required when a saved tween has `path_timing.end_frame`. A v5 reader would
    otherwise ignore the boundary and apply explicit timing over the extended range,
    changing the original animation. The v6 envelope makes v5 readers refuse the file
    with a version error.
  * **v5** is sufficient for `path_timing` without that boundary or `exact_path_affine`.
  * **v4** is required for mixed armatures when neither motion feature needs a later version.
  * **v3** is the base format, including ordinary motion paths.

  Straighten Path clears `path_timing` and its boundary along with the path. The tween
  keeps its affine opt-in for a later path.

## Preview, history and interruption

The editor previews from a snapshot of the source artwork and selection inside one engine
gesture. The working document can hold temporary baked instances for display. The committed
document snapshot stays available for dirty-state checks, autosave and graphics recovery.
The draft's layout, settings and history live in the editor session, outside the native file.
The Library gains unique definitions only at commit.

While Array mode is active, Edit Undo and Redo operate on draft settings, including the
layout, property stops, selected stop and output choice. Repeated changes during a drag or
text edit are grouped when the edit finishes. Cancel, Escape or choosing None reverts the
engine gesture and restores the original artwork and selection without recording a document
step. A cancelled draft can be reopened for the same source with a fresh preview history.

When Commit changes the document, it records one history entry for the artwork or animation
and any new Symbol definitions. Unique or timeline output replays from the source snapshot.
Validation failure keeps the preview available. Document Undo and Redo restore the committed
results.
When quitting with a live preview, the editor offers Apply, Discard or Keep Editing before
the ordinary unsaved-document prompt. A crash or graphics restart can recover committed
document edits through the normal recovery flow. The Array draft and preview history are
lost when the process ends.

## Bounds and preview cost

`MAX_ARRAY_INSTANCES` is 500 total instances including the original. Linear and Radial
spatial counts must be in `1..=500`. Grid requires positive rows and columns and checks
their product against 500 using saturating multiplication before generating any instances.
Linear Hold Keyframes has the same sample cap. Classic and Motion Tween outputs are driven
by native keys and path bounds independently of the spatial count. Spiral fitting allows up
to 256 curved cubic segments and a straight continuation after the radius reaches zero.
Coordinate, frame and timing-map bounds still apply.

The instance cap bounds the work added by one edit. A Symbol may itself contain complex
artwork and filters, so the cap alone gives no frame-time guarantee. Eligible geometry-only
drags reuse the current instances and update their translations. Other edits replay from
the source. Some filtered Linear previews reuse provisional pictures while exact tiles are
prepared. This path has its own limits on display items, patch dimensions and total pixels,
and the stage uses normal rendering when those limits or eligibility checks rule it out.

## Alternatives and consequences

An Array could remain a live procedural object and expose its spacing and stops after
commit. That would require a new document object with evaluation, editing and export
semantics. Baking into native instances and tweens instead gives the result the existing
Library, timeline, editing and export behavior. Once committed, layout-wide adjustments
require a new Array or ordinary artwork edits.

Path Array and Grid-to-Timeline conversion are deferred, as are staggered exposures for
multiple instances and a separate path-timing editor. Radial Distribution accepts monotonic
eases. Back, Bounce and Elastic are refused for that family. Timeline conversion also
refuses property combinations it cannot preserve, including some animated scales that cross
zero and some pivot and filter changes. Property easing edits reject requests that include
an X or Y segment governed by explicit path timing. Other properties and position segments
on untimed extensions can still be eased. A split is refused when carrying explicit path turn
into the tail would put a Rotation key outside its allowed range. The same check applies to
frame-range edits that split a tween. Explicit path timing still has editing edge cases.
Non-uniform or reflected placement can change the evaluated pacing or turn. Splitting an
inward Spiral while it is stationary at zero radius can lose its remaining path-driven rotation.
