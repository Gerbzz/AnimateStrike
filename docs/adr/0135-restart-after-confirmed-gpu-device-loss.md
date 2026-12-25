# ADR 0135: Restart after confirmed GPU device loss

* Status: proposed (2026-11-27)
* Relates to: ADR 0092, Part 1 (mid-session graphics failures), ADR 0105 (window-device submissions),
  ADR 0015 (autosave), ADR 0112 (document tabs), and the recovery extracted from PR #660

## Context

An eframe window can paint once more before it processes a close request. When wgpu has already
reported the window device lost, that paint can panic while creating a staging buffer. Unwinding
through the failed renderer can itself fail, before the existing close-and-reopen path takes over.

## Decision

* A confirmed window-device loss uses a fresh desktop process. Hold the latest tab snapshots
  across the call to the painter, so a panic there after a confirmed loss can use the same handoff.
  The device-lost callback publishes confirmation atomically so the panic hook can read it
  without waiting on the graphics-health mutex.
  Uncaptured errors, intentional device destruction and unrelated panics keep their existing
  paths. A stuck surface still closes and reopens in the same process. Before closing it applies the
  same checkpoint and saved-file fallback rules to the active tab and all parked tabs.
* Queue each dirty tab's snapshot on its own autosave worker and wait for the result. Report
  failures in the startup log. The replacement reopens saved files for clean tabs and for
  modified tabs without a usable recovery copy. The existing Recover window offers the copies
  that remain available after the original session releases its resources. A surviving
  document keeps its existing `.lock` file as a recovery marker, even if writing its
  description failed. The exclusive OS lock is released, so the replacement can offer the
  copy without offering files owned by live sessions. Restore verifies the SHA-256 binding
  between the native recovery document and its description before assigning a Save path.
  Missing or mismatched descriptions and older copies without a binding restore as untitled,
  so Save asks for a filename.
  Keep the active tab's completed, deferred Brush strokes (ADR 0129) with its snapshot. Only
  during handoff, replay them in order into the recovery copy using their captured editing
  context. Normal frames keep tracing asynchronously, and the replay needs neither the live
  app nor the background workers' results.
* Start the same executable with the CPU stage, preferring alternative window APIs. Wait for
  the parent's pipe to close before startup. After resolving the launch profile, acquire and
  release the OS lock for each available checkpoint before recovery discovery. Pipe closure
  alone gives no ordering guarantee for those locks. Both waits are bounded. On failure,
  leave the copies for a later launch. Other live sessions retain their ordinary protection.
  Allow one replacement per process chain. The original exits without unwinding the failed
  graphics stack.
* Use the installed launch profile and its validated root. Nightly replacements go through normal
  `craft-nightly` validation using the shared Launcher arguments. Keep the run's language, scale,
  theme and Stable control port. Only repeat safe view requests from
  `--open`. The Test Movie demo can reopen when no recovery copy is waiting. Place saved paths
  after the application delimiter, which stays in place after the bootstrap parses its own.
* A confirmed loss interrupts a screenshot with a nonzero exit and a retry diagnostic. Do
  not restart or replay a screenshot request. Hold the captured frame until the last paint
  completes and publish the PNG by replacing the destination atomically.
* Finish the original Nightly session before exit, even when spawning the replacement fails.
  Keep any previous interruption that the window has yet to show. The replacement takes the
  profile lease and starts its own session as usual.

## Consequences

If the replacement fails to start, finished recovery copies remain available for a manual
launch. A process that crashes before the handoff, or hangs in the graphics driver, is still
handled by the ordinary startup markers and periodic autosave. In-memory UI state and untitled
tabs without edits are not recreated.
