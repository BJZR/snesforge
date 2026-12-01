//! System bus: memory map, PPU/APU ports, joypads, DMA and HDMA.

use crate::apu::Apu;
use crate::cart::Cart;
use crate::cpu::Cpu;
use crate::ppu::Ppu;

pub const JOY_B: u16 = 0x8000;
pub const JOY_Y: u16 = 0x4000;
pub const JOY_SELECT: u16 = 0x2000;
pub const JOY_START: u16 = 0x1000;
pub const JOY_UP: u16 = 0x0800;
pub const JOY_DOWN: u16 = 0x0400;
pub const JOY_LEFT: u16 = 0x0200;
pub const JOY_RIGHT: u16 = 0x0100;
pub const JOY_A: u16 = 0x0080;
pub const JOY_X: u16 = 0x0040;
pub const JOY_L: u16 = 0x0020;
pub const JOY_R: u16 = 0x0010;

pub struct Bus {
    pub wram: Vec<u8>,
    pub cart: Cart,
    pub ppu: Ppu,
    pub apu: Apu,

    pub dma: [u8; 0x80],
    pub dma_enabled: u8,
    pub hdma_enabled: u8,
    pub hdma_run: [bool; 8],
    pub hdma_addr: [u16; 8],
    pub hdma_line: [u8; 8],

    pub nmitimen: u8,
    pub hvbjoy: u8,
    pub wram_addr: u32,
    pub wram_latch: bool,
    pub open_bus: u8,
    pub io: [u8; 0x100],

    pub joy: [u16; 2],
    pub joy_strobe: bool,
    pub joy_shift: [u16; 2],
    pub joy_count: u8,
    pub joy_auto_read: bool,

    pub dips: u8,
}

impl Bus {
    pub fn new(cart: Cart) -> Self {
        Self {
            wram: vec![0; 0x20000],
            cart,
            ppu: Ppu::new(),
            apu: Apu::new(),
            dma: [0; 0x80],
            dma_enabled: 0,
            hdma_enabled: 0,
            hdma_run: [false; 8],
            hdma_addr: [0; 8],
            hdma_line: [0; 8],
            nmitimen: 0,
            hvbjoy: 0,
            wram_addr: 0,
            wram_latch: false,
            open_bus: 0,
            io: [0; 0x100],
            joy: [0; 2],
            joy_strobe: false,
            joy_shift: [0; 2],
            joy_count: 24,
            joy_auto_read: false,
            dips: 0,
        }
    }

    pub fn set_buttons(&mut self, player: usize, buttons: u16) {
        if player < 2 {
            self.joy[player] = buttons;
        }
    }

    #[inline]
    pub fn read(&mut self, addr: u32) -> u8 {
        let bank = (addr >> 16) as u8;
        let a = (addr & 0xFFFF) as u16;
        let v = match bank {
            0x7E | 0x7F => self.wram[((bank as usize & 1) << 16) | a as usize],
            0x00..=0x3F | 0x80..=0xBF => {
                if a < 0x2000 {
                    self.wram[a as usize & 0x1FFF]
                } else if a < 0x2200 {
                    self.read_io(a)
                } else if a < 0x4000 {
                    if (0x2200..0x4000).contains(&a) && a < 0x4000 {
                        // PPU register mirror.
                        let off = (a & 0xFF) as u8;
                        if (0x40..=0x43).contains(&off) {
                            self.apu.read_port(off - 0x40)
                        } else {
                            self.ppu.read_reg(off)
                        }
                    } else {
                        self.open_bus
                    }
                } else if a < 0x4200 {
                    self.read_joy(a)
                } else if a < 0x4400 {
                    self.read_io(a)
                } else if a < 0x6000 {
                    self.open_bus
                } else if a < 0x8000 {
                    if let Some(o) = self.cart.sram_offset(addr) {
                        self.cart.sram[o]
                    } else if let Some(o) = self.cart.rom_offset(addr) {
                        self.cart.rom[o]
                    } else {
                        self.open_bus
                    }
                } else if let Some(o) = self.cart.sram_offset(addr) {
                    self.cart.sram[o]
                } else if let Some(o) = self.cart.rom_offset(addr) {
                    self.cart.rom[o]
                } else {
                    self.open_bus
                }
            }
            0x40..=0x6F | 0xC0..=0xFF => {
                if let Some(o) = self.cart.sram_offset(addr) {
                    self.cart.sram[o]
                } else if let Some(o) = self.cart.rom_offset(addr) {
                    self.cart.rom[o]
                } else {
                    self.open_bus
                }
            }
            0x70..=0x7D => {
                if let Some(o) = self.cart.sram_offset(addr) {
                    self.cart.sram[o]
                } else {
                    self.open_bus
                }
            }
        };
        self.open_bus = v;
        v
    }

