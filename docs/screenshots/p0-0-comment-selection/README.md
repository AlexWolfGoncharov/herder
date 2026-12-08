# Selected-passage comments

The eight Apple captures were regenerated on 2026-12-08 from the reconstructed
feature (`2f170cc1`) over main `f7cacd3e`, using the isolated native test cache.
They use main's unbounded composer layout, without the separately reviewed session
layout change. All are macOS view captures with synthetic data, not iPhone captures.

The `passage-after-return-{end,earlier}.png` captures use `PassageSelectionTests`
at 680 × 900 points. They show Enter adding a comment while following the end or
reading earlier. The other six Apple images use `PassageCommentScreenshotTests`.

The GTK capture was regenerated on 2026-12-08 from the feature-only tree
(`45c6e550`) over main `f7cacd3e`, using the GTK session test under Xvfb with
synthetic data. It includes no Linux prompt-draft isolation changes.

- `passage-comments-{390,680}-{light,dark}.png`: the shared Apple views rendered by
  `PassageCommentScreenshotTests` on macOS at narrow and desktop widths. These are view
  snapshots, not iOS Simulator captures.
- `passage-comments-mac-{one-line,multiline}.png`: the actual selection text view and its
  SwiftUI child-window overlay, composited at their window coordinates. The test checks that
  the control is below the selection's last line and accepts hits outside the text view.
- `passage-comments-linux.png`: the GTK session after selecting an assistant passage,
  opening Comment on Selection, entering feedback, and adding it to the composer.

Regenerate the Apple snapshots:

```sh
HERDER_SCREENSHOT_DIR="$PWD/docs/screenshots/p0-0-comment-selection" \
  swift test --package-path apple/HerderKit --no-parallel --filter 'PassageCommentScreenshotTests|PassageSelectionTests'
```

Regenerate the GTK snapshot on Linux with GTK 4, libadwaita and Xvfb installed:

```sh
HERDER_SCREENSHOT_DIR="$PWD/docs/screenshots/p0-0-comment-selection" \
  xvfb-run -a cargo test -p herder-gtk passage_comments_reach_the_session_composer
```

The session command on Mac is **Comment on Selection**, default shortcut **⇧⌘M**. It is
available only for a nonblank assistant selection. On Linux it is in the selected label's
context menu. Quotes and comments use ordinary prompt text; no protocol changes are needed.
