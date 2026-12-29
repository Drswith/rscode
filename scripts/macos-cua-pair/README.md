# macOS `cua-pair` Native Driver

Deterministic, zero-AI-cost macOS CoreGraphics driver used by `cargo xtask cua-pair` (`ADR-0011` Decision A).

## Design Rules

- **No `open`, `osascript ... activate`, or `BrowserWindow.focus()`** — windows are positioned/sized via `AXUIElement` attributes and captured independently by `CGWindowID`.
- **Occlusion-free single-window capture** via `/usr/sbin/screencapture -x -o -l <CGWindowID> <OUT>` (with dynamic `CGWindowListCreateImage` fallback). Supports stacked overlapping windows on a single display.
- **Deterministic physical input** via `CGEvent` (move, hover dwell, press + move-out cancel-on-leave, left/right click, drag, scroll wheel, keychords, Unicode text, safe cursor parking).
- **Retina metadata** — reports pixel dims, logical dims, backing scale (`2.0x`/`1.0x`), and measured traffic-light button inset.
- **Rust `#![forbid(unsafe_code)]` boundary** — all macOS CoreGraphics/ApplicationServices calls stay strictly inside `cua_pair_driver.swift`.

## Build & Self-Test

```sh
/usr/bin/swiftc -O scripts/macos-cua-pair/cua_pair_driver.swift \
  -o target/cua-pair/bin/cua-pair-driver \
  -framework CoreGraphics -framework ApplicationServices -framework AppKit -framework Foundation
./target/cua-pair/bin/cua-pair-driver --self-test
```

## Verify the macOS workbench

Run `cargo xtask cua-pair --modes dark_2026_modern` with a freshly built RSCode binary. Pass `--rscode-bin` to select the build. The two isolated windows receive background events addressed to the window or its PID. The driver reads the viewport after startup and captures each window before sending pointer input. A failed driver call stops the run.

Inspect the paired PNGs under `raw/` before interpreting `diff-clusters.json`. The default route visits Explorer, the command palette, the terminal, Search, Source Control (Control+Shift+G), and the status bar context menu. Each step inherits the preceding layout. Driver acceptance alone cannot establish that the app entered the requested state. The native comparison uses the display's backing scale and is independent of the Electron interaction audit.