    fn read_joy(&mut self, a: u16) -> u8 {
        match a {
            0x4016 => {
                let bit = if self.joy_count < 16 {
                    (self.joy_shift[0] >> (15 - self.joy_count)) & 1
                } else {
                    0
                } as u8;
                if !self.joy_strobe {
                    self.joy_count = self.joy_count.saturating_add(1);
                }
                bit | (self.open_bus & 0xFE)
            }
            0x4017 => {
                let bit = if self.joy_count < 16 {
                    (self.joy_shift[1] >> (15 - self.joy_count)) & 1
                } else {
                    0
                } as u8;
                bit | (self.open_bus & 0xFE)
            }
            0x4218 | 0x4219 => (self.joy[0] >> 8) as u8,
            0x421A | 0x421B => self.joy[0] as u8,
            0x421C | 0x421D => (self.joy[1] >> 8) as u8,
            0x421E | 0x421F => self.joy[1] as u8,
            _ => self.open_bus,
        }
    }

    fn read_io(&mut self, a: u16) -> u8 {
        match a {
            0x2140..=0x2143 => self.apu.read_port((a - 0x2140) as u8),
            0x2100..=0x213F => self.ppu.read_reg((a & 0xFF) as u8),
            0x2180 => {
                let v = self.wram[(self.wram_addr & 0x1FFFF) as usize];
                self.wram_addr = (self.wram_addr + 1) & 0x1FFFF;
                v
            }
            0x4200 => self.nmitimen,
            0x4210 => {
                let v = if self.ppu.vblank { 0x80 } else { 0 } | (self.ppu.field as u8) << 6;
                self.ppu.vblank = false;
                v | (self.open_bus & 0x7F)
            }
            0x4211 => 0,
            0x4212 => self.hvbjoy,
            0x4213 => self.dips,
            0x4218..=0x421F => self.read_joy(a),
            _ => self.open_bus,
        }
    }

    #[inline]
    pub fn write(&mut self, addr: u32, val: u8) {
        let bank = (addr >> 16) as u8;
        let a = (addr & 0xFFFF) as u16;
        match bank {
            0x7E | 0x7F => {
                self.wram[((bank as usize & 1) << 16) | a as usize] = val;
            }
            0x00..=0x3F | 0x80..=0xBF => {
                if a < 0x2000 {
                    self.wram[a as usize & 0x1FFF] = val;
                } else if a < 0x2200 {
                    self.write_io(a, val);
                } else if a < 0x4000 {
                    let off = (a & 0xFF) as u8;
                    if (0x40..=0x43).contains(&off) {
                        self.apu.write_port(off - 0x40, val);
                    } else {
                        self.ppu.write_reg(off, val);
                    }
                } else if a < 0x4200 {
                    if a == 0x4016 {
                        self.joy_strobe = val & 1 != 0;
                        if self.joy_strobe {
                            self.joy_shift = self.joy;
                            self.joy_count = 0;
                        }
                    }
                } else if a < 0x4400 {
                    self.write_io(a, val);
                } else if a < 0x6000 {
                    // No expansion device.
                } else if let Some(o) = self.cart.sram_offset(addr) {
                    self.cart.sram[o] = val;
                    self.cart.sram_dirty = true;
                }
            }
            0x40..=0x6F | 0xC0..=0xFF | 0x70..=0x7D => {
                if let Some(o) = self.cart.sram_offset(addr) {
                    if o < self.cart.sram.len() {
                        self.cart.sram[o] = val;
                        self.cart.sram_dirty = true;
                    }
                }
            }
        }
        self.open_bus = val;
    }

    fn write_io(&mut self, a: u16, val: u8) {
        match a {
            0x2100..=0x213F => {
                let off = (a & 0xFF) as u8;
                if (0x40..=0x43).contains(&off) {
                    self.apu.write_port(off - 0x40, val);
                } else {
                    self.ppu.write_reg(off, val);
                }
            }
            0x2140..=0x2143 => self.apu.write_port((a - 0x2140) as u8, val),
            0x2180 => {
                self.wram[(self.wram_addr & 0x1FFFF) as usize] = val;
                self.wram_addr = (self.wram_addr + 1) & 0x1FFFF;
            }
            0x2181 => {
                self.wram_addr = (self.wram_addr & 0x1FF00) | val as u32;
                self.wram_latch = true;
            }
            0x2182 => {
                self.wram_addr = (self.wram_addr & 0x100FF) | ((val as u32) << 8);
                self.wram_latch = true;
            }
            0x2183 => {
                self.wram_addr = (self.wram_addr & 0x0FFFF) | (((val as u32) & 1) << 16);
                self.wram_latch = true;
            }
            0x4200 => {
                self.nmitimen = val;
                self.ppu.nmi_enabled = val & 0x80 != 0;
            }
            0x4201 => {}
            0x4202 => {
                self.wram_addr = (self.wram_addr & 0x1FF00) | val as u32;
                self.wram_latch = true;
            }
            0x4203 => {
                self.wram_addr = (self.wram_addr & 0x100FF) | ((val as u32) << 8);
                self.wram_latch = true;
            }
            0x4204..=0x4206 => {}
            0x420B => {
                self.dma_enabled = val;
                for ch in 0..8 {
                    if val & (1 << ch) != 0 {
                        self.run_dma(ch as usize);
                    }
                }
                self.dma_enabled = 0;
            }
            0x420C => {
                self.hdma_enabled = val;
                for ch in 0..8 {
                    if val & (1 << ch) != 0 {
                        self.hdma_run[ch] = true;
                        let base = ch * 0x10;
                        self.hdma_addr[ch] =
                            (self.dma[base] as u16) | ((self.dma[base + 1] as u16) << 8);
                        self.hdma_line[ch] = 0;
                    } else {
                        self.hdma_run[ch] = false;
                    }
                }
            }
            0x420D => {}
            0x4300..=0x437F => {
                let idx = (a - 0x4300) as usize;
                self.dma[idx] = val;
            }
            _ => {}
        }
    }

