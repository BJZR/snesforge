//! The seam between the Android application and the emulation core.
//!
//! The JNI layer in `lib.rs` only knows the [`Backend`] trait, so the core can be
//! swapped or stubbed without touching the Kotlin code. [`CoreBackend`] adapts
//! `sf-core`'s frame-at-a-time `System` to that trait.
//!
//! The core renders 256x224 `0x00RRGGBB` pixels; the alpha channel is filled in
//! here because Android bitmaps are premultiplied ARGB.

use sf_core::bus::{
    JOY_A, JOY_B, JOY_DOWN, JOY_L, JOY_LEFT, JOY_R, JOY_RIGHT, JOY_SELECT, JOY_START, JOY_UP, JOY_X,
    JOY_Y,
};
use sf_core::{System, SCREEN_H, SCREEN_W};

/// Native SNES picture width in pixels.
pub const WIDTH: usize = SCREEN_W;

/// Native SNES picture height in pixels.
pub const HEIGHT: usize = SCREEN_H;

/// Number of pixels the core writes per frame.
pub const FRAMEBUFFER_LEN: usize = WIDTH * HEIGHT;

/// Number of buttons the Kotlin side can report. Keep in sync with
/// `SnesForgeNative.Button.COUNT`.
pub const BUTTONS: usize = 12;

/// Core button bits, indexed by the ids declared in `SnesForgeNative.Button`.
const BUTTON_BITS: [u16; BUTTONS] = [
    JOY_B,
    JOY_Y,
    JOY_SELECT,
    JOY_START,
    JOY_UP,
    JOY_DOWN,
    JOY_LEFT,
    JOY_RIGHT,
    JOY_A,
    JOY_X,
    JOY_L,
    JOY_R,
];

/// Everything the Android frontend needs from an emulator core.
///
/// `reset` and `loaded` are available to future UI work but are not called from
/// JNI yet, hence the `dead_code` allowance.
#[allow(dead_code)]
pub trait Backend: Send {
    /// Load and validate a ROM image. `name` is only used for diagnostics.
    fn load_rom(&mut self, bytes: &[u8], name: &str) -> Result<(), String>;

    /// Run one frame, filling `framebuffer` with `0xFFRRGGBB` pixels. Return
    /// `false` when no ROM is loaded so the caller can skip the blit.
    fn run_frame(&mut self, framebuffer: &mut [u32]) -> bool;

    /// Press (`true`) or release (`false`) a button in `0..BUTTONS`.
    fn set_button(&mut self, button: usize, pressed: bool);

    /// Serialise the current machine state, or `None` when unavailable.
    fn save_state(&mut self) -> Option<Vec<u8>>;

    /// Restore a blob produced by [`Backend::save_state`].
    fn load_state(&mut self, bytes: &[u8]) -> bool;

    /// Soft reset, keeping the ROM loaded.
    fn reset(&mut self);

    /// Whether a ROM is currently loaded.
    fn loaded(&self) -> bool;
}

/// Create the active backend.
pub fn create() -> Option<Box<dyn Backend>> {
    Some(Box::new(CoreBackend::default()))
}

/// `sf-core` adapter.
#[derive(Default)]
struct CoreBackend {
    system: Option<System>,
    buttons: u16,
}

impl CoreBackend {
    /// Push the accumulated button mask into the core, if a ROM is loaded.
    fn sync_buttons(&mut self) {
        if let Some(system) = self.system.as_mut() {
            system.set_buttons(0, self.buttons);
        }
    }
}

impl Backend for CoreBackend {
    fn load_rom(&mut self, bytes: &[u8], name: &str) -> Result<(), String> {
        let system = System::from_rom(bytes).map_err(|error| format!("{name}: {error}"))?;
        self.system = Some(system);
        self.buttons = 0;
        self.sync_buttons();
        Ok(())
    }

    fn run_frame(&mut self, framebuffer: &mut [u32]) -> bool {
        let Some(system) = self.system.as_mut() else {
            return false;
        };

        let frame = system.run_frame();
        let copy = framebuffer.len().min(frame.len());
        for (target, pixel) in framebuffer[..copy].iter_mut().zip(&frame[..copy]) {
            *target = pixel | 0xFF00_0000;
        }
        true
    }

    fn set_button(&mut self, button: usize, pressed: bool) {
        let Some(bit) = BUTTON_BITS.get(button) else {
            return;
        };
        if pressed {
            self.buttons |= bit;
        } else {
            self.buttons &= !bit;
        }
        self.sync_buttons();
    }

    fn save_state(&mut self) -> Option<Vec<u8>> {
        self.system.as_ref().map(System::save_state)
    }

    fn load_state(&mut self, bytes: &[u8]) -> bool {
        let Some(system) = self.system.as_mut() else {
            return false;
        };
        system.load_state(bytes).is_ok()
    }

    fn reset(&mut self) {
        if let Some(system) = self.system.as_mut() {
            system.reset();
        }
    }

    fn loaded(&self) -> bool {
        self.system.is_some()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn button_ids_match_the_kotlin_side() {
        assert_eq!(BUTTON_BITS.len(), BUTTONS);
        assert_eq!(BUTTON_BITS[0], JOY_B);
        assert_eq!(BUTTON_BITS[3], JOY_START);
        assert_eq!(BUTTON_BITS[4], JOY_UP);
        assert_eq!(BUTTON_BITS[7], JOY_RIGHT);
        assert_eq!(BUTTON_BITS[8], JOY_A);
        assert_eq!(BUTTON_BITS[11], JOY_R);
    }

    #[test]
    fn frame_buffer_matches_the_core() {
        assert_eq!(WIDTH, 256);
        assert_eq!(HEIGHT, 224);
        assert_eq!(FRAMEBUFFER_LEN, WIDTH * HEIGHT);
    }
}
