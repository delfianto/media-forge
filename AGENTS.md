# Media Forge agent instructions

Media Forge is a Rust workspace that ships two binaries from one core:

- `media-forge` — the CLI for image conversion, SSIMULACRA2, CBZ archives, and
  FFmpeg video probing/encoding.
- `media-forge-gui` — a native GPUI desktop app for the same image and video
  pipelines, including queue, history, profiles, and settings.

`CLAUDE.md` is an alias to this file.

## Scope boundary

- Keep the product areas explicit: AVIF/WebP still-image conversion,
  SSIMULACRA2 for still images, ZIP/CBZ image extraction and CBZ creation, and
  FFmpeg-based video probing/encoding with x264, x265, SVT-AV1, and
  VideoToolbox.
- Do not add video quality metrics (VMAF, video SSIMULACRA2), GPU video
  metrics, or a video playback surface. The GUI preview is a still frame.
- FFmpeg/FFprobe are never bundled. The user supplies them on `PATH`, in
  `config.json`, through `MEDIA_FORGE_FFMPEG`/`MEDIA_FORGE_FFPROBE`, or via the
  CLI `--ffmpeg`/`--ffprobe` flags.
- Agent-oriented video workflows remain in
  [media-agents](https://github.com/delfianto/media-agents). This repository
  now owns the encoder engine, CLI, and desktop app.

## Repository map

```text
Cargo.toml                 workspace root + media-forge package
src/main.rs                CLI definition and command routing
src/lib.rs                 shared modules, paths, CPU, naming helpers
src/image/                 image conversion, quality, CBZ, reports
src/video/                 video engine (no GUI/IPC dependencies)
  cli.rs                   `media-forge video` probe/encode/batch
  config.rs                persisted config + XDG paths
  encoders/                x264, x265, SVT-AV1, VideoToolbox, tracks, HDR
  job.rs                   blocking runner, progress parsing, cancellation
  queue.rs                 persistent queue model and operations
  history.rs               persistent history
  profiles.rs              reusable profiles + audio rules
  probe.rs                 ffprobe metadata and HDR10 side data
  naming.rs                two-phase output filename templating
  ops.rs                   shared output/context/preview helpers
  tools.rs                 ffmpeg/ffprobe discovery and NVENC probing
gui/                       media-forge-gui (GPUI 0.3, Linux)
  src/main.rs              application entry and root view
  src/state.rs             app state, worker bridge, actions
  src/views/               Convert, Queue, History, Profiles, Settings
  src/theme.rs             design tokens
docs/README.md             native GUI tour and deeper implementation notes
docs/screenshots/          captures of the real native GUI used by the docs
tests/                     CLI and end-to-end behavior + media fixtures
README.md                  user-facing commands and boundary
justfile                   canonical local workflows
```

## Working rules

- Preserve source directory structure and modification times for image jobs
  unless an explicit option says otherwise.
- Existing AVIF/WebP and animated GIF/APNG image inputs are pass-through; JPEG,
  PNG, TIFF, and BMP are convertible inputs. Video inputs remain ignored by the
  image pipeline.
- Treat archive cleanup as destructive. Preserve dry-run and confirmation
  guards, and verify the created archive before removing source data.
- Keep cancellation behavior responsive and avoid leaving partially written
  output presented as a successful conversion.
- The CLI and GUI must share behavior through `src/video/` and `src/image/`.
  Do not duplicate encoder argv construction or queue semantics in the GUI.
- Persisted queue/history/profile writes are atomic (temp file + rename). Keep
  it that way; generated queue JSON is a compatibility surface across versions
  and between the CLI and GUI.
- Never introduce a dependency on Tauri, Svelte, or a system webview. The GUI
  is native GPUI.
- Do not bundle FFmpeg/FFprobe or add a system multimedia framework for the
  image pipeline.
- Prefer focused dependencies. Video work shells out to the user's FFmpeg.
- Keep `README.md`, help text, the desktop launcher, packaging, and tests in
  sync when changing the public surface.
- Add or update tests for user-visible CLI, filesystem, conversion, queue, or
  cleanup behavior. Encoder argv tests do not need FFmpeg; real-media tests are
  `#[ignore]`d behind a tool availability reason.
- GUI strings are English-only for now. The OrangeLoaf translation catalogs
  are not wired into GPUI; do not claim localization support.
- New GUI text sizes, control dimensions, paddings, and gaps must use
  `theme::font` / `theme::dim` so the persisted UI scale (default 125%) keeps
  working. Raw `px` is reserved for 1px borders, separators, and caret width.

## Rust builds

Run commands from the repository root. Use `cargo check` for quick feedback.

| Task | Command |
| --- | --- |
| Build for development | `just build --debug` |
| Run `media-forge` in development | `just run` followed by program arguments |
| Build with moderate optimization and incremental compilation | `just fast` |
| Run the optimized local build | `cargo run --profile fast --bin media-forge -- <args>` |
| Build for distribution with UPX | `just build` |

The optional `fast` profile skips LTO and UPX. It creates separate artifacts
under `target/fast/`. Keep `just install` on the release build.

Keep CPU and linker flags in Cargo configuration. Switching `RUSTFLAGS`
between commands can force a rebuild. For slow builds, start with
`cargo build --timings` and check `sccache --show-stats` when available.

In the shared checkout, local dev and test builds use incremental compilation.
The 20 GiB limit applies only to `sccache`. Weekly cleanup removes
incremental state after 7 days without writes and other intermediates after
30 days. Avoid routine `cargo clean` calls so the next build can reuse work.

For CLI-only work, use `cargo check -p media-forge`. For the GUI, use
`just gui`. Both workspace binaries are included in `just fast` and `just build`.

## Validation

Run the repository gate before declaring a change complete:

```bash
just full-gate
```

For release-sensitive changes, also run:

```bash
cargo build --release --workspace
```

`just build` inherits Cargo’s CPU flags and requires UPX to compress both
`media-forge` and `media-forge-gui`. Use it when validating that deployment path.

Real-media tests:

```bash
cargo test --workspace -- --ignored
```

They require `ffmpeg`/`ffprobe` on `PATH`; CI runs the plain workspace tests.

## Environment variables

| File / behavior | Variable |
| --- | --- |
| `config.json` | `MEDIA_FORGE_CONFIG` |
| `queue.json` | `MEDIA_FORGE_QUEUE` |
| `history.json` | `MEDIA_FORGE_HISTORY` |
| `profiles.json` | `MEDIA_FORGE_PROFILES` |
| ffmpeg override | `MEDIA_FORGE_FFMPEG` |
| ffprobe override | `MEDIA_FORGE_FFPROBE` |

The canonical application directory is `dev.mediaforge.MediaForge` via the
`directories` crate.

## Don't

- Don't add video quality metrics or a playback engine.
- Don't bundle FFmpeg/FFprobe.
- Don't reintroduce Tauri, Svelte, or a webview.
- Don't change a persisted queue/history/profile shape without defaulting new
  fields and keeping old files loadable.
- Don't make the GUI a separate implementation of encoder settings; extend the
  shared `src/video/` types.
- Don't claim translations, drag-and-drop queue reordering, or a visual crop
  overlay exist until they are implemented.
