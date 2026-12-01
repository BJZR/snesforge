//! S-PPU1/PPU2: backgrounds (modes 0-7), sprites, mosaic, brightness.
//!
//! Rendering is scanline based: the system calls `render_line` once per visible
//! line with the register state at that moment, so HDMA-driven raster effects
//! (scroll splits, gradients) come out right.

pub const SCREEN_W: usize = 256;
pub const SCREEN_H: usize = 224;
const VRAM_WORDS: usize = 0x8000;

#[derive(Clone)]
pub struct Ppu {
    pub vram: Vec<u16>,
    pub cgram: Vec<u16>,
    pub oam: Vec<u8>,
    pub frame: Vec<u32>,
    pub regs: [u8; 0x40],

    pub vram_addr: u16,
    pub cgram_addr: u8,
    pub oam_addr: u16,

    scroll_latch: [bool; 4],
    m7_latch: u8,
    cgram_latch: bool,

    pub bg_hofs: [u16; 4],
    pub bg_vofs: [u16; 4],
    pub m7: [i16; 6],

    pub forced_blank: bool,
    pub brightness: u8,
    pub vblank: bool,
    pub nmi_enabled: bool,
    pub field: bool,
    pub interlace: bool,
    pub overscan: bool,
}

impl Default for Ppu {
    fn default() -> Self {
        Self::new()
    }
}

impl Ppu {
    pub fn new() -> Self {
        Self {
            vram: vec![0; VRAM_WORDS],
            cgram: vec![0; 0x100],
            oam: vec![0; 0x220],
            frame: vec![0; SCREEN_W * SCREEN_H],
            regs: [0; 0x40],
            vram_addr: 0,
            cgram_addr: 0,
            oam_addr: 0,
            scroll_latch: [false; 4],
            m7_latch: 0,
            cgram_latch: false,
            bg_hofs: [0; 4],
            bg_vofs: [0; 4],
            m7: [0; 6],
            forced_blank: true,
            brightness: 0,
            vblank: false,
            nmi_enabled: false,
            field: false,
            interlace: false,
            overscan: false,
        }
    }

    pub fn reset(&mut self) {
        self.regs = [0; 0x40];
        self.forced_blank = true;
        self.brightness = 0;
        self.vblank = false;
        self.bg_hofs = [0; 4];
        self.bg_vofs = [0; 4];
        self.m7 = [0; 6];
        self.vram_addr = 0;
        self.cgram_addr = 0;
        self.oam_addr = 0;
        self.scroll_latch = [false; 4];
    }

    #[inline]
    fn vram_increment(&self) -> usize {
        1 << (self.regs[0x15] & 0x03).min(2)
    }

    fn vram_word_index(&self) -> usize {
        // VMAIN bits 2-3 remap the address; the common linear case is 0.
        let remap = (self.regs[0x15] >> 2) & 3;
        let a = self.vram_addr as usize;
        match remap {
            0 => a & 0x7FFF,
            1 => ((a & 0xFF00) | ((a & 0xFF) << 3) | ((a >> 8) & 7)) & 0x7FFF,
            2 => (((a & 0xFF00) >> 3) | ((a & 0xFF) << 5)) & 0x7FFF,
            _ => (((a & 0xFF00) >> 3) | ((a & 0xFF) << 5) | ((a >> 13) & 7)) & 0x7FFF,
        }
    }

