#!/usr/bin/env python3
"""Build demo/demo.sfc: a self-contained LoROM demo that exercises the PPU,
CGRAM, DMA and the CPU. All art is generated here, so the ROM is original
content (no game data) and safe to distribute with the project.

    python3 tools/make_demo.py [out.sfc]
"""
import struct
import sys
import pathlib

ROM_SIZE = 0x8000
DATA_BASE = 0x9000  # CPU address of the generated art tables (bank 0)

# --- 65816 mini assembler ------------------------------------------------

class Asm:
    def __init__(self, org=0x8000):
        self.org = org
        self.buf = bytearray()
        self.labels = {}
        self.fixups = []

    def pc(self):
        return self.org + len(self.buf)

    def label(self, name):
        self.labels[name] = self.pc()

    def emit(self, *bs):
        self.buf.extend(bs)

    def imm8(self, name, opcode, value):
        self.emit(opcode, value & 0xFF)

    def lda_imm(self, v): self.emit(0xA9, v & 0xFF)
    def ldx_imm16(self, v): self.emit(0xA2, v & 0xFF, (v >> 8) & 0xFF)
    def ldy_imm(self, v): self.emit(0xA0, v & 0xFF)
    def cpx_imm16(self, v): self.emit(0xE0, v & 0xFF, (v >> 8) & 0xFF)
    def sta_abs(self, addr): self.emit(0x8D, addr & 0xFF, (addr >> 8) & 0xFF)
    def stz_abs(self, addr): self.emit(0x9C, addr & 0xFF, (addr >> 8) & 0xFF)
    def lda_absx(self, addr): self.emit(0xBD, addr & 0xFF, (addr >> 8) & 0xFF)
    def rep(self, mask): self.emit(0xC2, mask)
    def sep(self, mask): self.emit(0xE2, mask)
    def inx(self): self.emit(0xE8)
    def iny(self): self.emit(0xC8)
    def sei(self): self.emit(0x78)
    def nop(self): self.emit(0xEA)
    def jmp(self, target):
        self.emit(0x4C)
        self.fixups.append((len(self.buf), target))
        self.emit(0, 0)
    def bne(self, target):
        self.emit(0xD0)
        self.fixups.append((len(self.buf), target, "rel"))
        self.emit(0)

    def resolve(self):
        for fx in self.fixups:
            if fx[-1] == "rel":
                pos, target = fx[0], fx[1]
                dest = self.labels[target]
                here = self.org + pos + 1
                off = dest - here
                assert -128 <= off <= 127, f"branch out of range: {target}"
                self.buf[pos] = off & 0xFF
            else:
                pos, target = fx
                dest = self.labels[target]
                self.buf[pos] = dest & 0xFF
                self.buf[pos + 1] = (dest >> 8) & 0xFF
        return bytes(self.buf)


def bgr555(r, g, b):
    return (r & 0x1F) | ((g & 0x1F) << 5) | ((b & 0x1F) << 10)


HUE = [
    (31, 4, 4),    # red
    (31, 16, 2),   # orange
    (31, 31, 4),   # yellow
    (6, 31, 6),    # green
    (4, 31, 31),   # cyan
    (6, 10, 31),   # blue
    (18, 6, 31),   # violet
    (31, 6, 24),   # magenta
]


def make_palette():
    """Eight 16-colour palettes: one hue each, as a 16-step ramp."""
    out = bytearray()
    for (r, g, b) in HUE:
        for level in range(16):
            k = level / 15.0
            out += struct.pack("<H", bgr555(int(r * k), int(g * k), int(b * k)))
    assert len(out) == 8 * 16 * 2
    return bytes(out)


def tile_pixels(kind, x, y):
    """Colour index (0-15) for pixel (x, y) of tile `kind`.

    The demo keeps every index at 4 or above so the 16-step ramps stay
    readable instead of washing out to black."""
    if kind == 0:
        return 15
    if kind == 1:
        return 10 if ((x >> 1) + (y >> 1)) & 1 else 4
    if kind == 2:
        return 4 + ((x + y) & 3) * 3
    if kind == 3:
        return 15 if x in (0, 7) or y in (0, 7) else 3
    if kind == 4:
        return 13 if (x in (1, 6) and y in (1, 6)) else 2
    if kind == 5:
        return 4 + (x & 3) * 3
    if kind == 6:
        return 4 + (y & 3) * 3
    return 4 + ((x * 3 + y * 5) & 3) * 3


def make_tiles():
    out = bytearray()
    for kind in range(8):
        planes = [[0] * 8 for _ in range(4)]
        for y in range(8):
            for x in range(8):
                c = tile_pixels(kind, x, y) & 0x0F
                for p in range(4):
                    planes[p][y] |= ((c >> p) & 1) << (7 - x)
        # 4bpp layout: planes 0/1 interleaved by row, then planes 2/3.
        for y in range(8):
            out += bytes([planes[0][y], planes[1][y]])
        for y in range(8):
            out += bytes([planes[2][y], planes[3][y]])
    return bytes(out)


