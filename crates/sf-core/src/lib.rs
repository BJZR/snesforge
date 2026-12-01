//! sf-core: a from-scratch Super Nintendo core.
//!
//! Subsystems: 65C816 CPU (`cpu`), S-PPU (`ppu`), APU (`apu`), DMA/HDMA and the
//! memory map (`bus`), cartridge mapping (`cart`). `System` glues them into a
//! frame-at-a-time machine that frontends can drive.

pub mod apu;
pub mod bus;
pub mod cart;
pub mod cpu;
pub mod disasm;
pub mod opcodes;
pub mod ppu;

use cart::Cart;
use cpu::Cpu;

pub use bus::{
    Bus, JOY_A, JOY_B, JOY_DOWN, JOY_L, JOY_LEFT, JOY_R, JOY_RIGHT, JOY_SELECT, JOY_START, JOY_UP,
    JOY_X, JOY_Y,
};
pub use cart::Map;
pub use ppu::{SCREEN_H, SCREEN_W};

/// NTSC: 262 scanlines, 1364 master cycles per line.
pub const LINES_PER_FRAME: u32 = 262;
pub const VISIBLE_LINES: u32 = 224;
pub const CPU_CYCLES_PER_LINE: u32 = 227;

pub struct System {
    pub cpu: Cpu,
    pub bus: Bus,
    pub frame_count: u64,
    pub cpu_cycles: u64,
}

impl System {
    pub fn new(cart: Cart) -> Self {
        let mut bus = Bus::new(cart);
        let mut cpu = Cpu::new();
        cpu.reset(&mut bus);
        Self {
            cpu,
            bus,
            frame_count: 0,
            cpu_cycles: 0,
        }
    }

    pub fn from_rom(data: &[u8]) -> std::io::Result<Self> {
        Ok(Self::new(Cart::from_bytes(data)?))
    }

    pub fn load_rom(&mut self, data: &[u8]) -> std::io::Result<()> {
        let cart = Cart::from_bytes(data)?;
        self.bus.cart = cart;
        self.reset();
        Ok(())
    }

    pub fn reset(&mut self) {
        self.bus.ppu.reset();
        self.bus.apu.reset();
        self.cpu.reset(&mut self.bus);
        self.bus.hdma_enabled = 0;
        self.bus.dma_enabled = 0;
        self.frame_count = 0;
    }

    pub fn info(&self) -> RomInfo {
        RomInfo {
            title: self.bus.cart.title.clone(),
            map: self.bus.cart.map,
            rom_size: self.bus.cart.rom.len(),
            sram_size: self.bus.cart.sram.len(),
            has_battery: self.bus.cart.has_battery,
            coprocessor: self.bus.cart.coprocessor,
        }
    }

    #[inline]
    pub fn set_buttons(&mut self, player: usize, buttons: u16) {
        self.bus.set_buttons(player, buttons);
    }

    /// Run one full frame and return the RGB framebuffer (256x224, 0x00RRGGBB).
    pub fn run_frame(&mut self) -> &[u32] {
        self.bus.ppu.vblank = false;
        let mut line_cycle = 0u32;
        for line in 0..LINES_PER_FRAME {
            if line == VISIBLE_LINES {
                self.bus.ppu.vblank = true;
                self.bus.hvbjoy |= 0x80;
                if self.bus.nmitimen & 0x80 != 0 {
                    self.cpu.nmi_pending = true;
                }
            }
            // HDMA runs at the start of every line to feed raster registers.
            self.bus.hdma_scanline();

            while line_cycle < CPU_CYCLES_PER_LINE {
                if self.cpu.stopped {
                    break;
                }
                let c = self.cpu.step(&mut self.bus);
                line_cycle += c;
                self.cpu_cycles += c as u64;
                if self.cpu.waiting {
                    // WAI parks the CPU until an interrupt; burn the line.
                    line_cycle = CPU_CYCLES_PER_LINE;
                }
            }
            line_cycle -= CPU_CYCLES_PER_LINE.min(line_cycle);
            self.bus.apu.run(CPU_CYCLES_PER_LINE);
            if line < VISIBLE_LINES {
                self.bus.ppu.render_line(line as usize);
            }
        }
        self.bus.hvbjoy &= !0x80;
        self.frame_count += 1;
        &self.bus.ppu.frame
    }

