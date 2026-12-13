# Media Forge

A native Linux media conversion workstation, shipped as two binaries:

- **`media-forge`** — the scriptable CLI.
- **`media-forge-gui`** — a native GPUI desktop app built on the same Rust core.

Both share one engine and one persisted state model. Encoder argv construction,
probing, filename templating, queue/history/profiles, and tool discovery all
live in the same library, so GUI and CLI jobs produce identical FFmpeg output.

## Features

- Batch AVIF and WebP conversion with configurable quality and speed
- Native SSIMULACRA2 comparison for still images
- ZIP/CBZ image extraction, conversion, and CBZ creation
- Video probing and encoding through the system FFmpeg
  (x264, x265, SVT-AV1, and macOS VideoToolbox)
- HDR10 mastering-display/content-light preservation for x265 and SVT-AV1
- Audio/subtitle track selection, audio re-encoding, trim, crop, scale,
  rotate, flips, and deinterlacing
- Persistent encode queue, history, reusable profiles, and filename templating
- Native GPU-rendered GUI with live command preview and progress

## Requirements

- Linux
- Rust 1.100.1 or later to build from source
- Image conversion: `clang`, `nasm`, `pkg-config`, and the dav1d development
  library. No GPU or FFmpeg dependency for images.
- GUI build/runtime: Wayland and/or X11 development libraries, fontconfig,
  libxkbcommon, libxcb, and a Vulkan or OpenGL driver. On Arch:
  `wayland libxkbcommon libxcb libxkbcommon-x11 fontconfig vulkan-icd-loader`.
  Native file dialogs use `xdg-desktop-portal` with a file-chooser backend.
- Video: **FFmpeg and FFprobe are never bundled.** Put them on `PATH` or point
  at them in Settings / the CLI `--ffmpeg` and `--ffprobe` flags.

AVIF encoding is CPU- and memory-intensive and uses modern SIMD instructions
where available. Hardware instability or an unstable overclock can become
visible during large conversion jobs.

## Installation

### Arch Linux (x86_64)

The package installs `media-forge`, `media-forge-gui`, and the desktop
launcher. Executables are installed under `/usr/bin`.

