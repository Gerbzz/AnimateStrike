# ADR 0146: Opening Lottie animations, and what Rive would need

* Status: accepted (2026-12-04) for stages 1 and 2; stages 3 and 4 open. Proposed 2026-12-03
* Relates to: ADR 0089 (Lottie export with keyframes and eases), ADR 0016 (motion tweens),
  ADR 0081 (ease presets and custom eases), ADR 0113 (parent layers), ADR 0070 (soft masks),
  ADR 0021 (SVG import: report what can't come across), ADR 0125 (the roadmap as a guideline),
  backlog P-062 and P-063

## Context

Artists asked to bring Lottie animations into AniCraft, not only to export them (a user request
for Lottie in particular; Rive was asked about too). The reference app opens neither, so this is
beyond parity, like data tables (ADR 0118).

What we have:

* **craft-libs' `craft-lottie`** (already a dependency of `crates/render` for export, ADR 0089)
  reads Lottie JSON and dotLottie containers into the lottie-spec 1.0 object model within
  `Limits`, with animated properties, keyframes, ease tangents, Bezier paths and gradients. It
  was written from the public lottie-spec schema and format documentation. Mapping the model
  onto an application's document is, by its own description, the application's work.
* **Rive** files (`.riv`) are a binary format: a header, a table of contents of property keys
  and a stream of objects (artboards, shapes, bones, animations, state machines). The format is
  described publicly by its maker and its official runtimes are MIT-licensed, but craft-libs has
  no reader, and AGENTS.md rule 9 puts a reusable parser in craft-libs first. Rive's model also
  centres on things AniCraft has differently or not at all: state machines with inputs, blend
  states, constraints, meshes driven by bones, and runtime data binding.

## Decision

### Lottie: a new importer, `crates/lottie` (L2)

`anicraft-lottie` maps `craft_lottie::Animation` onto `anicraft_doc::Document`, beside
`crates/svg` and `crates/xfl` (L2: it depends on `doc`, `geom` and `craft-lottie`). `file.open`
opens `.json` and `.lottie` files as new documents, and `file.import_to_library` brings one in as
a graphic symbol. Paths go through `engine::vfs` and `access::check`, as every importer's do.

**What maps, and how** (each line is an editing structure, not a picture of the result):

| Lottie | AniCraft |
|---|---|
| `w`, `h`, `fr`, `ip`..`op` | stage size, frame rate, frame count |
| a layer (topmost first) | a layer, in the same order; `nm` its name; `hd` hidden; `ip`/`op` the frames it shows (blank keyframes outside) |
| a shape layer's items: groups, `rc`, `el`, `sr`, `sh` | a graphic symbol holding the layer's artwork as drawing objects (one per group with its own fill and stroke), with each group's `tr` as its transform |
| `fl`, `st` (solid), `gf`, `gs` | fills and strokes, linear and radial gradients with stops; width, caps, joins, miter, dashes |
| the layer transform `ks` (anchor, position, scale, rotation, opacity, skew) | the symbol instance's transform point, transform and alpha, animated by a **motion tween** whose property keys are the Lottie keys |
| key eases (`o`/`i` tangents), holds (`h`) | custom eases per property (ADR 0081), hold keys |
| spatial tangents on position (`to`/`ti`) | the motion path's curve (ADR 0030) |
| animated paths (`sh` keys with the same vertex count) | a shape tween per segment, with its ease |
| `parent` | parent layers (ADR 0113); a null layer (`ty` 3) becomes an empty parent layer |
| precompositions (`ty` 0 with an asset) | graphic symbols with their own timeline, looping as the layer's time allows; `tm` (time remap) as Single Frame keys where it holds, else baked |
| solid layers (`ty` 1) | a rectangle in a symbol |
| image layers and embedded images (`data:` URIs) | Library bitmaps |
| track mattes (`tt`, `td`, `tp`) | mask layers (alpha mattes) and soft masks (ADR 0070: luminance, inverted) |
| `bm` | blend modes on the instance |
| markers | frame labels |

**What doesn't map is baked or reported, never guessed silently** (ADR 0021's rule): trim paths,
repeaters, merge paths, pucker and bloat, twist, zig-zag, offset paths and round corners on
animated shapes are evaluated per frame into frame-by-frame artwork for the layer, named in the
import report; expressions (`x`) keep their keyed values and are reported; text layers come in
as text blocks when the font is present and as outlines from `chars` otherwise, reported; 3D
layers (`ddd`), layer effects and masks other than add/subtract are reported. A file over the
limits is refused with the limit it passed.

**Round trip.** A file AniCraft exported (ADR 0089) and opened again keeps its layers, keys and
eases: export and import are tested as a pair, on the export tests' documents.

**Staged.** (1) Static artwork: shape layers, groups, fills and strokes, solids, stage and
timing, the import report. (2) Layer transforms as motion tweens with eases and holds; parents
and nulls. (3) Animated paths as shape tweens; precomps as symbols; mattes. (4) What is baked:
trim paths, repeaters and the rest; images; text. Each stage is a PR with its tests: a corpus of
self-authored Lottie files (written by hand from the public specification, as ADR 0035's XFL
corpus) and a hostile-input sweep like the other importers'.

### Rive: held

Rive needs, first, a bounded `.riv` reader in craft-libs written from the maker's public format
description (a craft-libs issue and RFC, not an AniCraft PR), and second, a product decision on
what a state machine becomes in AniCraft (scripts and frame labels, as ADR 0024's button events
do, or nothing). Until both, P-063 is held: we don't ship a partial Rive import that drops the
interactivity Rive files exist for.

### What the first PR does

Stages 1 and 2, opened through `file.open` (`.json` whose text starts as a Lottie document, and
`.lottie`): shape layers, groups, rectangles, ellipses, stars, polygons and paths with solid
fills, strokes and gradient fills; solid layers; precompositions as graphic symbols; in and out
points; and each layer transform as a motion tween, one property track per animated property,
each key's ease as a custom cubic ease and a hold as a key on the frame before the next.
Parenting and null layers are composed into the child's transform rather than becoming parent
layers (a parent that changes over time is not yet a parent layer feature, ADR 0113). Left for
later stages and named in the report: animated paths, mattes, images, text, effects, masks,
expressions, curved motion paths, animated anchors and skew, gradient strokes, trim paths and
the other modifiers. `file.import_to_library` and the export round-trip test are not in it.

## Consequences

* Lottie becomes a format AniCraft can open and edit, not only write, and the export gets a
  round-trip test it lacks today.
* `crates/lottie` adds a crate row to AGENTS.md's workspace map and `LAYERS`.
* Rive stays out until a reader exists in craft-libs and the state-machine question is answered.

## Alternatives considered

* **Bake everything per frame.** Simplest and exact, but an artist gets a timeline of hundreds of
  keyframes they can't edit. Kept only for what has no AniCraft equivalent.
* **Import into `crates/render`, next to the export.** The renderer is not an importer; the
  layering keeps importers in their own crates (as SVG and XFL are).
* **A Lottie reader of our own.** craft-libs already has one, used by our export.
