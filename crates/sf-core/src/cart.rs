//! Cartridge loading, header parsing and memory mapping.

use std::io;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Map {
    LoRom,
    HiRom,
    ExHiRom,
}

#[derive(Clone, Debug)]
pub struct Cart {
    pub rom: Vec<u8>,
    pub map: Map,
    pub sram: Vec<u8>,
    pub title: String,
    pub has_battery: bool,
    /// Set when the game writes SRAM; the frontend uses it to flush .srm files.
    pub sram_dirty: bool,
    /// True when the ROM looks like an SA-1 or other coprocessor title.
    pub coprocessor: Option<&'static str>,
}

impl Cart {
    pub fn empty() -> Self {
        let mut rom = vec![0u8; 0x10000];
        // A minimal "no cartridge" reset vector so the core can boot without a ROM.
        rom[0x7FFC] = 0x00;
        rom[0x7FFD] = 0x80;
        Self {
            rom,
            map: Map::LoRom,
            sram: vec![0u8; 0x2000],
            title: "No cartridge".into(),
            has_battery: false,
            sram_dirty: false,
            coprocessor: None,
        }
    }

    pub fn from_bytes(data: &[u8]) -> io::Result<Self> {
        if data.len() < 0x8000 {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "ROM is smaller than 32 KiB",
            ));
        }
        // Copier (SMC) header: 512 bytes prepended.
        let rom = if data.len() % 0x8000 == 512 {
            data[512..].to_vec()
        } else {
            data.to_vec()
        };

        let map = detect_map(&rom);
        let score_addr = match map {
            Map::LoRom => 0x7FC0,
            Map::HiRom => 0xFFC0,
            Map::ExHiRom => 0x40FFC0,
        };
        let header = &rom[score_addr.min(rom.len().saturating_sub(1))..];
        let title = if header.len() >= 21 {
            String::from_utf8_lossy(&header[..21])
                .trim_end_matches('\0')
                .trim()
                .to_string()
        } else {
            String::new()
        };
        let map_byte = header.get(21).copied().unwrap_or(0);
        let rom_type = header.get(22).copied().unwrap_or(0);
        let sram_exp = header.get(24).copied().unwrap_or(0);
        let sram_size = if sram_exp == 0 {
            0x2000
        } else {
            (0x400usize << (sram_exp & 7).min(6)).clamp(0x800, 0x20000)
        };

        let coprocessor = match rom_type {
            0x13 | 0x14 | 0x15 | 0x1A => Some("SuperFX"),
            0x23 => Some("SA-1"),
            0x43 | 0x45 => Some("S-DD1"),
            0x35 => Some("S-RTC"),
            0x02 => Some("DSP-1"),
            _ => None,
        };
        let _ = map_byte;

        Ok(Self {
            rom,
            map,
            sram: vec![0u8; sram_size],
            title,
            has_battery: rom_type & 0x10 != 0 || matches!(rom_type, 0x02 | 0x13 | 0x23),
            sram_dirty: false,
            coprocessor,
        })
    }

    #[inline]
    pub fn rom_len(&self) -> usize {
        self.rom.len()
    }

    /// Map a CPU address to a ROM offset, if the address selects cartridge ROM.
    #[inline]
    pub fn rom_offset(&self, addr: u32) -> Option<usize> {
        let bank = (addr >> 16) as u8;
        let off = (addr & 0xFFFF) as usize;
        let b = bank as usize;
        let raw = match self.map {
            Map::LoRom => {
                // $00-$7D and $80-$FF, upper half of each bank.
                if bank <= 0x7D || bank >= 0x80 {
                    if off >= 0x8000 {
                        ((b & 0x7F) * 0x8000) + (off - 0x8000)
                    } else {
                        return None;
                    }
                } else {
                    return None;
                }
            }
            Map::HiRom => (b & 0x3F) * 0x10000 + off,
            Map::ExHiRom => {
                if bank >= 0xC0 {
                    (b - 0xC0) * 0x10000 + off + 0x400000
                } else {
                    (b & 0x3F) * 0x10000 + off
                }
            }
        };
        if raw < self.rom.len() {
            Some(raw)
        } else {
            // Mirroring for undersized ROMs.
            if self.rom.len() >= 0x8000 && self.map == Map::LoRom && off >= 0x8000 {
                Some(((b & 0x7F) * 0x8000 + (off - 0x8000)) % self.rom.len())
            } else {
                None
            }
        }
    }

    /// Map a CPU address to SRAM, if the address selects cartridge RAM.
    #[inline]
    pub fn sram_offset(&self, addr: u32) -> Option<usize> {
        if self.sram.is_empty() {
            return None;
        }
        let bank = (addr >> 16) as u8;
        let off = (addr & 0xFFFF) as usize;
        match self.map {
            Map::LoRom => {
                let in_sram_bank = (bank & 0x7F) < 0x40;
                let hit = (0x6000..0x8000).contains(&off) || (bank & 0x7F) >= 0x70 && off < 0x8000;
                if in_sram_bank && hit {
                    Some(((bank & 0x7F) as usize * 0x8000 + off) % self.sram.len())
                } else {
                    None
                }
            }
            Map::HiRom | Map::ExHiRom => {
                if (0x20..=0x3F).contains(&(bank & 0x7F)) || (0xA0..=0xBF).contains(&bank) {
                    Some((((bank & 0x3F) as usize - 0x20) * 0x10000 + off) % self.sram.len())
                } else if (0x6000..0x8000).contains(&off) && (bank & 0x7F) < 0x40 {
                    Some((off - 0x6000) % self.sram.len())
                } else {
                    None
                }
            }
        }
    }
}

fn detect_map(rom: &[u8]) -> Map {
    fn score(rom: &[u8], base: usize) -> i32 {
        if rom.len() < base + 0x20 {
            return -1000;
        }
        let h = &rom[base..base + 0x20];
        let mut s = 0;
        let checksum = u16::from_le_bytes([h[0x1E], h[0x1F]]);
        let complement = u16::from_le_bytes([h[0x1C], h[0x1D]]);
        if checksum.wrapping_add(complement) == 0xFFFF {
            s += 8;
        }
        let mode = h[0x15];
        match mode & 0x0F {
            0 | 2 | 3 | 5 => s += 4,
            1 | 4 | 6 | 7 | 9 | 0xA => s += 0,
            _ => s -= 2,
        }
        // Title should be printable ASCII or spaces.
        let printable = h[..21]
            .iter()
            .filter(|c| (0x20..=0x7E).contains(*c) || **c == 0)
            .count();
        if printable >= 18 {
            s += 2;
        }
        s
    }
    let lo = score(rom, 0x7FC0);
    let hi = score(rom, 0xFFC0);
    let ex = score(rom, 0x40FFC0);
    if ex > lo && ex > hi {
        Map::ExHiRom
    } else if hi > lo {
        Map::HiRom
    } else {
        Map::LoRom
    }
}