    pub fn write_reg(&mut self, addr: u8, val: u8) {
        let a = (addr & 0x3F) as usize;
        match a {
            0x00 => {
                self.brightness = val & 0x0F;
                self.forced_blank = val & 0x80 != 0;
            }
            0x01 => self.regs[a] = val,
            0x02 => self.oam_addr = (self.oam_addr & 0x100) | val as u16,
            0x03 => self.oam_addr = (self.oam_addr & 0xFF) | (((val & 1) as u16) << 8),
            0x04 => {
                // OAM is 544 bytes: 512 low-table bytes plus the 32-byte high
                // table. $2104 reaches all of it and the address wraps at 0x220.
                self.oam[(self.oam_addr as usize) % 0x220] = val;
                self.oam_addr = (self.oam_addr + 1) % 0x220;
            }
            0x05..=0x0C => self.regs[a] = val,
            0x0D..=0x14 => {
                self.regs[a] = val;
                let bg = (a - 0x0D) / 2;
                let is_v = (a - 0x0D) % 2 == 1;
                let latch = self.scroll_latch[bg];
                let t = if is_v {
                    &mut self.bg_vofs[bg]
                } else {
                    &mut self.bg_hofs[bg]
                };
                if !latch {
                    *t = (*t & 0xFF00) | val as u16;
                } else {
                    *t = (*t & 0x00FF) | ((val as u16) << 8);
                }
                self.scroll_latch[bg] = !latch;
            }
            0x15 => self.regs[a] = val,
            0x16 => self.vram_addr = (self.vram_addr & 0xFF00) | val as u16,
            0x17 => self.vram_addr = (self.vram_addr & 0x00FF) | ((val as u16) << 8),
            0x18 | 0x19 => {
                let w = self.vram_word_index();
                if a == 0x18 {
                    self.vram[w] = (self.vram[w] & 0xFF00) | val as u16;
                } else {
                    self.vram[w] = (self.vram[w] & 0x00FF) | ((val as u16) << 8);
                    let inc = self.vram_increment();
                    self.vram_addr = self.vram_addr.wrapping_add(inc as u16) & 0x7FFF;
                }
            }
            0x1A => self.regs[a] = val,
            0x1B..=0x20 => {
                let idx = (a - 0x1B) / 2;
                let cur = self.m7[idx] as u16;
                if a & 1 == 0 {
                    // even address: low byte
                    let nv = (cur & 0xFF00) | val as u16;
                    self.m7[idx] = nv as i16;
                    self.m7_latch = 1;
                } else {
                    let nv = (cur & 0x00FF) | ((val as u16) << 8);
                    self.m7[idx] = nv as i16;
                    self.m7_latch = 0;
                }
            }
            0x21 => self.cgram_addr = val,
            0x22 => {
                let i = self.cgram_addr as usize & 0xFF;
                if !self.cgram_latch {
                    self.cgram[i] = (self.cgram[i] & 0xFF00) | val as u16;
                } else {
                    self.cgram[i] = (self.cgram[i] & 0x00FF) | ((val as u16) << 8);
                    self.cgram_addr = self.cgram_addr.wrapping_add(1);
                }
                self.cgram_latch = !self.cgram_latch;
            }
            _ => self.regs[a] = val,
        }
    }

    pub fn read_reg(&mut self, addr: u8) -> u8 {
        let a = (addr & 0x3F) as usize;
        match a {
            0x38 => {
                let i = (self.oam_addr as usize) % 0x220;
                let v = self.oam[i];
                self.oam_addr = (self.oam_addr + 1) % 0x220;
                v
            }
            0x39 => {
                let w = self.vram_word_index();
                let v = self.vram[w] as u8;
                let inc = self.vram_increment();
                self.vram_addr = self.vram_addr.wrapping_add(inc as u16) & 0x7FFF;
                v
            }
            0x3A => {
                let w = self.vram_word_index();
                (self.vram[w] >> 8) as u8
            }
            0x3B => self.cgram[self.cgram_addr as usize & 0xFF] as u8,
            0x3F => {
                let v = (self.vblank as u8) << 7;
                self.vblank = false;
                v | ((self.field as u8) << 6)
            }
            _ => 0,
        }
    }

    pub fn bg_mode(&self) -> u8 {
        self.regs[0x05] & 0x07
    }

    pub fn render_line(&mut self, y: usize) {
        if y >= SCREEN_H {
            return;
        }
        let base = y * SCREEN_W;
        if self.forced_blank {
            self.frame[base..base + SCREEN_W].fill(0);
            return;
        }
        if self.brightness == 0 {
            self.frame[base..base + SCREEN_W].fill(0);
            return;
        }
        let mode = self.bg_mode();
        let mut layer = [0xFFu8; SCREEN_W];
        let mut color = [0u8; SCREEN_W];

        if mode == 7 {
            self.render_mode7(y, &mut layer, &mut color);
        } else {
            let bpp = bg_bpp(mode);
            let count = match mode {
                0 => 4,
                1..=5 => 2,
                6 => 1,
                _ => 0,
            };
            let tm = self.regs[0x2C];
            for (bg, bits) in bpp.iter().copied().take(count).enumerate() {
                if bits != 0 && tm & (1 << bg) != 0 {
                    self.render_bg(y, bg, bits, mode, &mut layer, &mut color);
                }
            }
        }
        if self.regs[0x2C] & 0x10 != 0 {
            self.render_sprites(y, &mut layer, &mut color);
        }

        let bright = self.brightness as u32;
        for (x, index) in color.iter().copied().enumerate() {
            let c = self.cgram[index as usize];
            let r = ((c & 0x1F) as u32 * bright / 15 * 255) / 31;
            let g = (((c >> 5) & 0x1F) as u32 * bright / 15 * 255) / 31;
            let b = (((c >> 10) & 0x1F) as u32 * bright / 15 * 255) / 31;
            self.frame[base + x] = (r << 16) | (g << 8) | b;
        }
    }

