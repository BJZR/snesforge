# Packaging

This directory contains the distribution scripts and desktop integration files
used by `.github/workflows/release.yaml`. Every script is safe to run locally
and exits successfully when its input binary has not been built yet; it prints a
GitHub Actions warning instead of failing the pipeline.

## Artifact naming scheme

```
snesforge-<version>-<os>-<arch>.<ext>
```

| Platform | Files | Example |
| --- | --- | --- |
| Linux | AppImage, portable tar.gz | `snesforge-1.2.3-linux-x86_64.AppImage` |
| Linux | | `snesforge-1.2.3-linux-x86_64.tar.gz` |
| Windows | standalone executable, portable zip | `snesforge-1.2.3-windows-x86_64.exe` |
| Windows | | `snesforge-1.2.3-windows-x86_64.zip` |
| macOS | disk image, Apple silicon | `snesforge-1.2.3-macos-aarch64.dmg` |
| macOS | disk image, Intel | `snesforge-1.2.3-macos-x86_64.dmg` |
| Android | APK | `snesforge-1.2.3-android-arm64-v8a.apk` |
| Web | WASM player zip | `snesforge-1.2.3-web-wasm.zip` |

`<version>` is the tag without the leading `v` (`v1.2.3` becomes `1.2.3`).
Version strings are taken from `VERSION` when set, otherwise from
`workspace.package.version` in the root `Cargo.toml`.

`SHA256SUMS.txt` is generated in the publish job from every downloaded asset and
attached to the release. It uses the standard `sha256sum` format:

```
<64 hex characters>  <filename>
```

## Expected binaries

The scripts expect the workspace to produce these binary names:

| Crate | Binary | Path |
| --- | --- | --- |
| `sf-frontend` | `snesforge` | `target/release/snesforge` |
| `sf-cli` | `snesforge-cli` | `target/release/snesforge-cli` |

If a crate names its binary differently, add `[[bin]] name = "snesforge"` or
adjust the `BIN` variable in the scripts. The desktop binary is mandatory; the
CLI is copied when present.

## Scripts

### `build-appimage.sh`

Builds `dist/snesforge-<version>-linux-<arch>.AppImage` from
`target/release/snesforge`. It downloads `appimagetool` into `.cache/appimage/`,
assembles the AppDir described in [APPIMAGE.md](APPIMAGE.md), and sets `ARCH`.

```sh
cargo build --release -p sf-frontend
VERSION=1.2.3 ARCH=x86_64 bash packaging/build-appimage.sh
```

Environment: `VERSION`, `ARCH`, `APPIMAGETOOL_URL` (override the download).

### `build-windows.sh`

Creates the standalone `.exe` and a portable `.zip` containing the desktop app,
the CLI when available and the licence. Works on a Windows runner with Git Bash
and on Linux after a GNU cross build.

```sh
rustup target add x86_64-pc-windows-gnu
sudo apt-get install mingw-w64
cargo build --release --target x86_64-pc-windows-gnu -p sf-frontend -p sf-cli
VERSION=1.2.3 ARCH=x86_64 bash packaging/build-windows.sh
```

The MSVC build is produced natively on `windows-latest`; the script checks the
MSVC, GNU and native target directories in that order.

### `build-dmg.sh`

Creates a `snesforge.app` bundle with an `Info.plist`, an ad-hoc signature and a
licence copy, then wraps it in a compressed disk image with an `/Applications`
symlink. Requires macOS and `hdiutil`.

```sh
VERSION=1.2.3 ARCH=aarch64 TARGET=aarch64-apple-darwin bash packaging/build-dmg.sh
```

Add `packaging/snesforge.icns` to replace the generic application icon. The
current build does not rasterise the SVG during release.

## Release checklist

1. Run `scripts/check.sh` and `scripts/release.sh <version>`.
2. Wait for the `Release` workflow to finish on the pushed tag.
3. Verify that `SHA256SUMS.txt` exists and every expected platform is present.
4. Install one package per platform before announcing the release.
5. Confirm the site download section picks up the new tag. The page caches the
   API response for five minutes.

## Signing

Builds are currently unsigned:

- Windows SmartScreen warns on first run.
- macOS builds are ad-hoc signed only, not notarised.
- Android release builds are signed with the debug key unless a keystore is
  configured through the environment variables documented in `android/README.md`.

Code signing certificates must never be committed. Add them as encrypted
repository secrets and wire them into the corresponding workflow step when
they become available.
