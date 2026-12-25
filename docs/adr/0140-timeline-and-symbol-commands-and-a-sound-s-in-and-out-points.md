# ADR 0140: Timeline and symbol commands, and a sound's in and out points

* Status: accepted (2026-11-28), built
* Relates to: ADR 0020 (audio layers), ADR 0039 (sound effects and the envelope editor),
  ADR 0016 and ADR 0030 (motion tweens and their paths), ADR 0049 (pinned anchors), ADR 0081
  (eases), ADR 0044 (symbols from several layers), ADR 0086 (sounds from Animate files),
  ADR 0120 (legacy `.fla`), ADR 0125 (the roadmap as a guideline; backlog items P-021 and
  P-022), issues #527, #517 and #502, outside PR #619

## Context

Two backlog items asked for commands artists coming from Animate reach for and don't find.

P-021: Reverse Frames, Distribute to Keyframes, Convert to Frame-by-Frame Animation, and a
symbol's layers put on the timeline and back. P-022: a keyframe's sound played from an in
point to an out point, set by handles in Edit Envelope, and Split Audio at the playhead.

Outside PR #619 attempted most of this inside one commit of twenty features that could not be
merged. Its sound fields were right and are kept. The rest had defects the roadmap listed:
Distribute to Keyframes deleted later keyframes, Reverse Frames rebuilt keyframes from a
hand-copied list of fields and dropped motion tweens, Split Audio lost the part before the cut
on a repeating sound, and the HTML export played sounds whole.

Three of these commands have no obvious single right answer, so the choices are written down.

## Decision

### A sound's in and out points

