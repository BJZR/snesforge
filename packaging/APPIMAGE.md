# AppImage recipe

The Linux release produces one AppImage per architecture. The AppImage is a
type-2 image: a squashfs payload with an embedded runtime that mounts the image
and executes `AppRun`.

## Layout of the AppDir

```
snesforge.AppDir/
  AppRun                              entry point script
  snesforge.desktop                   freedesktop entry, Icon=snesforge
  snesforge.svg                       icon at the AppDir root
  .DirIcon -> snesforge.svg           thumbnail for file managers
  usr/bin/snesforge                   desktop binary
  usr/share/applications/snesforge.desktop
  usr/share/icons/hicolor/scalable/apps/snesforge.svg
  usr/share/doc/snesforge/LICENSE     GPL-3.0-or-later text
```

`build-appimage.sh` creates this layout, downloads `appimagetool` once into
`.cache/appimage/`, and runs it with `ARCH` set to the target architecture.

## Requirements

- Linux x86_64 or aarch64 build host (the tool is architecture specific).
- `wget` or `curl` to fetch the tool.
- FUSE 2 for running the produced AppImage. CI sets
  `APPIMAGE_EXTRACT_AND_RUN=1` so `appimagetool` itself does not need FUSE.
- Optional: `librsvg2-bin` or ImageMagick to produce a PNG icon as well. The
  recipe falls back to the SVG, which current AppImage tooling accepts.

## Why no bundled libraries

The desktop frontend links only against common system libraries (X11/Wayland,
ALSA or PipeWire, GL). Bundling those with linuxdeploy is possible later, but it
also pins old libraries and complicates the GPL notice. The current recipe keeps
the payload small and relies on the distribution for graphics, audio and input
libraries. If a target distribution lacks a library, install the development
package or use the portable tarball.

## Reproducibility

`appimagetool` embeds a timestamp and squashfs metadata, so two runs are not
byte-identical. The build is reproducible in content: the same tag, toolchain
and dependencies produce the same files inside the image. Checksums in
`SHA256SUMS.txt` identify the exact published artifact.

## Manual use

```sh
cargo build --release -p sf-frontend
VERSION=1.2.3 ARCH=x86_64 bash packaging/build-appimage.sh
./dist/snesforge-1.2.3-linux-x86_64.AppImage game.sfc
```

If the binary has not been built, the script prints a warning and exits 0 so a
release workflow can continue without this optional artifact.
