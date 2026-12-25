# Development

## Build, run, test

```sh
cargo build                                   # app + CLI (debug)
cargo run                                     # desktop app with the sample
cargo run -- --screenshot shots/now.png       # draw ~120 frames, save the window, exit
cargo run -- --open <panel> --screenshot x.png  # palette|shortcuts|files|tabs|confirm|selection|transform|points|pen|frames|span|bucket|sound|tlzoom|tlwide|prefs|licenses|zoom|editmultiple|edittransform|onionsymbol
cargo run -- --theme high-contrast --scale 200 --screenshot x.png  # a palette and interface scale for one run (not saved)
cargo test                                    # every crate
cargo clippy --all-targets -- -D warnings
cargo deny check licenses bans sources
cargo run --release -p anicraft-cli -- bench  # performance probe
```

Fonts: builds embed Inter, JetBrains Mono, Noto Sans Georgian (the interface offers Georgian only then) and Noto Sans Hebrew (so Hebrew letters draw; not an interface language yet) when `CRAFT_FONTS_DIR` points at a craft-fonts
checkout, or when one is found next to the repository (ADR 0005). Otherwise they use the
built-in fallback fonts.

Sound output (ADR 0020) uses `cpal`, which builds against ALSA on Linux. Install
`libasound2-dev` and `pkg-config` (Debian/Ubuntu), `alsa-lib-devel` (Fedora) or `alsa-lib`
(Arch). On FreeBSD, run a PulseAudio-compatible server in the user session. `cargo build --no-default-features` leaves sound output out (playback is
silent; import, waveforms and audio export still work). Tests never open an audio device.

### Native UI verification

Use the same executable for native screenshots and interactive review that the reviewer will
launch. For the standard Windows debug build, run `cargo build --locked --bin anicraft` from
the checkout and launch `target/debug/anicraft.exe` explicitly. Confirm Cargo completed
successfully and record the resolved executable path with the review results.

If Windows reports `Access is denied` while replacing `target/debug/anicraft.exe`, the file
can still be an older build. Check running AniCraft processes by executable path.

```powershell
Get-CimInstance Win32_Process -Filter "Name = 'anicraft.exe'" | Select-Object ProcessId,ExecutablePath
```

Save any open work and close the instance using that path normally. Rebuild and verify a fresh
launch from the standard path before reporting the UI check as passed.

### The user guide

The user guide is Markdown in `docs/guide/` (ADR 0069); `crates/guide` bundles it as HTML for
Help › User Guide, and `cargo run -p anicraft-cli -- guide --out <folder>` writes the pages.
`cargo test` checks every link, anchor and picture and that every chapter is reachable from
`index.md`; a new chapter needs its line in `PAGES` (`crates/guide/src/lib.rs`) and a link
from the contents. The command and shortcut references in `docs/guide/reference/` are
generated: when a command or a default key changes, a test fails until you run

```sh
ANICRAFT_BLESS_GUIDE=1 cargo test -p anicraft guide_reference
```

and commit the result. The pictures come from `scripts/guide-shots.sh` (or `.ps1`), which runs
`--screenshot --open <state> --shot-width 1100`; look at each one before committing it.

### GPU stage

The stage draws on the graphics card by default (ADR 0032; the shell's `gpu-stage` feature is
on by default, and the CPU draws when there is no usable card). For a CPU-only shell:
`cargo run --no-default-features --features sound-output`; to compare at run time,
`ANICRAFT_STAGE_RENDERER=cpu|gpu`. The `anicraft-gpu` crate builds and tests in every build:
its parity tests run on the graphics card, else on a software adapter (lavapipe; WARP fails the self-test, ADR 0032), and
skip without either; `ANICRAFT_TEST_GPU=software` forces the software adapter and
`WGPU_BACKEND=dx12|vulkan|metal` picks the backend. `cargo run --release -p anicraft-gpu
--example gpu_bench` prints timings and parity.

## Test corpora

Real files are the importers' best oracles. Large or third-party ones never go into this
repository: they are fetched at pinned versions and checked against sha256 manifests. Every
corpus file follows the fixture rules of the Craft clean-room standard (§4, summarised under
*Contributing corpus files* below).

