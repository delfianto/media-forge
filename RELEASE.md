# media-forge 0.2.2-1

Initial proper Arch Linux package release.

## Install

```bash
sudo pacman -U media-forge-0.2.2-1-x86_64.pkg.tar.zst
```

## Package

- Package: `media-forge`
- Version: `0.2.2-1`
- Architecture: `x86_64`
- Installs: /usr/bin/media-forge
- Package group: `tc`

The package belongs to the `tc` group. To hold these locally built packages at their
installed version, add this to `/etc/pacman.conf`:

```ini
IgnoreGroup = tc
```

## Contents

- Installs the `media-forge` CLI to `/usr/bin`.
- Image conversion and archive workflows for media libraries.