    fn render_bg(
        &self,
        y: usize,
        bg: usize,
        bits: u8,
        mode: u8,
        layer: &mut [u8],
        color: &mut [u8],
    ) {
        let sc = self.regs[0x07 + bg];
        let tilemap_words = (((sc as usize >> 2) & 0x1F) * 0x400) / 2;
        let screen_size = sc & 3;
        let char_base_words = if bg < 2 {
            ((self.regs[0x0B] as usize >> (bg * 4)) & 0x0F) * 0x1000 / 2
        } else {
            ((self.regs[0x0C] as usize >> ((bg - 2) * 4)) & 0x0F) * 0x1000 / 2
        };
        let hofs = self.bg_hofs[bg] as usize;
        let vofs = self.bg_vofs[bg] as usize;
        let big_tiles = mode == 1 && bg < 2;

        // $2106: low nibble is the block size minus one, high nibble enables
        // mosaic per BG. Sampling one pixel per block is what makes a scanline
        // renderer produce real blocks instead of smeared edges.
        let mosaic = self.regs[0x06];
        let block = (mosaic & 0x0F) as usize + 1;
        let mosaic_on = (mosaic >> (4 + bg)) & 1 != 0;

        for x in 0..SCREEN_W {
            let sample_x = if mosaic_on { x - x % block } else { x };
            let sample_y = if mosaic_on { y - y % block } else { y };
            let sx = (sample_x + hofs) & 0x3FF;
            let sy = (sample_y + vofs) & 0x3FF;
            let mut tx = sx >> 3;
            let mut ty = sy >> 3;
            let quadrant = match screen_size {
                0 => 0,
                1 => (tx / 32) << 1,
                2 => (ty / 32) << 1,
                3 => ((tx / 32) << 1) | ((ty / 32) << 2),
                _ => 0,
            };
            tx %= 32;
            ty %= 32;
            let map_word = tilemap_words + quadrant * 0x200 + ty * 32 + tx;
            let entry = self.vram[map_word & 0x7FFF];
            let mut tile = (entry & 0x3FF) as usize;
            let pal = ((entry >> 10) & 7) as usize;
            let prio = ((entry >> 12) & 3) as u8;
            let flip_x = entry & 0x4000 != 0;
            let flip_y = entry & 0x8000 != 0;

            let mut px = sx & 7;
            let mut py = sy & 7;
            let mut qx = (sx >> 3) & 1;
            let mut qy = (sy >> 3) & 1;
            if flip_x {
                px = 7 - px;
                qx ^= 1;
            }
            if flip_y {
                py = 7 - py;
                qy ^= 1;
            }
            if big_tiles {
                // Mode 1's BG1/BG2 use 16x16 characters: the map entry names
                // the top-left 8x8 tile of a 2x2 block.
                tile = (tile & !3) + qy * 2 + qx;
            }
            let idx = self.tile_pixel(char_base_words, tile, px, py, bits);
            if idx == 0 {
                continue;
            }
            let pal_index = if bits == 8 {
                idx as usize
            } else {
                (pal << bits) | idx as usize
            };
            let rank: u8 = match bg {
                0 => 3,
                1 => 2,
                2 => 1,
                _ => 0,
            };
            let score = (prio << 3) | rank;
            if std::env::var("SF_DBG").is_ok() && y == 0 && x < 20 {
                eprintln!("DBG x={x} sx={sx} tx={tx} ty={ty} entry={entry:04X} tile={tile} px={px} py={py} qx={qx} qy={qy} base={char_base_words} idx={idx} pal={pal} score={score}");
            }
            if layer[x] == 0xFF || score >= layer[x] {
                layer[x] = score;
                color[x] = pal_index as u8;
            }
        }
    }

