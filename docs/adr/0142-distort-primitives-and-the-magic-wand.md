# ADR 0142: Distort, primitives that stay editable, and the Magic Wand

* Status: accepted (2026-11-28), built
* Relates to: ADR 0031 (merge drawing), ADR 0041 (the Selection tool on raw drawings: the
  provisional cut), ADR 0080 (Envelope), ADR 0109 (Modify › Shape), ADR 0125 (the roadmap as a
  guideline; backlog items P-020 and P-018), ADR 0136 (the Lasso), issues #555, #638, #531 and
  #538, outside PR #619

## Context

Five things were left of two backlog items: Advanced Smooth, Distort, the Rectangle Primitive
and Oval Primitive tools (P-020), and the Lasso's Polygon and Magic Wand modes (P-018). Outside
PR #619 tried three of them inside one commit of 16,000 lines. The roadmap's review of it said
what was wrong: its Magic Wand picked every shape of a near colour on a layer, where the
reference app's wand selects a joined area of colour in a bitmap that has been broken apart;
its Distort had no handles on the stage and moved gradients by an approximation it did not
mention.

Each of the five needed a decision that is hard to take back once files and scripts depend on
it. They are recorded together because they share their machinery: Distort is the Envelope's
session, the wand is the Lasso's cut, Polygon is the Lasso's command.

## Decision

### 1. A primitive is parameters that ride on a shape, live only while the outline is theirs

`Shape` gets `primitive: Option<Primitive>` (`Rect { w, h, radii }` or
`Oval { w, h, start, end, inner, closed }`), defaulted and left out of the file when absent, so
older files open unchanged and a file without primitives is byte for byte what it was.

The path stays the truth. Every renderer, exporter, tween, hit test and importer reads the
outline as before and knows nothing of primitives. The parameters count only through
`Shape::live_primitive`, which answers them when the shape is a drawing object, has no warp,
and its path **is** the outline the parameters draw (compared point for point, to a
ten-thousandth of the shape's size).

The alternative was to clear the field wherever an outline is edited. About fifty places build
a `Shape` from another with a new path (Subselection, Envelope, Smooth, merge, erase, Combine
Objects, shape tweens, the importers), and every later one would have to remember. A missed
one would leave Properties offering a corner radius for an outline that no longer has corners,
and the next edit there would silently throw the artist's reshaping away. Checking the outline
costs a few dozen comparisons when Properties draws one selected shape, and can't go stale.

What follows from it:

* Moving, scaling, rotating, skewing, recolouring and tweening a primitive keep it one (they
  change the element's transform or paint, not its path). Reshaping its outline by hand, bending
  it or breaking it apart makes it an ordinary shape, as in the reference app, without a
  question first: undo brings the primitive back.
* A primitive is always a drawing object. It never merges, whatever Object Drawing says.
* Radii are per corner, in the shape's own units, each held to half the shorter side. A
  negative radius turns the corner inwards. An oval's angles run clockwise on the screen from
  three o'clock; equal angles are the whole oval, whose outline with no hole is exactly the
  Oval tool's. The inner radius is a share of the radius up to 0.99 (commands take it as a
  percentage, 0 to 99).
* An open arc (Close path off, part of an oval) has a line and no fill, as in the reference
  app: opening an oval removes its fill and needs a stroke; closing it again does not bring the
  fill back.
* `modify.primitive` with no options only reads, and is no undo step.

### 2. Distort is the Envelope with four corners, and it is bilinear

`modify.distort` opens the Envelope's session (ADR 0080) with a mesh that has only its corners:
`envelope::quad_mesh` puts the sixteen control points evenly on the bilinear surface through
the four corners, and a bicubic patch with those points is exactly that surface. So Distort
inherits, untouched, what the Envelope already got right: moves bend the shapes as they were
when it opened (they never compound), a drag is one undo step, undo finds the frame that made
what is on the stage, and closing merges raw shapes where they lie.

Bilinear, not a perspective. Under the bilinear map every point keeps its share of the way
across and down the frame: the frame's own sides stay straight, a straight line inside it
becomes an exact parabola, and no frame is refused (a frame folded over itself still maps).
A perspective keeps lines straight but has no answer for a frame that isn't convex, and turns
curves into rational curves that Béziers only approximate. The public description of the
reference app's Distort (corners and sides move, adjoining edges realign, Shift tapers) fits
both; we take the one that is total and that the Envelope's tested code already computes.

**Gradients and bitmap fills: exact, or said.** A fill is placed by one matrix, and a bend is
not a matrix. While the frame is a parallelogram (to a hundredth of a stage unit) the whole
distortion is one affine map, and the fill is mapped by it exactly. For any other frame the
fill stays where it was on the stage, the command's result counts it (`fills_kept`, with
`exact: false`), and the window says so in the status bar when the drag ends. No "nearest
matrix" is applied: it would look right for a small taper and wrong for a large one, with
nothing to tell the artist which they have (AGENTS.md rule 15).

