//! WebAssembly bindings for the snesforge web player.
//!
//! The JavaScript side (`site/play/index.html`) expects a constructor named
//! `SnesForge` with `load_rom`, `run_frame`, `set_button`, `save_state`,
//! `load_state` and `reset`. `run_frame` returns an RGBA byte buffer laid out
//! for `ImageData`, top row first.
//!
//! Build with:
//!
//! ```sh
//! wasm-pack build crates/sf-wasm --target web --out-dir ../../site/play/pkg
//! ```

use sf_core::{System, SCREEN_H, SCREEN_W};
use wasm_bindgen::prelude::*;

/// Button ids, kept in sync with `site/play/index.html` and the Android app.
const BUTTONS: [u16; 12] = [
    sf_core::JOY_B,
    sf_core::JOY_Y,
    sf_core::JOY_SELECT,
    sf_core::JOY_START,
    sf_core::JOY_UP,
    sf_core::JOY_DOWN,
    sf_core::JOY_LEFT,
    sf_core::JOY_RIGHT,
    sf_core::JOY_A,
    sf_core::JOY_X,
    sf_core::JOY_L,
    sf_core::JOY_R,
];

#[wasm_bindgen]
pub struct SnesForge {
    sys: Option<System>,
    pressed: u16,
    rgba: Vec<u8>,
}

#[wasm_bindgen]
impl SnesForge {
    #[wasm_bindgen(constructor)]
    pub fn new() -> SnesForge {
        SnesForge {
            sys: None,
            pressed: 0,
            rgba: vec![0; SCREEN_W * SCREEN_H * 4],
        }
    }

    /// Load a cartridge image. `name` is only used for error messages.
    pub fn load_rom(&mut self, bytes: &[u8], name: &str) -> Result<(), JsValue> {
        let sys = System::from_rom(bytes).map_err(|e| JsValue::from_str(&format!("{name}: {e}")))?;
        self.sys = Some(sys);
        self.pressed = 0;
        Ok(())
    }

    /// Advance one frame and return the picture as RGBA bytes.
    pub fn run_frame(&mut self) -> Option<Vec<u8>> {
        let sys = self.sys.as_mut()?;
        sys.set_buttons(0, self.pressed);
        let frame = sys.run_frame();
        for (px, out) in frame.iter().zip(self.rgba.chunks_exact_mut(4)) {
            out[0] = (px >> 16) as u8;
            out[1] = (px >> 8) as u8;
            out[2] = *px as u8;
            out[3] = 0xFF;
        }
        Some(self.rgba.clone())
    }

    /// Press or release a button by id (0-11, see `BUTTONS`).
    pub fn set_button(&mut self, id: usize, down: bool) {
        let Some(bit) = BUTTONS.get(id).copied() else {
            return;
        };
        if down {
            self.pressed |= bit;
        } else {
            self.pressed &= !bit;
        }
    }

    pub fn save_state(&mut self) -> Option<Vec<u8>> {
        self.sys.as_ref().map(|s| s.save_state())
    }

    pub fn load_state(&mut self, bytes: &[u8]) -> Result<(), JsValue> {
        let sys = self
            .sys
            .as_mut()
            .ok_or_else(|| JsValue::from_str("no ROM loaded"))?;
        sys.load_state(bytes)
            .map_err(|e| JsValue::from_str(&e.to_string()))
    }

    pub fn reset(&mut self) {
        if let Some(sys) = self.sys.as_mut() {
            sys.reset();
        }
    }

    /// Cartridge title, or an empty string before a ROM is loaded.
    pub fn title(&self) -> String {
        self.sys
            .as_ref()
            .map(|s| s.info().title)
            .unwrap_or_default()
    }
}

impl Default for SnesForge {
    fn default() -> Self {
        Self::new()
    }
}