def make_tilemap():
    """32x32 map: colour patches with a diagonal weave of tile patterns."""
    out = bytearray()
    for ty in range(32):
        for tx in range(32):
            tile = ((tx >> 2) + (ty >> 2)) & 7
            pal = (((tx >> 3) ^ (ty >> 3)) + (ty >> 4)) & 7
            entry = tile | (pal << 10)
            out += struct.pack("<H", entry)
    return bytes(out)


def build():
    palette = make_palette()
    tiles = make_tiles()
    tilemap = make_tilemap()
    # VRAM layout: tiles at word 0, tilemap at word 0x400 (the smallest legal
    # BG tilemap base on real hardware is 0x400 words).
    pad = b"\x00" * (0x800 - len(tiles))
    art = palette + tiles + pad + tilemap
    art_addr = DATA_BASE

    a = Asm(0x8000)
    a.sei()
    a.lda_imm(0x8F)          # force blank, brightness 0
    a.sta_abs(0x2100)
    a.lda_imm(0x01)          # mode 1: BG1/BG2 4bpp
    a.sta_abs(0x2105)
    a.lda_imm(0x00)          # BG1/BG2 character base = word 0
    a.sta_abs(0x210B)
    a.lda_imm(0x08)          # BG1 tilemap at byte $0800 (word $0400), 32x32
    a.sta_abs(0x2107)

    # Palette via DMA channel 1 (mode 0, one register: $2122).
    a.lda_imm(0x00)
    a.sta_abs(0x2121)
    a.lda_imm(0x00); a.sta_abs(0x4310)
    a.lda_imm(0x22); a.sta_abs(0x4311)
    a.lda_imm(art_addr & 0xFF); a.sta_abs(0x4312)
    a.lda_imm((art_addr >> 8) & 0xFF); a.sta_abs(0x4313)
    a.lda_imm(0x00); a.sta_abs(0x4314)
    a.lda_imm(len(palette) & 0xFF); a.sta_abs(0x4315)
    a.lda_imm((len(palette) >> 8) & 0xFF); a.sta_abs(0x4316)

    # Tiles + tilemap via DMA channel 0 (mode 1 = alternating $2118/$2119).
    a.lda_imm(0x00)
    a.sta_abs(0x2116)
    a.sta_abs(0x2117)
    a.lda_imm(0x10); a.sta_abs(0x4300)
    a.lda_imm(0x18); a.sta_abs(0x4301)
    a.lda_imm((art_addr + len(palette)) & 0xFF); a.sta_abs(0x4302)
    a.lda_imm(((art_addr + len(palette)) >> 8) & 0xFF); a.sta_abs(0x4303)
    a.lda_imm(0x00); a.sta_abs(0x4304)
    payload = len(tiles) + len(pad) + len(tilemap)
    a.lda_imm(payload & 0xFF); a.sta_abs(0x4305)
    a.lda_imm((payload >> 8) & 0xFF); a.sta_abs(0x4306)

    a.lda_imm(0x03)          # start channels 0 and 1
    a.sta_abs(0x420B)

    a.lda_imm(0x01)          # enable BG1
    a.sta_abs(0x212C)
    a.lda_imm(0x0F)          # screen on, full brightness
    a.sta_abs(0x2100)

    a.label("spin")
    a.jmp("spin")
    code = a.resolve()

    rom = bytearray(ROM_SIZE)
    rom[0:len(code)] = code
    off = art_addr - 0x8000
    rom[off:off + len(art)] = art

    # LoROM header.
    title = b"SNESFORGE DEMO       "
    rom[0x7FC0:0x7FC0 + 21] = title[:21]
    rom[0x7FC0 + 0x15] = 0x20       # LoROM, slow
    rom[0x7FC0 + 0x16] = 0x00       # plain ROM
    rom[0x7FC0 + 0x17] = 0x05       # 32 KiB
    rom[0x7FC0 + 0x18] = 0x00
    rom[0x7FC0 + 0x19] = 0x01
    rom[0x7FFC] = 0x00
    rom[0x7FFD] = 0x80              # reset -> $8000
    rom[0x7FFA] = 0x00              # NMI -> $8000
    rom[0x7FFB] = 0x80
    total = sum(rom[0x8000:0x10000]) if len(rom) > 0x8000 else sum(rom)
    checksum = (total + 0x1FE) & 0xFFFF
    rom[0x7FDC:0x7FDE] = struct.pack("<H", checksum ^ 0xFFFF)
    rom[0x7FDE:0x7FE0] = struct.pack("<H", checksum)
    return bytes(rom)


def main():
    out = pathlib.Path(sys.argv[1] if len(sys.argv) > 1 else "demo/demo.sfc")
    out.parent.mkdir(parents=True, exist_ok=True)
    data = build()
    out.write_bytes(data)
    print(f"wrote {out} ({len(data)} bytes, {0x8000 + len(data) - 0x8000} usable)")


if __name__ == "__main__":
    main()