    #[inline]
    pub fn read16(&mut self, addr: u32) -> u16 {
        let lo = self.read(addr) as u16;
        let hi = self.read(addr.wrapping_add(1)) as u16;
        lo | (hi << 8)
    }

    #[inline]
    pub fn write16(&mut self, addr: u32, v: u16) {
        self.write(addr, v as u8);
        self.write(addr.wrapping_add(1), (v >> 8) as u8);
    }

    /// Execute one general-purpose DMA channel.
    pub fn run_dma(&mut self, ch: usize) {
        let base = ch * 0x10;
        let ctrl = self.dma[base];
        let b_addr = self.dma[base + 1] as u32;
        let src_lo = (self.dma[base + 2] as u32) | ((self.dma[base + 3] as u32) << 8);
        let src_bank = self.dma[base + 4] as u32;
        let count = (self.dma[base + 5] as u16) | ((self.dma[base + 6] as u16) << 8);
        if count == 0 {
            return;
        }
        let mode = (ctrl >> 4) & 7;
        let pattern: &[u32] = match mode {
            0 => &[0],
            1 => &[0, 1],
            2 => &[0, 0],
            3 => &[0, 0, 1, 1],
            4 => &[0, 1, 2, 3],
            5 => &[0, 1, 0, 1],
            6 => &[0, 0],
            _ => &[0, 1, 2, 3],
        };
        let mut src = (src_bank << 16) | (src_lo & 0xFFFF);
        for i in 0..count as u32 {
            let v = self.read(src);
            let dest = b_addr + pattern[(i as usize) % pattern.len()];
            self.write_ppu_port(dest, v);
            src = src.wrapping_add(1) & 0xFFFFFF;
        }
        let decrement = ctrl & 0x08 != 0;
        // Store the post-transfer address back into the channel registers.
        let new_addr = src & 0xFFFF;
        self.dma[base + 2] = new_addr as u8;
        self.dma[base + 3] = (new_addr >> 8) as u8;
        if decrement {
            // Fixed-source transfers keep A in place; nothing to restore.
        }
    }

    #[inline]
    fn write_ppu_port(&mut self, addr: u32, val: u8) {
        let a = (addr & 0xFF) as u8;
        if (0x40..=0x43).contains(&a) {
            self.apu.write_port(a - 0x40, val);
        } else {
            self.ppu.write_reg(a, val);
        }
    }

    /// Run HDMA for the start of a scanline.
    pub fn hdma_scanline(&mut self) {
        if self.hdma_enabled == 0 {
            return;
        }
        for ch in 0..8 {
            if self.hdma_enabled & (1 << ch) == 0 {
                continue;
            }
            let base = ch * 0x10;
            let ctrl = self.dma[base];
            let dest = self.dma[base + 3] as u32;
            let mode = ctrl >> 4 & 7;
            let table = ((self.dma[base + 4] as u32) << 16) | self.hdma_addr[ch] as u32;

            if self.hdma_line[ch] == 0 {
                let count = self.read(table);
                self.hdma_addr[ch] = self.hdma_addr[ch].wrapping_add(1);
                self.hdma_line[ch] = count;
                self.hdma_run[ch] = count != 0;
                if count == 0 {
                    continue;
                }
                let line = table.wrapping_add(1);
                for i in 0..hdma_units(mode) {
                    let v = self.read(line.wrapping_add(i as u32));
                    self.write_ppu_port(dest, v);
                }
                let adv = 1 + hdma_units(mode) as u16;
                self.hdma_addr[ch] = self.hdma_addr[ch].wrapping_add(adv);
                if self.hdma_line[ch] != 0x80 {
                    self.hdma_line[ch] -= 1;
                }
            } else {
                // Repeat or run a new line.
                let line = table;
                for i in 0..hdma_units(mode) {
                    let v = self.read(line.wrapping_add(i as u32));
                    self.write_ppu_port(dest, v);
                }
                let adv = hdma_units(mode) as u16;
                self.hdma_addr[ch] = self.hdma_addr[ch].wrapping_add(adv);
                if self.hdma_line[ch] != 0x80 {
                    self.hdma_line[ch] -= 1;
                }
            }
        }
    }
}

fn hdma_units(mode: u8) -> usize {
    match mode {
        0 => 1,
        1 => 2,
        2 => 2,
        3 => 4,
        4 => 4,
        5 => 4,
        6 => 3,
        7 => 4,
        _ => 1,
    }
}

/// Convenience wrapper used by savestates.
impl Bus {
    pub fn cpu_reset(&mut self, cpu: &mut Cpu) {
        self.ppu.reset();
        cpu.reset(self);
    }
}
