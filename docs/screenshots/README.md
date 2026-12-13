# Screenshots

These are captures of the real `media-forge-gui` app, not mockups. They were
taken at the default **125%** UI scale using the repository's
`tests/fixtures/multitrack.mkv` source. The Queue and History captures use
illustrative state built from the fixture files so every status is visible.

- `convert.png` — Convert screen with a probed source and default x265 settings.
- `queue.png` — paused queue with queued, completed, and failed rows.
- `history.png` — completed and failed history entries with thumbnails.
- `profiles.png` — built-in profiles and the save-current controls.
- `settings.png` — tool detection, naming variables, track-language defaults,
  and the UI scale selector.

The full tour lives in [docs/README.md](../README.md).

To reproduce the Convert capture:

```bash
cargo build -p media-forge-gui
./target/debug/media-forge-gui tests/fixtures/multitrack.mkv
```

Use Settings → Appearance → **125%** (the default), size the window to roughly
`1540×1120`, and capture the window region. On Hyprland/Wayland:

```bash
grim -g "<x>,<y> 1540x1120" convert.png
```

For the Queue capture, point `MEDIA_FORGE_QUEUE` at a paused queue file so no
jobs start while the screenshot is taken. Keep the app at the default dark
theme; there is no light mode.