| Where | What | Source and licence | Pinned by |
|---|---|---|---|
| `crates/xfl/tests/corpus/` | XFL packages written by hand from public descriptions of the format, one per area, with golden renders in the engine's tests (ADR 0035) | ours, committed (MIT OR Apache-2.0) | the repository |
| `ANICRAFT_FLA_CORPUS=<folder>` | EDAP Tools' public sample rigs and templates, as Flash 8–CS4 binary `.fla` and as Animate `.fla` (ADR 0120) | EDAP Tools, CC BY-NC-SA 3.0: never committed, fetched from their URLs | `crates/fla/tests/corpus.tsv` (URL and sha256 per file) |
| [storytold/anicraft-corpus](https://github.com/storytold/anicraft-corpus) `animate/` | Documents Animate saved, built from scratch by our generator script: motion tweens, classic eases, shape tweens (P-023 first), each with an `expect.json` of what the script built | ours (MIT OR Apache-2.0) | its `SHA256SUMS`; AniCraft's pin comes with the first tests |

```sh
scripts/fetch-fla-corpus.sh <folder>                 # download, check each sha256, unpack
ANICRAFT_FLA_CORPUS=<folder> cargo test -p anicraft-fla
```

The fetched corpora are opt-in locally: their tests run only when their folder is given, so a
plain `cargo test` neither downloads nor needs them. Before you finish a change to `crates/fla`,
`crates/xfl` or `crates/flamedia`, run the tests with the corpus.

### Contributing corpus files

* **What may go in** (clean-room standard, §4): a file we generate with a committed script from
  our own inputs; a file others published for their own purposes, from its original source
  (committed only when its licence is on the licence list, otherwise listed in a manifest with
  its pinned URL, sha256 and licence and fetched by the tests); or a file a person made with an
  app they hold a licence for, owns and releases under a listed licence, with no third-party
  assets (fonts, stock media, presets, templates) and no personal data. Nothing else, and never
  a file from someone's disk that isn't one of these.
* **Provenance in the same change**: source (URL and version, or script and inputs, or maker),
  licence and how it was obtained, in the manifest or `ATTRIBUTION.md`.
* **Files made in Animate** go in [storytold/anicraft-corpus](https://github.com/storytold/anicraft-corpus),
  never in this repository: add a case to its generator (`tools/animate-jsfl/generate.jsfl`),
  and a person on the team runs it in Animate and commits the output with its manifest. Agents
  write and review the generator but never run it or operate Animate (clean-room standard, §2
  and §4.3). We don't ask anyone else to make files for the project.
* **What tests may check**: what a file holds and what its maker set (an `expect.json` is the
  generator's own inputs). Animate's rendered pictures are for people to compare by eye: no test
  compares pixels with them or fits anything to them until craft-contrib decides how
  measurements from a proprietary app's output may be used (clean-room standard, §2.3).
* **Small files**: a 320 × 180 stage, a few layers, a few seconds; no file the tests don't read.
* **Pins only move forward in a reviewed PR**, and the corpus repository never rewrites
  history, so every old pin stays fetchable.

## CI

Every workflow calls the suite's shared workflows in `storytold/craft-common-actions`, which
start each job with Harden-Runner and pin actions by SHA.

| Workflow | Runs on | When | What |
|---|---|---|---|
| `ci.yml` (CI) | Ubuntu 24.04 (lavapipe for GPU tests) | every PR, every push to `main` | `cargo test --workspace`, clippy |
| `platforms.yml` (CI (macOS, Windows), ADR 0067) | `macos-latest` (arm64), `windows-latest` (x64) | PRs and pushes to `main` that change more than docs, Markdown or other workflows | `cargo build`, `cargo test --no-fail-fast`, clippy, for the workspace |
| `web.yml` | Ubuntu | every PR, every push to `main` | wasm32 build, the engine's tests in Node, the web bundle |
| `freebsd.yml`, `windows-arm64.yml` | FreeBSD VM, Windows ARM64 | nightly / weekly, packaging changes | build and tests; ARM64 MSI install |
| `sonarcloud.yml`, CodeQL default setup | Ubuntu | every PR | coverage and static analysis |

Measured job times (wall clock, from the job's start to its end):

| Job | 2026-11-12, PR #190 |
|---|---|
| Linux gate (`ci.yml`, warm cache) | 6 m 24 s |
| macOS arm64 leg (first run, no cache) | 16 m 33 s: build 7.5 min, test build 6.0, tests 1.3, clippy 1.2 |
| Windows x64 leg (first run, no cache) | 28 m 02 s: build 12.0 min, test build 11.1, tests 4.0, clippy 1.8 |

The macOS and Windows legs run in parallel with the Linux gate, so a code PR takes about as
long as the Windows leg and about 45 more runner-minutes cold (ADR 0067 › Costs).

A superseded PR run is cancelled (each workflow has its own `concurrency` group, so one never
cancels another); pushes to `main` always run to the end and are the only runs that write the
dependency caches, so a PR's first run reuses `main`'s. To start the platform legs by hand:
`gh workflow run platforms.yml --ref <branch>`.

## Build footprint (biased for disk space, then time)

Measured on Windows, 32 threads, offline, from an empty target directory:

| | Before (2026-10-28) | Now |
|---|---|---|
| Debug build of the workspace | 6.5–6.9 GB in `target/` (3.0 GB of it the incremental cache) | **1.04 GB** (1.08 GB with all test binaries; 1.33 GB with build + tests + clippy, measured after a clean) |
| Fresh build time | ~60 s | **44 s** (tests then add 3 s) |
| Rebuild after editing a UI file | ~2 s (incremental) | **3.8 s** |
| Rebuild after editing an engine file | ~3 s | **6.0 s** |
| Debug `anicraft.exe` | 21 MB + 200 MB PDB | 21 MB + small line-table PDB |

What does it (in `Cargo.toml`):

| Setting | Effect |
|---|---|
| `profile.dev.debug = "line-tables-only"` | Panics and backtraces keep file:line; full variable info (most of the PDB/DWARF size) is gone. Also avoids MSVC's PDB limit (LNK1140). Use `debug = true` locally when you need a debugger session. |
| `profile.dev.incremental = false` | The incremental cache was ~3 GB for our crates. They rebuild from scratch in seconds. |
| `profile.dev.package."*"`: `opt-level = 2, debug = false` | Dependencies are optimized once (a fast app even in debug) and carry no debug info. |
| `profile.dev.build-override`: `opt-level = 0, debug = false` | Build scripts and proc-macros compile fast and small. |
| `profile.release.strip = "debuginfo"` | Smaller release binaries. |
| eframe without default features | Drops `links` (url/idna/ICU Unicode tables) and the web-only screen-reader shim. |

House rules:

* **One target directory.** Never point agents or scripts at a second `CARGO_TARGET_DIR`: each
  copy is another full build (1+ GB now, 3–7 GB before).
* After changing profiles or dependency features, run `cargo clean` once, so the old artifacts
  don't sit next to the new ones. Close the app first: Windows can't delete a running exe.
* Clean up temporary measurement directories with `cargo clean --target-dir <dir>`.
