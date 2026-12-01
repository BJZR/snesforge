# Android application

A single-activity Android frontend for the snesforge Rust core. The emulator runs
natively; Kotlin handles the surface, input, ROM access and save states.

## Layout

```
android/
├── app/
│   ├── build.gradle.kts             application module, cargo-ndk task
│   ├── proguard-rules.pro           keeps the JNI entry points
│   └── src/main/
│       ├── AndroidManifest.xml
│       ├── java/org/snesforge/app/
│       │   ├── MainActivity.kt      activity, SAF picker, save states
│       │   ├── EmulatorView.kt      SurfaceView and 60 Hz render thread
│       │   ├── GamepadInput.kt      gamepad, trigger and keyboard mapping
│       │   └── SnesForgeNative.kt   external declarations and button ids
│       └── res/                     layout, strings, colours, theme, icon
├── gradle/wrapper/                  Gradle 8.9 wrapper
├── jni/                             Rust cdylib, built with cargo-ndk
│   ├── Cargo.toml
│   └── src/{lib.rs,engine.rs}
├── build.gradle.kts
├── settings.gradle.kts
├── gradle.properties
├── gradlew / gradlew.bat
└── README.md
```

`jni/` is a standalone Cargo package (it declares its own `[workspace]`), so the
root `cargo test --workspace` never tries to cross-compile it for the host.

## Requirements

| Tool | Version |
| --- | --- |
| JDK | 17 |
| Android SDK | API 35 platform and build tools |
| Android NDK | 26.1.10909125 |
| Rust | stable with `aarch64-linux-android` |
| cargo-ndk | latest (`cargo install cargo-ndk`) |
| Gradle | not required, the wrapper is committed |

`ANDROID_NDK_HOME` must point at the NDK when cargo-ndk runs outside Android
Studio. The Gradle task forwards it to the cargo process when it is set.

## Build

```sh
cd android
./gradlew assembleDebug                     # arm64-v8a debug APK
./gradlew assembleRelease                   # minified, debug-signed if no keystore
./gradlew assembleDebug -PABIS=arm64-v8a,x86_64
```

Output: `app/build/outputs/apk/<variant>/app-<variant>.apk`.

The first build compiles the Rust crate through the `cargoNdkBuild` task and
copies `libsnesforge.so` into `app/src/main/jniLibs/<abi>/`. Every
`merge*JniLibFolders` task depends on it, so the `.so` is always up to date with
the Kotlin sources.

### Working without Rust

To iterate on the UI without cargo-ndk, drop a prebuilt `libsnesforge.so` into
`app/src/main/jniLibs/<abi>/` and run:

```sh
./gradlew assembleDebug -PskipRust=true
```

When the library is missing entirely the app still starts and reports that the
native core was not built.

### Versions

`versionName` comes from `workspace.package.version` in the root `Cargo.toml`
unless `-PVERSION_NAME=1.2.3` is supplied. `versionCode` is derived from the
semantic components (`major * 10000 + minor * 100 + patch`), with a minimum of 1.

## Signing

Release builds are signed with the debug key when no keystore is configured, so
tagged builds stay installable. To sign properly, export:

```sh
export SNESFORGE_KEYSTORE=/absolute/path/to/release.jks
export SNESFORGE_KEYSTORE_PASSWORD=...
export SNESFORGE_KEY_ALIAS=snesforge
export SNESFORGE_KEY_PASSWORD=...
```

Never commit a keystore or its passwords. Add them as encrypted CI secrets and
export them in the Android workflow step.

## Native contract

`SnesForgeNative.kt` declares:

| Method | Purpose |
| --- | --- |
| `nativeInit()` | Create the backend. Idempotent. |
| `nativeLoadRom(ByteArray, String)` | Load and validate a ROM, returns success. |
| `nativeRunFrame(IntArray)` | Run one frame into 256x224 ARGB pixels. |
| `nativeSetButton(Int, Boolean)` | Press or release a SNES button. |
| `nativeSaveState(): ByteArray?` | Serialise the machine. |
| `nativeLoadState(ByteArray)` | Restore a state blob. |\n| `nativeReset()` | Soft reset, keeping the ROM loaded. |

The corresponding symbols in `jni/src/lib.rs` are named
`Java_org_snesforge_app_SnesForgeNative_*`. Renaming the package or the object
requires renaming the exported functions as well.

`jni/src/engine.rs` is the only place that talks to the emulation core. It
implements the `Backend` trait on top of `sf-core`'s `System` (256x224,
`0x00RRGGBB` frames, `set_buttons`, `save_state`/`load_state`). The JNI layer
only sees the trait, so a different core can be swapped in without touching
Kotlin.

Button ids are fixed by `SnesForgeNative.Button` and match the web player:
`B, Y, SELECT, START, UP, DOWN, LEFT, RIGHT, A, X, L, R`. The adapter maps them
to the `JOY_*` bit masks in `sf_core::bus`; `engine.rs` unit tests assert the
mapping.

## Input

- Physical gamepads: south/east/west/north face buttons map to B/A/Y/X, shoulders
  and analog triggers to L/R, start/select to Start/Select, d-pad and left stick
  to the d-pad.
- Keyboards: Z, X, A, S, Q, W, Enter, right Shift and the arrow keys.
- The left stick uses a 0.5 dead zone with hat-switch support for diagonals.

Touch controls are not implemented; the activity requests landscape and keeps the
screen on while a game runs.

## ROMs and licensing

No ROMs are bundled or downloaded. The picker uses the Storage Access Framework,
so the app needs no storage permission, and the manifest requests no network
access. Save states are written to the app's private `files/states` directory.

snesforge is licensed under GPL-3.0-or-later. See `../LICENSE` and the project
site for the legal notice.

## Troubleshooting

- `cargo: command not found` — install Rust and make sure `~/.cargo/bin` is on
  `PATH` before starting Gradle.
- `NDK not found` — set `ANDROID_NDK_HOME` or install NDK 26.1.10909125 from the
  SDK manager.
- `UnsatisfiedLinkError` at runtime — the APK has no `libsnesforge.so` for the
  device ABI. Check `-PABIS` and rebuild without `-PskipRust`.
- `exec format error` for `gradlew` — run it on a Unix-like shell or use
  `gradlew.bat` on Windows.
- Release build fails with R8 errors — verify that
  `proguard-rules.pro` still matches the native class names.