    pub fn framebuffer(&self) -> &[u32] {
        &self.bus.ppu.frame
    }

    /// Fuel for the frontend's audio callback (empty until the DSP lands).
    pub fn drain_audio(&mut self) -> Vec<i16> {
        std::mem::take(&mut self.bus.apu.pcm)
    }

    pub fn save_state(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(0x40000);
        out.extend_from_slice(b"SFST");
        out.extend_from_slice(&1u32.to_le_bytes());
        let r = &self.cpu.r;
        out.push(r.pb);
        out.push(r.db);
        out.extend_from_slice(&r.pc.to_le_bytes());
        out.extend_from_slice(&r.a.to_le_bytes());
        out.extend_from_slice(&r.x.to_le_bytes());
        out.extend_from_slice(&r.y.to_le_bytes());
        out.extend_from_slice(&r.s.to_le_bytes());
        out.extend_from_slice(&r.d.to_le_bytes());
        out.push(r.p);
        out.push(r.e as u8);
        out.extend_from_slice(&self.bus.wram);
        out.extend_from_slice(&self.bus.cart.sram);
        for w in &self.bus.ppu.vram {
            out.extend_from_slice(&w.to_le_bytes());
        }
        for c in &self.bus.ppu.cgram {
            out.extend_from_slice(&c.to_le_bytes());
        }
        out.extend_from_slice(&self.bus.ppu.oam);
        out.extend_from_slice(&self.bus.ppu.regs);
        out.extend_from_slice(&self.bus.dma);
        out.push(self.bus.nmitimen);
        out.push(self.bus.hdma_enabled);
        out.extend_from_slice(&self.frame_count.to_le_bytes());
        out
    }

    pub fn load_state(&mut self, data: &[u8]) -> Result<(), String> {
        if data.len() < 8 || &data[0..4] != b"SFST" {
            return Err("not a snesforge save state".into());
        }
        let mut p = 8usize;
        let mut take = |n: usize| -> Result<&[u8], String> {
            if p + n > data.len() {
                return Err("truncated save state".into());
            }
            let s = &data[p..p + n];
            p += n;
            Ok(s)
        };
        let r = &mut self.cpu.r;
        r.pb = take(1)?[0];
        r.db = take(1)?[0];
        r.pc = u16::from_le_bytes(take(2)?.try_into().unwrap());
        r.a = u16::from_le_bytes(take(2)?.try_into().unwrap());
        r.x = u16::from_le_bytes(take(2)?.try_into().unwrap());
        r.y = u16::from_le_bytes(take(2)?.try_into().unwrap());
        r.s = u16::from_le_bytes(take(2)?.try_into().unwrap());
        r.d = u16::from_le_bytes(take(2)?.try_into().unwrap());
        r.p = take(1)?[0];
        r.e = take(1)?[0] != 0;

        let wram_len = self.bus.wram.len();
        self.bus.wram.copy_from_slice(take(wram_len)?);
        let sl = self.bus.cart.sram.len();
        self.bus.cart.sram.copy_from_slice(take(sl)?);
        for w in self.bus.ppu.vram.iter_mut() {
            *w = u16::from_le_bytes(take(2)?.try_into().unwrap());
        }
        for c in self.bus.ppu.cgram.iter_mut() {
            *c = u16::from_le_bytes(take(2)?.try_into().unwrap());
        }
        let oam_len = self.bus.ppu.oam.len();
        self.bus.ppu.oam.copy_from_slice(take(oam_len)?);
        self.bus.ppu.regs.copy_from_slice(take(0x40)?);
        self.bus.dma.copy_from_slice(take(0x80)?);
        self.bus.nmitimen = take(1)?[0];
        self.bus.hdma_enabled = take(1)?[0];
        self.frame_count = u64::from_le_bytes(take(8)?.try_into().unwrap());
        Ok(())
    }
}

#[derive(Clone, Debug)]
pub struct RomInfo {
    pub title: String,
    pub map: Map,
    pub rom_size: usize,
    pub sram_size: usize,
    pub has_battery: bool,
    pub coprocessor: Option<&'static str>,
}
