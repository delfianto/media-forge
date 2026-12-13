Two-binary release: the existing CLI plus a native GPUI desktop app, with the
OrangeLoaf video engine moved into the shared core.

## Install

```bash
sudo pacman -U media-forge-0.3.0-1-x86_64.pkg.tar.zst
```

## Package

- Package: `media-forge`
- Version: `0.3.0-1`
- Architecture: `x86_64`
- Installs: `/usr/bin/media-forge`, `/usr/bin/media-forge-gui`
- Desktop launcher: `/usr/share/applications/media-forge-gui.desktop`
- Package group: `tc`

The package belongs to the `tc` group. To hold these locally built packages at their
installed version, add this to `/etc/pacman.conf`:

```ini
IgnoreGroup = tc
```

## Contents

- `media-forge` — image conversion, SSIMULACRA2, CBZ archives, and
  `video probe|encode|batch`.
- `media-forge-gui` — native Convert, Queue, History, Profiles, and Settings
  screens.
- FFmpeg/FFprobe are optional runtime dependencies: install `ffmpeg` for video
  work, or point the app at an existing install in Settings.

## Notes

- `sha256sums` in `arch/PKGBUILD` is `SKIP` until the v0.3.0 release tarball is
  published. Regenerate it with `makepkg -g` from the tagged archive before
  cutting the release.
- The GUI binary requires Wayland or X11 plus a Vulkan/OpenGL driver. GPUI
  falls back to X11 when `WAYLAND_DISPLAY` is unset.
