# Contributing to snesforge

Thanks for taking a look. This project is a from-scratch SNES emulator plus a
static recompiler, so the most useful contributions are the ones that make the
core more correct or easier to audit.

## Ground rules

- No ROMs, no game data, no BIOS dumps, no links to them. PRs that add any of
  those are closed.
- Keep `cargo fmt`, `cargo clippy --workspace --all-targets -- -D warnings` and
  `cargo test --workspace` green. `scripts/check.sh` runs all three.
- New emulation behaviour needs a test that fails before the change. The
  existing tests in `crates/sf-core/tests/` build tiny in-memory ROMs and drive
  the core directly; follow that pattern.
- Keep the generated opcode table honest: edit `tools/gen_opcodes.py`, then
  regenerate `crates/sf-core/src/opcodes.rs`. Do not hand-edit the output.

## Where things live

| Path | What it is |
| --- | --- |
| `crates/sf-core/src/cpu.rs` | 65C816 interpreter, all addressing modes |
| `crates/sf-core/src/ppu.rs` | Scanline PPU renderer |
| `crates/sf-core/src/bus.rs` | Memory map, DMA, HDMA, joypads |
| `crates/sf-core/src/cart.rs` | LoROM/HiROM/ExHiROM mapping and SRAM |
| `crates/sf-core/src/apu.rs` | APU port handshake (SPC700 next) |
| `crates/sf-recomp/src/lib.rs` | Block discovery and 65C816 to C99 output |
| `crates/sf-cli/src/main.rs` | `snesforge-cli`: run, bench, disasm, recomp |
| `crates/sf-frontend/src/main.rs` | `snesforge`: minifb desktop window |
| `crates/sf-wasm/src/lib.rs` | WebAssembly player bindings |
| `android/jni/src/engine.rs` | Adapter between the JNI bridge and `sf-core` |

## Reporting a bug

Include the ROM's mapping (LoROM/HiROM), what you expected, what happened, and
the output of `snesforge-cli info <rom>`. Do not attach the ROM.

## Licence

Contributions are accepted under GPL-3.0-or-later, matching the rest of the
project.