1. **Three numbers on the frame sound**, in frames of the sound at its own rate, so a point
   lands on a sample: `in_frames`, `out_frames` (none: the sound's end) and `offset_frames`
   (how far into its first play the sound starts). All default, so older files open as before
   and a whole sound writes nothing new.

2. **Nothing is sanitised on load; everything is read through `FrameSound::window`**, which
   keeps the part inside the sound whatever a file holds. Points that leave nothing make the
   sound silent, not an error.

3. **The mixer plays the part in place.** A `Voice` carries the part's first frame, its
   length and its lead. The decoded sound is never copied, so the cost of a trimmed sound is
   the cost of a whole one, and the WAV export, the video soundtrack, stage playback, Test
   Movie and scrubbing all honour the points, since they all mix the same voices. Resampled,
   a play's last sample is not blended with the sample after the out point.

4. **The HTML page gets the part with each frame sound** (`[in, out, offset]` in seconds, to
   the sample) and loops inside it. While there, a stream that does not loop now stops after
   its repeats on the page too, as the mixer plays it: a trimmed stream in a longer span would
   otherwise have looped.

5. **A custom envelope's times count from where the sound is first heard**, not from the
   sound's start. So when the in point moves, the points move the other way and each stays on
   the audio it was drawn over. Presets are shaped over the heard time as before.

6. **Animate files:** `inPoint44` and `outPoint44` are samples at 44.1 kHz whatever the
   sound's rate, as `mark44` is; the legacy format's frame record holds the same two numbers.
   Both importers read them. The corpus has one frame with points and none with points and an
   envelope together, so whether Animate counts a trimmed sound's envelope from the in point
   is not known; we read it as we play it (5) and will correct it when a file shows otherwise.

7. **Edit Envelope's time axis is the sound's own time** for the first play, so the handles
   sit on the samples they cut at, the part cut away stays in view (faint), and a handle can
   be dragged back out. Before, the lanes showed only what was heard, where a trimmed start
   would have had nowhere to be dragged back to.

### Split Audio

8. **Stream sounds only**, as the reference app. An Event sound plays on whatever its frames
   do; a keyframe at the playhead would not cut it. The command says so and names the fix.

9. **The movie sounds the same after the cut.** A sound played once is cut by its points: the
   first half's out point and the second half's in point are the cut, so each half is a sound
   of its own (lengthening the first half's span no longer reveals more of it).

10. **A sound that repeats or loops keeps repeating.** Its first half can't end part-way
    through a play by its points, so it is left as it is: its span ends it at the cut. The
    second half starts part-way into a play (`offset_frames`) with the repeats that were left,
    and its later plays still run from the in point to the out point. This is why the offset
    is a field of its own and not a moved in point.

11. **An effect is divided.** The envelope over the heard time is cut at the cut: each half
    gets its own points, with a point at the cut holding the volume there. A half never gets
    more than the sixteen points a sound may hold: the point at the cut is left out where
    nothing lies beyond it, since an envelope is level outside its points.

### Reverse Frames

12. **The chosen frames are mirrored in time**: afterwards frame `from + j` shows what frame
    `to − j` showed. This is not the reference app's result. It carries each keyframe's whole
    span along, so three keyframes followed by a long hold come out as the long hold first
    (#527). Here the frames after the range that only held its last keyframe go on holding
    whatever is last now. Selecting the whole hold moves it to the front, which is then what
    was asked.

13. **A tween is a way from one keyframe to the next, so mirrored it is the same way taken
    back**: the two keyframes change places and every ease is played backwards
    (`Easing::reversed`, `1 − e(1 − t)`: exact for all eases but a plug-in's sampled one,
    which becomes the curve through its samples). Shape hints change ends. A range that cuts a
    tween part-way grows to the keyframes at its ends; half a tween has no keyframes to swap.
    A tween from the range's last keyframe to one outside stays where it is and runs from the
    artwork that is there now.

14. **A motion tween is mirrored inside its own span** (`MotionTween::reversed`): curves
    mirrored with their eases, the path run the other way, pinned anchors kept on their
    anchors, a turning path's turn carried into the rotation curve. A range that touches a
    motion tween takes all of it.

15. **A keyframe moves whole**: label, sound and frame script go with the artwork, as when
    keyframes are dragged. A sound is not played backwards.

### Convert to Frame-by-Frame, Distribute to Keyframes

16. **The conversion reads every frame before it writes any**, through the evaluation the
    stage draws with (motion guide included), so eased and guided tweens come out as they
    looked. A tween the range touches is converted whole. At most 10,000 keyframes a command.

17. **Distribute to Keyframes never drops a keyframe.** It uses the frames its keyframe
    already spans and inserts only the ones missing, moving later keyframes right. What isn't
    selected stays on the first keyframe.

### A symbol's layers, and back

18. **Break Apart Symbol to Layers copies the symbol's timeline** with ids of its own into a
    folder above the instance's layer, from the frame its keyframe starts on, each object
    placed and coloured as the instance was. The symbol stays in the Library.

19. **What layers can't carry is named in the result**, not dropped in silence: the
    instance's filters and blend mode, which apply to the symbol as one picture. A motion
    tween under an evenly scaled and moved instance is placed exactly; turned, flipped or
    stretched, a turn between two keys is no longer a straight line in any property, so its
    keys are exact, the frames between close, and the result says so.

20. **Convert Layers to Symbol moves the layers** (their ids go with them) and leaves one
    layer with an instance at the origin, so nothing on the stage moves and the two commands
    undo each other.

## Consequences

* All of it is commands (`sound.set`, `sound.split`, `timeline.reverse_frames`,
  `timeline.convert_to_frame_by_frame`, `modify.distribute_to_keyframes`,
  `modify.break_apart_to_layers`, `modify.layers_to_symbol`), so it works from the CLI and
  the MCP server, and each is one undo step.
* An older build opening a file with trimmed sounds plays them whole.
* Lottie carries no sound; nothing to do there.

## Not in this slice

* Split Audio on Event sounds.
* Armatures inside a symbol broken apart to layers (refused, with the reason); a name and
  type window for Convert Layers to Symbol (it is named "Symbol n" and renamed in the
  Library).
* The rest of P-021: Distribute to Layers for raw shapes, copy and paste layers, comment and
  anchor labels, a loop range.
* A value accessor for `inPoint44` in craft-xfl (it has only "is present"); the importer reads
  the two attributes itself until that lands in craft-libs.
