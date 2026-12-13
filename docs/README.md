# Media Forge documentation

The [project README](../README.md) covers installation, the CLI command
reference, video encoding, and development gates. This directory holds the
long-form material, starting with a tour of the native GUI.

All screenshots below are captures of the real `media-forge-gui`, not mockups.
They were taken at the default **125%** UI scale with the repository's
`tests/fixtures/multitrack.mkv` source. Queue and History captures use
illustrative state built from the fixtures so every job state is visible.

## Native GUI tour

`media-forge-gui` is a native **GPUI 0.3** application. There is no Tauri,
Svelte, or embedded browser: the UI is Rust, rendered through GPU backends
(Vulkan/OpenGL on Wayland or X11). It is a front end over the same
`media-forge` library used by the CLI, so the encoder engine, probe/track
handling, naming templates, and persisted queue/history/profile models are
shared.

```bash
media-forge-gui                 # open the app
media-forge-gui movie.mkv       # open with a source already loaded
```

### Convert

![Media Forge Convert screen](screenshots/convert.png)

The Convert screen is the main workspace:

- source path field with a native file picker and a `Load` action
- still-frame preview with `−5s` / `+5s` scrubbing and a refresh control
- encoder picker (x264, x265, SVT-AV1, VideoToolbox) with per-encoder
  preset/tune/bit-depth controls
- CRF or bitrate mode, CRF stepper, target bitrate, and two-pass toggle
- resolution presets plus custom width/height, rotation, flips, and crop
- audio and subtitle track selection with per-track copy/convert actions
- trim range, fast/exact seek, and deinterlace
- profile apply/save
- derived output path from the naming template
- live FFmpeg command preview with copy-to-clipboard

The preview is a still JPEG extracted by FFmpeg at the scrub position; it is
not a video playback surface.

### Queue

![Media Forge Queue screen](screenshots/queue.png)

The Queue screen runs jobs sequentially and persists across restarts:

- grouped **Encoding / Queued / Completed / Failed** sections with collapsible
  headers
- summary bar showing completion, pending/failed counts, and approximate ETA
- pause/resume, cancel, up/down reorder, retry, remove, clear completed
- per-job encoder tag, output path, elapsed time, measured size, and status
- expandable per-job stderr log with NAL filtering and copy
- JSON queue import/export

Queue jobs keep a full snapshot of their settings, filters, trim, track
selection, and probed video info, so editing the current Convert settings does
not mutate already-queued work.

### History

![Media Forge History screen](screenshots/history.png)

Finished jobs are recorded with:

- a preview thumbnail
- source/output paths
- encoder and quality summary
- completed timestamp and status
- one-click **Apply** (encoder settings + filters, never path/track selections)
- delete and clear-all

Cancelled jobs are deliberately not recorded; completed and failed jobs are.

### Profiles

![Media Forge Profiles screen](screenshots/profiles.png)

Profiles are named encoder/filter presets with optional audio auto-selection
rules. Built-ins cover balanced HEVC, fast AV1, and Apple Silicon VideoToolbox.
Profiles can be applied, duplicated, saved from the current Convert settings,
and deleted. OrangeLoaf audio rules are preserved and applied; the rule editor
itself is not ported yet.

### Settings

![Media Forge Settings screen](screenshots/settings.png)

Settings covers:

- FFmpeg/FFprobe detection, version reporting, path overrides, and re-detect
- output naming template with clickable pre/post-encode variables and live
  preview
- default output directory
- default audio/subtitle track languages
- audio codec visibility
- UI density and **UI scale** (100/115/125/140/160%; 125% default)
- language note (English-only native UI for now)
- update-check preference and logging verbosity

## Native implementation

### Rendering model

- `gui/` is the `media-forge-gui` package; it depends on the root
  `media-forge` library.
- One `MediaForgeApp` entity owns the screen, source, encoder settings,
  filters, tracks, queue, history, profiles, tools, and transient status.
- Views are plain Rust `Render` implementations returning element trees. GPUI
  redraws only after `cx.notify()`; there is no virtual DOM or web runtime.
- The app is dark-only and uses the OrangeLoaf design tokens: one indigo
  accent, hairline borders, no drop shadows.

### Worker and queue model

- Each job runs on a blocking thread through the shared
  `video::job::run_encode`. That runner owns the FFmpeg child, parses
  `-progress pipe:1`, and tails stderr.
- Progress and log lines travel over a crossbeam channel; the UI polls every
  80 ms and applies them to the job's progress/log buffers.
- Cancellation is a shared token checked inside the runner. Cancelling kills
  the in-flight FFmpeg process immediately and resolves the job as
  `Cancelled`.
- The queue is strictly sequential. Direct Convert runs and the queue never
  overlap.
- Post-encode filename templating, output-size measurement, history recording,
  and dispatch-to-next-job all happen in the app state when a job finishes.

### Persistence

Config, queue, history, and profiles are written atomically (temp file +
rename) through the shared `video::{config,queue,history,profiles}` code under
the per-user XDG data/config directories.

| File | Environment override |
| --- | --- |
| `config.json` | `MEDIA_FORGE_CONFIG` |
| `queue.json` | `MEDIA_FORGE_QUEUE` |
| `history.json` | `MEDIA_FORGE_HISTORY` |
| `profiles.json` | `MEDIA_FORGE_PROFILES` |

The queue/history/profile JSON shapes are compatible with OrangeLoaf, so
existing state files can be reused by pointing the corresponding environment
variables at them. FFmpeg and FFprobe are never bundled; they are discovered on
`PATH`, configured in Settings, or overridden with `MEDIA_FORGE_FFMPEG` /
`MEDIA_FORGE_FFPROBE` / CLI flags.

### Layout and typography

Every font, control dimension, padding, and gap is derived from the persisted
`uiScale` through `theme::font` and `theme::dim`. The default is **1.25**;
Settings → Appearance exposes 100/115/125/140/160%. Raw pixels are reserved
for 1px borders/separators, the caret, and fixed corner radii.

| Role | Base | At default 125% |
| --- | ---: | ---: |
| Body | 12 px | 15 px |
| Section title | 13 px | 16.25 px |
| Page title | 18 px | 22.5 px |
| Field label | 9.5 px | ~11.9 px |
| Micro/meta | 9 px | 11.25 px |
| Rail label | 9.5 px | ~11.9 px |
| Button height | 34 px | 42.5 px |
| Text input height | 34 px | 42.5 px |
| Rail width | 78 px | 97.5 px |
| Page header height | 66 px | 82.5 px |

The default window is 1520×960 with a 1200×780 minimum. Density is a separate
preference that reduces list-row padding; it does not shrink fonts.

### Input and dialogs

Native source, output-directory, and queue import/export dialogs use GPUI's
platform prompts (XDG desktop portal on Linux). Text fields are a small GPUI
input with focus, caret movement, keyboard navigation, and clipboard paste.
Queue reordering uses explicit up/down controls rather than HTML drag-and-drop.

## Parity notes

The port covers all five functional screens. Known differences from the
OrangeLoaf Tauri app:

- translation catalogs are not wired into GPUI; the native UI is English-only
- queue reordering uses up/down buttons, not drag-and-drop
- the visual pointer-drag crop overlay is not ported; numeric crop controls and
  a 10% seed remain
- the profile audio-rule editor is read-only; rules are preserved and applied
- encoding is serialized app-wide (one direct or queue job at a time)
- the preview is a still frame, not video playback

## Reproducing the screenshots

See [screenshots/README.md](screenshots/README.md) for the exact capture
workflow and window size.