Download the package from [GitHub Releases](https://github.com/delfianto/media-forge/releases/latest)
and install it with `sudo pacman -U ./<package-file>`. If pacman asks to remove
the previous package, answer `y`. You can also build the package from the
checksum-verified release archive with `makepkg -si`:

```bash
git clone --branch v0.3.0 https://github.com/delfianto/media-forge.git
cd media-forge/arch
makepkg -si
```

### Build from source

```bash
git clone https://github.com/delfianto/media-forge.git
cd media-forge
cargo build --release --workspace
```

The included `justfile` can build optimized binaries and install
them to `~/.local/bin`. Its release path also requires UPX:

```bash
just build
just install
just install-desktop
```

## Native GUI

![Media Forge Convert screen](docs/screenshots/convert.png)

`media-forge-gui` is a native **GPUI 0.3** desktop app — no Tauri, Svelte, or
embedded webview. It shares the encoder engine, probe/track logic, filename
templating, and persisted queue/history/profile models with the CLI.

```bash
media-forge-gui                 # open the app
media-forge-gui movie.mkv       # open with a source already loaded
```

Five screens — **Convert**, **Queue**, **History**, **Profiles**, and
**Settings** — cover encoder setup, live encode progress and logs, queue
management, history re-apply, reusable profiles, tool detection, naming
templates, and a persisted UI scale (125% default, adjustable in Settings).
Encoding runs on a worker thread through the shared FFmpeg runner; the preview
is a still frame.

See the **[native GUI tour](docs/README.md)** for every screen capture, the
UI-scale system, worker/queue internals, persistence details, and native parity
notes.

## Image conversion

```bash
# Convert images in the current directory to AVIF
media-forge image ./output

# Convert a photo directory to WebP
media-forge image ./output \
  --source ./photos \
  --format webp \
  --quality 85

# High-compression AVIF
media-forge image ./output --speed 1 --quality 85

# Faster conversion
media-forge image ./output --speed 6 --quality 70

# Control concurrency and scanning depth
media-forge image ./output --jobs 8 --depth 5
```

| Option | Default | Description |
| --- | --- | --- |
| `destination` | required | Output file or directory |
| `--source`, `-s` | `.` | Source file or directory; repeatable |
| `--format`, `-f` | `avif` | `avif` or `webp` |
| `--quality`, `-q` | `80` | Quality from 0–100 |
| `--speed` | `4` | AVIF speed from 0–10; lower compresses more slowly |
| `--depth` | `2` | Maximum recursion depth |
| `--jobs`, `-j` | 75% of cores | Worker count |
| `--no-mtime` | false | Do not preserve source modification times |
| `--overwrite`, `-o` | false | Replace existing output files |
| `--report`, `-r` | false | Write a post-conversion SSIMULACRA2 CSV report |

Convertible inputs: JPEG, PNG, TIFF, and BMP. Existing AVIF/WebP files and
animated GIF/APNG files are copied without re-encoding. ZIP and CBZ inputs are
extracted and their supported images are converted.

Video files are ignored by the image pipeline.

### AVIF settings

Quality controls fidelity and file size:

- `85–95`: near-transparent archival or photographic output
- `70–85`: high-quality general use
- `60–70`: smaller previews and thumbnails
- Below `60`: maximum compression where visible artifacts are acceptable

Speed controls encoding effort, not the requested quality:

- `0–2`: slowest, best compression efficiency
- `3–5`: balanced; the default is `4`
- `6–8`: faster with larger output
- `9–10`: fastest, primarily useful for previews or testing

## Image quality

Compare a distorted image with its reference using SSIMULACRA2:

```bash
media-forge simulacra original.png encoded.avif
```

Both images must have matching dimensions.

## CBZ archive creation

```bash
# Archive image folders in the current directory
media-forge archive

# Choose source and destination
media-forge archive ./archives --source ./manga

# Include nested folders
media-forge archive --recursive

# Preview archive creation and cleanup
media-forge archive --dry-run --cleanup

# Execute cleanup after confirmation
media-forge archive --cleanup
```

Cleanup is destructive and therefore guarded by confirmation. Use
`--dry-run --cleanup` first. The archive is verified before its source folder
is removed.

## Video

### Probe

```bash
media-forge video probe movie.mkv
media-forge video probe movie.mkv --json
```

The probe reports resolution, codec, pixel format, bit depth, duration, frame
rate, bitrate, color metadata, HDR10 presence, and every audio/subtitle track
with type-relative indices.

### Encode one file

```bash
# x265, default CRF 22, 10-bit
media-forge video encode movie.mkv

# Explicit output, x264 bitrate mode with two passes
media-forge video encode movie.mkv -o movie-x264.mkv \
  --encoder x264 --bitrate-kbps 4000 --two-pass

# SVT-AV1 at speed 6 / CRF 28, keeping English and Japanese audio
media-forge video encode movie.mkv \
  --encoder svt-av1 --speed 6 --crf 28 \
  --audio-lang eng,jpn --subtitle-lang eng

# Trim and scale
media-forge video encode movie.mkv \
  --start 30 --end 90 --scale 1920x --crop 0:0:0:0

# Print the exact FFmpeg argv without running it
media-forge video encode movie.mkv --dry-run
```

Key flags:

| Flag | Description |
| --- | --- |
| `-e`, `--encoder` | `x265`, `x264`, `svt-av1`, `h264-videotoolbox`, `hevc-videotoolbox` |
| `--preset` | x264/x265 preset (default `medium`) |
| `--crf` | Quality; defaults per encoder |
| `--pix-fmt` | x265 pixel format (default `yuv420p10le`) |
| `--bitrate-kbps` | Switch from CRF to bitrate mode |
| `--two-pass` | Classic two-pass bitrate encode (x264/x265) |
| `--speed`, `--svt-tune` | SVT-AV1 speed and tune |
| `--quality` | VideoToolbox quality, 0–100 (higher is better) |
| `--start`, `--end` | Trim range in seconds |
| `--exact-seek` | Frame-accurate trim instead of keyframe-snapping |
| `--deinterlace` | `yadif` |
| `--crop T:B:L:R` | Crop pixels from each edge |
| `--scale WxH` | One side may be omitted to preserve aspect |
| `--rotate 0\|90\|180\|270`, `--hflip`, `--vflip` | Geometry |
| `--audio-lang`, `--subtitle-lang` | Keep comma-separated ISO-639 languages |
| `--no-audio`, `--no-subs` | Drop a track family |
| `--naming` | Output template override |
| `--ffmpeg`, `--ffprobe` | Binary overrides |
| `--overwrite` | Replace an existing output |
| `--dry-run` | Print commands only |
| `-v`, `--verbose` | Stream FFmpeg's stderr |

### Batch

```bash
media-forge video batch ./movies --dest ./encoded --encoder x265 --recursive
```

`batch` discovers video files (`mkv`, `mp4`, `mov`, `webm`, `ts`, `avi`, …)
and preserves relative subdirectories. Existing outputs are skipped unless
`--overwrite` is set, so an interrupted batch can be resumed safely.

### Filename templates

Output names come from `{variable}` templates. The default is
`{source}-{encoder}`. Pre-encode variables include `source`, `encoder`,
`preset`, `crf`, `pix_fmt`, `resolution`, `source_resolution`,
`source_duration`, `source_fps`, `source_codec`, `bitrate`, `hdr`, and color
metadata. Post-encode variables (`filesize`, `encode_time`, bitrates) are
resolved by renaming the file after a successful encode.

Templates live in `config.json` and are editable from the GUI Settings screen.
Unknown `{tokens}` are left literal so a typo is visible rather than silently
dropped.

### HDR10

x265 and SVT-AV1 outputs automatically re-inject the source's HDR10
mastering-display and content-light-level metadata. x265 uses the HEVC
fixed-point scale; SVT-AV1 uses decimal chromaticity/nits. Both paths are
covered by round-trip tests against real fixtures.

## Development

```bash
just full-gate
just build --debug
just gui movie.mkv
```

`just full-gate` runs formatting checks, Clippy with warnings denied across the
workspace, and the test suite. The equivalent Cargo commands are:

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo test --workspace
```

Use `just run` to run the CLI in development or `just fast` to build both
binaries with moderate optimization. `just build` adds UPX compression to
`cargo build --release --workspace`. All three use Cargo's configured CPU
flags. For portable builds, avoid `target-cpu=native`.

Real-media tests are ignored by default because they need FFmpeg on `PATH`:

```bash
cargo test --workspace -- --ignored
```

### Repository layout

```text
src/image/              image conversion, SSIMULACRA2, CBZ, reports
src/video/              shared Tauri-free video engine and CLI video commands
gui/                    native GPUI desktop app (media-forge-gui)
docs/README.md           native GUI tour and deeper implementation notes
docs/screenshots/       captures of the real native GUI
tests/                  CLI/integration tests and media fixtures
justfile                local build/test/install workflows
```

`src/video/` contains no GUI or IPC dependencies; both binaries build on it.

## Scope

Media Forge intentionally does not implement video quality metrics (VMAF,
SSIMULACRA2 for video), GPU video metrics, or a video playback surface. The
GUI's preview is a still frame. Agent-oriented video workflows remain in
[media-agents](https://github.com/delfianto/media-agents); this repository owns
the encoder engine, the CLI, and the desktop app.

## Safety

Media Forge is provided without warranty. Keep backups and validate a sample
of every important conversion batch before deleting source material.