### 3. Advanced Smooth is Smooth with a choice of corners

`modify.smooth` takes `below` and `above` (degrees). A corner's angle is the one between the
segment arriving and the one leaving: 180° straight through, 0° a reversal. A corner is
smoothed when its angle is at most `below` or at least `above`; the others keep their place and
their handles, and are never merged away. With neither, every corner is smoothed, so plain
Smooth and every existing script are unchanged. `modify.advanced_smooth` and
`modify.advanced_straighten` are the same commands under the names the menu opens dialogs by.

### 4. The Magic Wand is the Lasso with a loop the bitmap draws

`raw.select_wand` works on the topmost filled shape under the click, which must be a raw shape
with a bitmap fill (a bitmap broken apart); anything else is refused with what to do. From the
clicked pixel it floods the bitmap through side-to-side neighbours whose red, green, blue and
alpha are each within the threshold (0 to 200, default 10) **of the clicked pixel**: comparing
with the seed, not with the neighbour, so a soft gradient can't lead the area across the whole
picture. Wholly transparent pixels are alike whatever colour they hide.

The area's outline is traced exactly along pixel edges (`trace::mask_outlines`: the existing
marching-squares tracer with the corners put back), thinned by the Smoothing asked for (0, 0.5,
1 or 2 bitmap pixels; square corners and straight edges survive any of them), mapped onto the
stage through the fill's own matrix, and given to the cut the Lasso uses
(`cmds_raw::select_cut`). The wand therefore selects the way the marquee and the Lasso do: a
provisional cut that heals on deselecting, Shift adds, an edit is one undo step.

Bounds, each with a message when it is reached: bitmaps up to 4096 × 4096 pixels (Trace
Bitmap's limit); at most 2,000,000 pixel edges in an area's outline; at most 10,000 points in
the loops handed to the cut. An outline over that is thinned twice as loosely, up to eight
times, and the result says what tolerance was used (`edge_tolerance`); the window repeats it.
In a tiled fill the area stays within the copy of the image clicked.

### 5. Polygon and the wand are modes of the Lasso

The Lasso's options choose **Lasso**, **Polygon** or **Magic Wand**, as the reference app
groups them, instead of two more tools in a bar that already has twenty-seven. Polygon sends
its corners to `raw.select_area`, so it needed no command of its own. The Lasso's result now
has `whole`: the shapes it selected whole because they could not be cut, which the window
reports.

## Consequences

* Headless reach is complete for all five: every option the window has is a command
  parameter (`docs/parity.md` marks the rows `yes`).
* Not built, and in the backlog (P-020, P-018): handles on the stage for a primitive's radius
  and angles; primitives read from Animate files (they open as ordinary shapes, as before);
  a live preview in the two Advanced dialogs; Distort's and Envelope's handles from the
  keyboard (the commands take every frame, so automation and scripts can do it today); the
  wand on bitmaps over 4096 × 4096.
* A file with primitives opened by an older AniCraft loses only the editability: the outline is
  in the path, and an unknown field is ignored.
* The primitive tools have no default shortcut: R and O are Rectangle and Oval, and the
  reference app's habit of one key cycling through a tool group is a decision for the tools
  panel as a whole (P-024).

## Measured

On the development machine (Windows 10, release-with-debug test profile):

* The wand on a 600 × 600 bitmap whose every other pixel is an island (one area with about
  360,000 pixel edges, the worst kind of outline): 0.24 s to flood, trace, thin to the point
  limit and cut, reported with the tolerance it had to use.
* `simplify_loop` on a 200,000-point loop uses a heap work list and no recursion.
* The engine's suite (910 tests, with the command fuzz over the new commands and four new
  hostile parameter sets) and the shell's (560) pass.
