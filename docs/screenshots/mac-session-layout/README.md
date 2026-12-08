# Mac session controls layout

A crowded Mac session keeps a readable transcript while its queued reports and plain draft
scroll within a controls viewport capped at half the pane height. Short controls retain their
natural height. The viewport starts at the bottom, with the composer actions available.

This is an independent layout change extracted from PR #846. It has no passage-comment or
message-format dependency. The transcript's current `FollowsEnd` and `TranscriptPlace` behavior
is retained. The viewport applies only on macOS; iPhone and Linux layout are unchanged.
There is no Basecamp todo for this external contribution.

## Screenshot fixture

`QueuedComposerLayoutTests` hosts the real SwiftUI session in an AppKit window using in-memory
machine/events fixtures, ten queued agent reports, and a twelve-line plain draft. It runs no
provider or live daemon. Each run uses a unique session draft key and removes that test draft.
The same fixture also captures a normal-size crowded session and a short composer.

`before/` captures production source from main at `f7cacd3e12ea8ce60f09ac9609d069b8547fd1cd`,
with only the screenshot fixture added. `after/` captures the layout change with that same fixture.
No installed application, daemon, or configuration was replaced.

| Fixture | Main | Layout change |
| --- | --- | --- |
| Narrow crowded, 442 x 470 pt | [Before](before/crowded-442x470.png) | [After](after/crowded-442x470.png) |
| Normal crowded, 900 x 700 pt | [Before](before/crowded-900x700.png) | [After](after/crowded-900x700.png) |
| Short composer, 900 x 700 pt | [Before](before/short-900x700.png) | [After](after/short-900x700.png) |
| Queue with short draft, 900 x 900 pt | [Before](before/queue-short-900x900.png) | [After](after/queue-short-900x900.png) |

## Reproduce

Build current FFI bindings using `apple/scripts/build-ffi.sh aarch64-apple-darwin`.
Then, with an absolute screenshot output directory that already exists:

```sh
HERDER_SCREENSHOT_DIR=/absolute/output/directory \
  swift test --disable-index-store --package-path apple/HerderKit \
  --scratch-path /absolute/isolated/swift-build --jobs 4 --filter QueuedComposerLayoutTests
```

For a baseline, use main production source with the identical test harness. The regression
assertions deliberately remain enabled during baseline capture; PNGs are exported before the
layout assertions run.

## Local verification (2026-12-08)

Native captures were reviewed visually on macOS 26.7.3, Xcode 26.6, Swift 6.3.3. Both captures
used the same rendered fixture and freshly generated main FFI bindings (including `ArtifactVersion`),
with an isolated Mac test-library copy and a separate Swift build directory.

| Fixture | Main transcript height | Changed transcript height |
| --- | ---: | ---: |
| Crowded, 442 x 470 pt | 0 pt | 121 pt |
| Crowded, 900 x 700 pt | 134 pt | 260 pt |
| Short composer, 900 x 700 pt | 462 pt | 462 pt |
| Queue with short draft, 900 x 900 pt | 493 pt | 491 pt |

The new suite passes all three test functions (four cases), including persisted draft text,
queue preservation, the half-pane viewport bound, and scrolling the queue beyond its visible
rows. The queue check sends a complete continuous gesture (began, changed, ended).
The two crowded main cases fail as intended, with three assertion issues. The short
main cases pass. `QueueTests`, `PromptDraftsTests`, `ScrollDeferralTests`, and
`SidewaysScrollTests` pass all 16 tests, with the queue integration using the fake daemon.
The screen registry checker and `git diff --check` also pass.

The existing broad `TranscriptScrollTests` run is **not green** on this machine. Ten tests
passed before the trackpad flick test reported six issues; the subsequent coordinator scroll
loop stopped making progress and the runner was terminated after capturing a process sample.
The focused `aTrackpadFlickUpFromTheEndMovesAsFarAsFlickedAndStaysDrawn` test also fails on
unchanged main at `TranscriptScrollTests.swift:259` (both cases, 16 issues, 105 seconds).
This establishes a main baseline failure, rather than a clean full-scroll-suite gate.
No transcript tracking logic or existing scroll tests were changed to conceal it.

Local debug FFI linking emits deployment-version warnings (some C objects built for macOS
26.5, linked for 26.0), and main has existing Swift concurrency warnings. These are test
artifacts, not distributed app binaries. Full workspace Rust checks and iOS/Linux builds
were not rerun for this Mac-only Swift layout extraction.
