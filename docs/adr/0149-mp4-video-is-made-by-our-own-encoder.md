# ADR 0149: MP4 video is made by our own encoder

* Status: accepted (2026-12-28)
* Relates to: ADR 0020 (sound), ADR 0036 (the web build), ADR 0060 (Publish: progress and
  Cancel), ADR 0116 (video import, unchanged), ADR 0124 (automation roots),
  `docs/legal/compliance.md` section 4, user issues #752 and #1064

## Context

Export Video starts the user's own ffmpeg. An animator who hasn't installed it can't make a
video at all, and an ffmpeg without libx264 can't make an MP4, the file most video sites and
players expect (#1064).

ffmpeg was kept outside because H.264 and AAC are in patent pools, and `compliance.md` said
never to bundle encoders for them. Since then craft-libs has gained our own H.264 encoder
(`craft-video`), AAC encoder (`craft-audio`) and MP4 writer (`craft-media`): Rust, written from
the public specifications, without `unsafe` or a third-party codec library.

## Decision

This record sets the policy and the design. The encoder arrives in its own pull request (#1073);
until that merges, every video export still starts ffmpeg.

1. **AniCraft may ship H.264 and AAC encoders.** Approved by the project owner, 2026-12-28.
   This replaces "never bundle encoders for patent-pool codecs" for these two encoders only.
   Writing the code ourselves settles its copyright, not the patents: whoever distributes a
   build is responsible for any patent-pool licence it needs. This record doesn't say that one
   is held, or that none is needed.
2. **MP4, M4V and MOV use the built-in encoder**: H.264 High at CRF 14 with a keyframe at least
   every 2 seconds, and AAC at 192 kbit/s, 48 kHz stereo. Every build has it; there is no
   switch to leave it out. The encoder settings of #752 (quality, bitrate limit, keyframes,
   profile) apply to it as far as it has them.
3. **ffmpeg stays as a fallback for these files**, with x264 at CRF 18 as before, in three
   cases: the caller names a program with the `ffmpeg` parameter, the video is larger or faster
   than our encoder takes at its quality (it must fit H.264 level 6.2 with a cautious guess of
   the bitrate: at CRF 14, 4K fits up to at least 120 frames a second), or a setting asks for what our encoder doesn't have (4:2:2 or
   4:4:4 colour, their profiles, lossless, or a quality and a bitrate limit together). In the
   last two cases, without an ffmpeg, the export is refused before rendering and says what to
   change. No setting is ignored silently. `ANICRAFT_FFMPEG` alone doesn't choose the
   fallback, because people set it for WebM. The result names the encoder that ran.
4. **A failure of the built-in encoder is reported**, never retried with ffmpeg: a quiet retry
   would hide our bugs and make the output depend on what is installed.
5. **MP4 colour is BT.709, limited range, converted and tagged** on both routes. The ffmpeg
   arguments named neither before, so players had to guess.
6. **New video exports default to MP4**, which works on a fresh install. Saved Publish settings
   keep the file name they have.
7. **WebM still uses the user's ffmpeg**, and **video import is unchanged**: ADR 0116's rule
   that no video decoder enters AniCraft stands. Tests that compare pictures decode with ffmpeg
   where there is one.

## Consequences

* An MP4 within our encoder's limits and settings needs nothing installed, from the
  window, the command line or an assistant. Any other needs ffmpeg.
* The same CRF number means different things in the two encoders, so a fallback file differs in
  size and quality from a built-in one.
* Exported MP4 colours can shift slightly from earlier versions, to the tagged, defined ones.
* A distributor that must leave the encoders out has to patch the build. A Cargo feature can be
  added when one asks.
* Counsel's review of the patent section, already open in `compliance.md`, now also covers
  shipping these encoders.

## Rejected

* **Bundling ffmpeg with libx264**: x264 is GPL, and every platform's package would carry and
  update another program.
* **Royalty-free codecs only** (WebM without ffmpeg): it doesn't give the MP4 people ask for. It
  can still be added.
* **Opus sound in MP4**, to leave AAC out: some players don't play it.
* **Dropping ffmpeg for MP4**: it would take away very fast large videos and a caller's choice
  of encoder.
* **The web editor, now**: the encoder compiles for WebAssembly, but its speed and memory use in
  a browser are unmeasured.