    fn render_mode7(&self, y: usize, layer: &mut [u8], color: &mut [u8]) {
        let a = self.m7[0] as i32;
        let b = self.m7[1] as i32;
        let c = self.m7[2] as i32;
        let d = self.m7[3] as i32;
        let hofs = self.bg_hofs[0] as i32;
        let vofs = self.bg_vofs[0] as i32;
        let ext_bg = self.regs[0x1A] & 0x80 != 0;

        for x in 0..SCREEN_W {
            let xr = (x as i32) - 128 - hofs;
            let yr = (y as i32) - 112 - vofs;
            let ox = (a * xr + b * yr) >> 8;
            let oy = (c * xr + d * yr) >> 8;
            let px = (ox & 0x3FF) as usize;
            let py = (oy & 0x3FF) as usize;
            let tile = (py / 8) * 128 + (px / 8);
            let idx = self.vram[(tile * 64 + (py & 7) * 8 + (px & 7)) & 0x7FFF] as u8;
            if idx == 0 && !ext_bg {
                continue;
            }
            layer[x] = 0x3B;
            color[x] = idx;
        }
    }

    #[inline]
    fn tile_pixel(&self, char_base: usize, tile: usize, px: usize, py: usize, bits: u8) -> u8 {
        let words_per_tile = bits as usize * 4;
        let base = char_base + tile * words_per_tile;
        let mut v = 0u8;
        for p in 0..(bits / 2) as usize {
            let w = self.vram[(base + p * 8 + py) & 0x7FFF];
            let bit = 7 - px;
            let lo = ((w >> bit) & 1) as u8;
            let hi = ((w >> (bit + 8)) & 1) as u8;
            v |= (lo | (hi << 1)) << (p * 2);
        }
        v
    }

    fn render_sprites(&self, y: usize, layer: &mut [u8], color: &mut [u8]) {
        let obsel = self.regs[0x01];
        let char_base_words = ((obsel >> 5) as usize & 7) * 0x2000 / 2;
        let name_select = (obsel >> 4) & 1;
        let (small, large) = sprite_sizes((obsel >> 1) & 7);
        let bits: u8 = if name_select != 0 { 8 } else { 4 };

        for i in 0..128usize {
            let o = i * 4;
            let sy = self.oam[o + 1] as i32;
            let hi = self.oam[0x200 + (i / 4)];
            let hi_bits = (hi >> ((i % 4) * 2)) & 3;
            let x_high = hi_bits & 1 != 0;
            let is_large = hi_bits & 2 != 0;
            let (w, h) = if is_large { large } else { small };
            let top = sy;
            if (y as i32) < top || (y as i32) >= top + h as i32 {
                continue;
            }
            let attr = self.oam[o + 3];
            let prio = (attr >> 4) & 3;
            let pal = (attr & 0x0E) as usize;
            let flip_x = attr & 0x40 != 0;
            let flip_y = attr & 0x80 != 0;
            let base_tile = self.oam[o + 2] as usize;
            let row = (y as i32 - top) as usize;

            for col in 0..w {
                let mut px = col;
                let mut py = row;
                if flip_x {
                    px = w - 1 - px;
                }
                if flip_y {
                    py = h - 1 - py;
                }
                let screen_x = self.oam[o] as i32 + (if x_high { 256 } else { 0 }) + col as i32;
                if !(0..SCREEN_W as i32).contains(&screen_x) {
                    continue;
                }
                let tiles_per_row = w / 8;
                let t = base_tile + (py / 8) * tiles_per_row + (px / 8);
                let idx = self.tile_pixel(char_base_words, t, px & 7, py & 7, bits);
                if idx == 0 {
                    continue;
                }
                let color_index = if bits == 8 {
                    idx as usize
                } else {
                    0x80 + pal * 16 + idx as usize
                };
                let score = (prio << 3) | 4;
                let x = screen_x as usize;
                if layer[x] == 0xFF || score >= layer[x] {
                    layer[x] = score;
                    color[x] = color_index as u8;
                }
            }
        }
    }
}

fn bg_bpp(mode: u8) -> [u8; 4] {
    match mode {
        0 => [2, 2, 2, 2],
        1 => [4, 4, 2, 0],
        2 => [4, 4, 0, 0],
        3 => [8, 4, 0, 0],
        4 => [8, 2, 0, 0],
        5 => [4, 2, 0, 0],
        6 => [4, 0, 0, 0],
        _ => [8, 0, 0, 0],
    }
}

fn sprite_sizes(s: u8) -> ((usize, usize), (usize, usize)) {
    match s {
        0 => ((8, 8), (16, 16)),
        1 => ((8, 8), (32, 32)),
        2 => ((8, 8), (64, 64)),
        3 => ((16, 16), (32, 32)),
        4 => ((16, 16), (64, 64)),
        5 => ((32, 32), (64, 64)),
        6 => ((16, 32), (32, 64)),
        _ => ((16, 32), (32, 32)),
    }
}
