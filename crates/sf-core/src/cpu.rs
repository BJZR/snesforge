//! WDC 65C816 CPU core.
//!
//! Cycle-counted enough for frame pacing, not bus-cycle exact. The goal is
//! correctness of architectural state: every instruction, addressing mode and
//! flag transition of the 65816 is implemented, including emulation mode.

use crate::bus::Bus;
use crate::opcodes::OPCODES;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Mode {
    Imp,
    Acc,
    ImmM,
    ImmX,
    Imm8,
    Imm16,
    Dp,
    DpX,
    DpY,
    DpInd,
    DpIndX,
    DpIndY,
    DpLong,
    DpLongY,
    Sr,
    SrY,
    SrIndY,
    Abs,
    AbsX,
    AbsY,
    Long,
    LongX,
    Ind,
    IndX,
    IndLong,
    Rel8,
    Rel16,
    Block,
}

macro_rules! mnemonic_enum {
    ($($name:ident),* $(,)?) => {
        #[derive(Clone, Copy, PartialEq, Eq, Debug)]
        #[repr(u8)]
        pub enum Mnemonic { $($name),* }
    };
}

// Must stay in sync with the alphabetical order used by tools/gen_opcodes.py.
mnemonic_enum!(
    ADC, AND, ASL, BCC, BCS, BEQ, BIT, BMI, BNE, BPL, BRA, BRK, BRL, BVC, BVS, CLC, CLD, CLI, CLV,
    CMP, COP, CPX, CPY, DEC, DEX, DEY, EOR, INC, INX, INY, JML, JMP, JSL, JSR, LDA, LDX, LDY, LSR,
    MVN, MVP, NOP, ORA, PEA, PEI, PER, PHA, PHB, PHD, PHK, PHP, PHX, PHY, PLA, PLB, PLD, PLP, PLX,
    PLY, REP, ROL, ROR, RTI, RTL, RTS, SBC, SEC, SED, SEI, SEP, STA, STP, STX, STY, STZ, TAX, TAY,
    TCD, TCS, TDC, TRB, TSB, TSC, TSX, TXA, TXS, TXY, TYA, TYX, WAI, WDM, XBA, XCE,
);

/// One entry of the static opcode matrix.
#[derive(Clone, Copy)]
pub struct OpInfo {
    pub mnemonic: Mnemonic,
    pub mode: Mode,
    pub size: u8,
}

pub const FLAG_N: u8 = 0x80;
pub const FLAG_V: u8 = 0x40;
pub const FLAG_M: u8 = 0x20;
pub const FLAG_X: u8 = 0x10;
pub const FLAG_D: u8 = 0x08;
pub const FLAG_I: u8 = 0x04;
pub const FLAG_Z: u8 = 0x02;
pub const FLAG_C: u8 = 0x01;

#[derive(Clone, Debug, Default)]
pub struct Registers {
    pub pc: u16,
    pub pb: u8,
    pub db: u8,
    pub a: u16,
    pub x: u16,
    pub y: u16,
    pub s: u16,
    pub d: u16,
    pub p: u8,
    pub e: bool,
}

impl Registers {
    pub fn m8(&self) -> bool {
        self.p & FLAG_M != 0
    }
    pub fn x8(&self) -> bool {
        self.p & FLAG_X != 0
    }
    pub fn n(&self) -> bool {
        self.p & FLAG_N != 0
    }
    pub fn z(&self) -> bool {
        self.p & FLAG_Z != 0
    }
    pub fn c(&self) -> bool {
        self.p & FLAG_C != 0
    }
    pub fn v(&self) -> bool {
        self.p & FLAG_V != 0
    }
    pub fn d(&self) -> bool {
        self.p & FLAG_D != 0
    }
    pub fn i(&self) -> bool {
        self.p & FLAG_I != 0
    }
}

#[derive(Clone, Debug, Default)]
pub struct Cpu {
    pub r: Registers,
    pub nmi_pending: bool,
    pub irq_pending: bool,
    /// WAI has executed: the CPU sleeps until an interrupt arrives.
    pub waiting: bool,
    /// STP has executed: only a reset recovers.
    pub stopped: bool,
    /// Total cycles executed since reset.
    pub cycles: u64,
}

impl Cpu {
    pub fn new() -> Self {
        Self {
            r: Registers {
                p: FLAG_I | FLAG_M | FLAG_X,
                e: true,
                ..Default::default()
            },
            ..Default::default()
        }
    }

    pub fn reset(&mut self, bus: &mut Bus) {
        let pc = bus.read16(0x00FFFC);
        self.r.pc = pc;
        self.r.pb = 0;
        self.r.db = 0;
        self.r.s = 0x01FF;
        self.r.d = 0;
        self.r.a = 0;
        self.r.x = 0;
        self.r.y = 0;
        self.r.e = true;
        self.r.p = FLAG_I | FLAG_M | FLAG_X | FLAG_Z | FLAG_N;
        self.waiting = false;
        self.stopped = false;
        self.nmi_pending = false;
        self.irq_pending = false;
    }

    #[inline]
    pub fn m8(&self) -> bool {
        self.r.m8()
    }
    #[inline]
    pub fn x8(&self) -> bool {
        self.r.x8()
    }

    #[inline]
    fn fetch8(&mut self, bus: &mut Bus) -> u8 {
        let v = bus.read(((self.r.pb as u32) << 16) | self.r.pc as u32);
        self.r.pc = self.r.pc.wrapping_add(1);
        v
    }

    #[inline]
    fn fetch16(&mut self, bus: &mut Bus) -> u16 {
        let lo = self.fetch8(bus) as u16;
        let hi = self.fetch8(bus) as u16;
        lo | (hi << 8)
    }

    #[inline]
    fn fetch24(&mut self, bus: &mut Bus) -> u32 {
        let lo = self.fetch8(bus) as u32;
        let hi = self.fetch8(bus) as u32;
        let bk = self.fetch8(bus) as u32;
        lo | (hi << 8) | (bk << 16)
    }

    #[inline]
    fn push8(&mut self, bus: &mut Bus, v: u8) {
        bus.write(self.r.s as u32, v);
        self.r.s = self.r.s.wrapping_sub(1);
    }

    #[inline]
    fn push16(&mut self, bus: &mut Bus, v: u16) {
        self.push8(bus, (v >> 8) as u8);
        self.push8(bus, v as u8);
    }

    #[inline]
    fn pop8(&mut self, bus: &mut Bus) -> u8 {
        self.r.s = self.r.s.wrapping_add(1);
        bus.read(self.r.s as u32)
    }

    #[inline]
    fn pop16(&mut self, bus: &mut Bus) -> u16 {
        let lo = self.pop8(bus) as u16;
        let hi = self.pop8(bus) as u16;
        lo | (hi << 8)
    }

    #[inline]
    pub fn set_pc(&mut self, pc: u16) {
        self.r.pc = pc;
    }

    #[inline]
    fn set_nz8(&mut self, v: u8) {
        self.r.p &= !(FLAG_N | FLAG_Z);
        if v == 0 {
            self.r.p |= FLAG_Z;
        }
        if v & 0x80 != 0 {
            self.r.p |= FLAG_N;
        }
    }

    #[inline]
    fn set_nz16(&mut self, v: u16) {
        self.r.p &= !(FLAG_N | FLAG_Z);
        if v == 0 {
            self.r.p |= FLAG_Z;
        }
        if v & 0x8000 != 0 {
            self.r.p |= FLAG_N;
        }
    }

    #[inline]
    pub fn get_a(&self) -> u16 {
        if self.r.m8() {
            self.r.a & 0x00FF
        } else {
            self.r.a
        }
    }

    #[inline]
    pub fn set_a(&mut self, v: u16) {
        if self.r.m8() {
            self.r.a = (self.r.a & 0xFF00) | (v & 0x00FF);
        } else {
            self.r.a = v;
        }
    }

    #[inline]
    pub fn get_x(&self) -> u16 {
        if self.r.x8() {
            self.r.x & 0x00FF
        } else {
            self.r.x
        }
    }

    #[inline]
    pub fn set_x(&mut self, v: u16) {
        if self.r.x8() {
            self.r.x = (self.r.x & 0xFF00) | (v & 0x00FF);
        } else {
            self.r.x = v;
        }
    }

    #[inline]
    pub fn get_y(&self) -> u16 {
        if self.r.x8() {
            self.r.y & 0x00FF
        } else {
            self.r.y
        }
    }

    #[inline]
    pub fn set_y(&mut self, v: u16) {
        if self.r.x8() {
            self.r.y = (self.r.y & 0xFF00) | (v & 0x00FF);
        } else {
            self.r.y = v;
        }
    }

    #[inline]
    fn dp(&self, off: u8) -> u32 {
        (self.r.d.wrapping_add(off as u16)) as u32
    }

    #[inline]
    fn dp16(&mut self, bus: &mut Bus, base: u32) -> u32 {
        let lo = bus.read(base & 0xFFFF) as u32;
        let hi = bus.read((base + 1) & 0xFFFF) as u32;
        lo | (hi << 8)
    }

    /// Resolve an effective address, consuming operand bytes from the stream.
    fn ea(&mut self, bus: &mut Bus, mode: Mode) -> u32 {
        match mode {
            Mode::Dp => {
                let o = self.fetch8(bus);
                self.dp(o)
            }
            Mode::DpX => {
                let o = self.fetch8(bus);
                let idx = self.get_x() as u8;
                self.dp(o.wrapping_add(idx))
            }
            Mode::DpY => {
                let o = self.fetch8(bus);
                let idx = self.get_y() as u8;
                self.dp(o.wrapping_add(idx))
            }
            Mode::DpInd => {
                let o = self.fetch8(bus);
                let p = self.dp(o);
                self.dp16(bus, p)
            }
            Mode::DpIndX => {
                let o = self.fetch8(bus);
                let idx = self.get_x() as u8;
                let off = o.wrapping_add(idx);
                let p = self.r.d.wrapping_add(off as u16);
                (self.dp16(bus, p as u32)) | ((self.r.db as u32) << 16)
            }
            Mode::DpIndY => {
                let o = self.fetch8(bus);
                let p = self.dp(o);
                let ptr = self.dp16(bus, p);
                let idx = self.get_y() as u32;
                (ptr.wrapping_add(idx) & 0xFFFF) | ((self.r.db as u32) << 16)
            }
            Mode::DpLong => {
                let o = self.fetch8(bus);
                let p = self.dp(o) & 0xFFFF;
                let lo = bus.read(p) as u32;
                let mid = bus.read((p + 1) & 0xFFFF) as u32;
                let hi = bus.read((p + 2) & 0xFFFF) as u32;
                lo | (mid << 8) | (hi << 16)
            }
            Mode::DpLongY => {
                let o = self.fetch8(bus);
                let p = self.dp(o) & 0xFFFF;
                let base = (bus.read(p) as u32)
                    | ((bus.read((p + 1) & 0xFFFF) as u32) << 8)
                    | ((bus.read((p + 2) & 0xFFFF) as u32) << 16);
                let idx = self.get_y() as u32;
                base.wrapping_add(idx) & 0xFFFFFF
            }
            Mode::Sr => {
                let o = self.fetch8(bus);
                self.r.s.wrapping_add(o as u16) as u32
            }
            Mode::SrY => {
                let o = self.fetch8(bus);
                let idx = self.get_y();
                self.r.s.wrapping_add(o as u16).wrapping_add(idx) as u32
            }
            Mode::SrIndY => {
                let o = self.fetch8(bus);
                let p = self.r.s.wrapping_add(o as u16);
                let lo = bus.read(p as u32) as u32;
                let hi = bus.read(p.wrapping_add(1) as u32) as u32;
                let idx = self.get_y() as u32;
                ((lo | (hi << 8)) + idx) & 0xFFFF
            }
            Mode::Abs => {
                let a = self.fetch16(bus);
                ((self.r.db as u32) << 16) | a as u32
            }
            Mode::AbsX => {
                let a = self.fetch16(bus);
                let idx = self.get_x();
                ((self.r.db as u32) << 16) | a.wrapping_add(idx) as u32
            }
            Mode::AbsY => {
                let a = self.fetch16(bus);
                let idx = self.get_y();
                ((self.r.db as u32) << 16) | a.wrapping_add(idx) as u32
            }
            Mode::Long => self.fetch24(bus),
            Mode::LongX => {
                let a = self.fetch24(bus);
                let idx = self.get_x() as u32;
                a.wrapping_add(idx) & 0xFFFFFF
            }
            Mode::Ind => {
                let p = self.fetch16(bus) as u32;
                let ptr = bus.read16(p);
                ((self.r.db as u32) << 16) | ptr as u32
            }
            Mode::IndX => {
                let p = self.fetch16(bus);
                let idx = self.get_x();
                let ptr = bus.read16(p.wrapping_add(idx) as u32);
                ((self.r.pb as u32) << 16) | ptr as u32
            }
            Mode::IndLong => {
                let p = self.fetch16(bus) as u32;
                let lo = bus.read(p) as u32;
                let mid = bus.read(p + 1) as u32;
                let hi = bus.read(p + 2) as u32;
                lo | (mid << 8) | (hi << 16)
            }
            Mode::Rel8 => {
                let off = self.fetch8(bus) as i8 as i32;
                ((self.r.pb as u32) << 16) | (self.r.pc.wrapping_add(off as u16) as u32)
            }
            Mode::Rel16 => {
                let off = self.fetch16(bus) as i16 as i32;
                ((self.r.pb as u32) << 16) | (self.r.pc.wrapping_add(off as u16) as u32)
            }
            Mode::Block
            | Mode::Imm8
            | Mode::Imm16
            | Mode::ImmM
            | Mode::ImmX
            | Mode::Imp
            | Mode::Acc => 0,
        }
    }

    /// Read a 24-bit address, dispatching to the bus.
    #[inline]
    fn rd(&mut self, bus: &mut Bus, addr: u32) -> u8 {
        bus.read(addr)
    }

    #[inline]
    fn wr(&mut self, bus: &mut Bus, addr: u32, v: u8) {
        bus.write(addr, v)
    }

    fn rd16(&mut self, bus: &mut Bus, addr: u32) -> u16 {
        let lo = self.rd(bus, addr) as u16;
        let hi = self.rd(bus, addr.wrapping_add(1)) as u16;
        lo | (hi << 8)
    }

    fn wr16(&mut self, bus: &mut Bus, addr: u32, v: u16) {
        self.wr(bus, addr, v as u8);
        self.wr(bus, addr.wrapping_add(1), (v >> 8) as u8);
    }

    fn read_m(&mut self, bus: &mut Bus, addr: u32) -> u16 {
        if self.m8() {
            self.rd(bus, addr) as u16
        } else {
            self.rd16(bus, addr)
        }
    }

    fn write_m(&mut self, bus: &mut Bus, addr: u32, v: u16) {
        if self.m8() {
            self.wr(bus, addr, v as u8);
        } else {
            self.wr16(bus, addr, v);
        }
    }

    fn read_x(&mut self, bus: &mut Bus, addr: u32) -> u16 {
        if self.x8() {
            self.rd(bus, addr) as u16
        } else {
            self.rd16(bus, addr)
        }
    }

    fn write_x(&mut self, bus: &mut Bus, addr: u32, v: u16) {
        if self.x8() {
            self.wr(bus, addr, v as u8);
        } else {
            self.wr16(bus, addr, v);
        }
    }

    fn adc16(&mut self, value: u16) {
        let a = self.get_a();
        let carry = self.r.c() as u16;
        if self.r.m8() {
            let a8 = (a & 0xFF) as u8;
            let v8 = (value & 0xFF) as u8;
            if self.r.d() {
                let (res, carry_out) = bcd_add(a8, v8, carry);
                self.set_a(res as u16);
                self.r.p &= !FLAG_C;
                if carry_out {
                    self.r.p |= FLAG_C;
                }
                let sign = (a8 as i16 + v8 as i16 + carry as i16) > 0x0F;
                self.r.p &= !FLAG_V;
                if sign {
                    self.r.p |= FLAG_V;
                }
                self.set_nz8(res);
            } else {
                let sum = a8 as u16 + v8 as u16 + carry;
                let res = sum as u8;
                self.r.p &= !(FLAG_C | FLAG_V);
                if sum > 0xFF {
                    self.r.p |= FLAG_C;
                }
                if !((a8 ^ v8) & 0x80 != 0) && ((a8 ^ res) & 0x80 != 0) {
                    self.r.p |= FLAG_V;
                }
                self.set_a(res as u16);
                self.set_nz8(res);
            }
        } else if self.r.d() {
            let (res, carry_out) = bcd_add16(a, value, carry);
            self.set_a(res);
            self.r.p &= !FLAG_C;
            if carry_out {
                self.r.p |= FLAG_C;
            }
            self.set_nz16(res);
        } else {
            let sum = a as u32 + value as u32 + carry as u32;
            let res = sum as u16;
            self.r.p &= !(FLAG_C | FLAG_V);
            if sum > 0xFFFF {
                self.r.p |= FLAG_C;
            }
            if !((a ^ value) & 0x8000 != 0) && ((a ^ res) & 0x8000 != 0) {
                self.r.p |= FLAG_V;
            }
            self.set_a(res);
            self.set_nz16(res);
        }
    }

    fn sbc16(&mut self, value: u16) {
        let a = self.get_a();
        let carry = self.r.c() as u16;
        if self.r.m8() {
            let a8 = (a & 0xFF) as u8;
            let v8 = (value & 0xFF) as u8;
            if self.r.d() {
                let (res, borrow) = bcd_sub(a8, v8, carry);
                self.set_a(res as u16);
                self.r.p &= !FLAG_C;
                if !borrow {
                    self.r.p |= FLAG_C;
                }
                self.set_nz8(res);
            } else {
                let diff = a8 as i16 - v8 as i16 - (1 - carry as i16);
                let res = diff as u8;
                self.r.p &= !(FLAG_C | FLAG_V);
                if diff >= 0 {
                    self.r.p |= FLAG_C;
                }
                if ((a8 ^ v8) & 0x80 != 0) && ((a8 ^ res) & 0x80 != 0) {
                    self.r.p |= FLAG_V;
                }
                self.set_a(res as u16);
                self.set_nz8(res);
            }
        } else if self.r.d() {
            let (res, borrow) = bcd_sub16(a, value, carry);
            self.set_a(res);
            self.r.p &= !FLAG_C;
            if !borrow {
                self.r.p |= FLAG_C;
            }
            self.set_nz16(res);
        } else {
            let diff = a as i32 - value as i32 - (1 - carry as i32);
            let res = diff as u16;
            self.r.p &= !(FLAG_C | FLAG_V);
            if diff >= 0 {
                self.r.p |= FLAG_C;
            }
            if ((a ^ value) & 0x8000 != 0) && ((a ^ res) & 0x8000 != 0) {
                self.r.p |= FLAG_V;
            }
            self.set_a(res);
            self.set_nz16(res);
        }
    }

    fn cmp16(&mut self, a: u16, value: u16, bits: u32) {
        let mask: u32 = if bits == 8 { 0xFF } else { 0xFFFF };
        let r = ((a & mask as u16) as u32).wrapping_sub(value as u32) & mask;
        self.r.p &= !FLAG_C;
        if a & mask as u16 >= value & mask as u16 {
            self.r.p |= FLAG_C;
        }
        if bits == 8 {
            self.set_nz8(r as u8);
        } else {
            self.set_nz16(r as u16);
        }
    }

    /// Execute one instruction. Returns the number of CPU cycles consumed.
    pub fn step(&mut self, bus: &mut Bus) -> u32 {
        if self.stopped {
            return 1;
        }
        if self.nmi_pending || (self.irq_pending && !self.r.i()) {
            if self.waiting {
                self.waiting = false;
            }
            let is_nmi = self.nmi_pending;
            self.nmi_pending = false;
            if !is_nmi {
                self.irq_pending = false;
            }
            return self.interrupt(bus, is_nmi);
        }
        if self.waiting {
            return 1;
        }

        #[allow(unused_variables)]
        let start_pc = self.r.pc;
        #[allow(unused_variables)]
        let pb = self.r.pb;
        let op = self.fetch8(bus);
        let info = OPCODES[op as usize];
        let cycles = self.exec(bus, info);

        #[cfg(feature = "trace")]
        {
            eprintln!(
                "{:02X}:{:04X} {:<4} A={:04X} X={:04X} Y={:04X} S={:04X} D={:04X} DB={:02X} P={:02X}{}",
                pb,
                start_pc,
                info.mnemonic.name(),
                self.r.a,
                self.r.x,
                self.r.y,
                self.r.s,
                self.r.d,
                self.r.db,
                self.r.p,
                if self.r.e { " E" } else { "" }
            );
        }

        self.cycles += cycles as u64;
        cycles
    }

    fn interrupt(&mut self, bus: &mut Bus, nmi: bool) -> u32 {
        let vector = if self.r.e {
            if nmi {
                0x00FFFA
            } else {
                0x00FFFE
            }
        } else if nmi {
            0x00FFEA
        } else {
            0x00FFEE
        };
        self.push8(bus, self.r.pb);
        self.push16(bus, self.r.pc);
        self.push8(bus, self.r.p);
        self.r.p &= !FLAG_D;
        self.r.p |= FLAG_I;
        self.r.pb = 0;
        self.r.pc = bus.read16(vector);
        8
    }

    fn exec(&mut self, bus: &mut Bus, op: OpInfo) -> u32 {
        use Mnemonic::*;
        use Mode::*;

        // Immediate-operand classes resolve before the generic address path.
        if matches!(op.mode, Imm8 | Imm16 | ImmM | ImmX) {
            let value = if op.mode == ImmM {
                if self.m8() {
                    self.fetch8(bus) as u16
                } else {
                    self.fetch16(bus)
                }
            } else if op.mode == ImmX {
                if self.x8() {
                    self.fetch8(bus) as u16
                } else {
                    self.fetch16(bus)
                }
            } else if op.mode == Imm16 {
                self.fetch16(bus)
            } else {
                self.fetch8(bus) as u16
            };
            {
                let cycles = 2;
                match op.mnemonic {
                    ORA => {
                        let v = self.get_a() | value;
                        self.set_a(v);
                        if self.m8() {
                            self.set_nz8(v as u8)
                        } else {
                            self.set_nz16(v)
                        }
                    }
                    AND => {
                        let v = self.get_a() & value;
                        self.set_a(v);
                        if self.m8() {
                            self.set_nz8(v as u8)
                        } else {
                            self.set_nz16(v)
                        }
                    }
                    EOR => {
                        let v = self.get_a() ^ value;
                        self.set_a(v);
                        if self.m8() {
                            self.set_nz8(v as u8)
                        } else {
                            self.set_nz16(v)
                        }
                    }
                    ADC => self.adc16(value),
                    SBC => self.sbc16(value),
                    CMP => {
                        let bits = if self.m8() { 8 } else { 16 };
                        self.cmp16(self.get_a(), value, bits)
                    }
                    CPX => {
                        let bits = if self.x8() { 8 } else { 16 };
                        self.cmp16(self.r.x, value, bits)
                    }
                    CPY => {
                        let bits = if self.x8() { 8 } else { 16 };
                        self.cmp16(self.r.y, value, bits)
                    }
                    BIT => {
                        self.r.p &= !(FLAG_N | FLAG_V | FLAG_Z);
                        if self.m8() {
                            let v = value as u8;
                            if self.get_a() as u8 & v == 0 {
                                self.r.p |= FLAG_Z;
                            }
                            if v & 0x80 != 0 {
                                self.r.p |= FLAG_N;
                            }
                            if v & 0x40 != 0 {
                                self.r.p |= FLAG_V;
                            }
                        } else {
                            if self.r.a & value == 0 {
                                self.r.p |= FLAG_Z;
                            }
                            if value & 0x8000 != 0 {
                                self.r.p |= FLAG_N;
                            }
                            if value & 0x4000 != 0 {
                                self.r.p |= FLAG_V;
                            }
                        }
                    }
                    LDA => {
                        self.set_a(value);
                        if self.m8() {
                            self.set_nz8(value as u8)
                        } else {
                            self.set_nz16(value)
                        }
                    }
                    LDX => {
                        self.set_x(value);
                        if self.x8() {
                            self.set_nz8(value as u8)
                        } else {
                            self.set_nz16(value)
                        }
                    }
                    LDY => {
                        self.set_y(value);
                        if self.x8() {
                            self.set_nz8(value as u8)
                        } else {
                            self.set_nz16(value)
                        }
                    }
                    REP => {
                        self.r.p &= !(value as u8);
                        self.sync_flags();
                    }
                    SEP => {
                        self.r.p |= value as u8;
                        self.sync_flags();
                    }
                    PEA => {
                        self.push16(bus, value);
                        return 5;
                    }
                    _ => {}
                }
                if matches!(
                    op.mnemonic,
                    ORA | AND
                        | EOR
                        | ADC
                        | SBC
                        | CMP
                        | CPX
                        | CPY
                        | BIT
                        | LDA
                        | LDX
                        | LDY
                        | REP
                        | SEP
                ) {
                    return cycles;
                }
            }
        }

        // BRK / COP: the signature byte was fetched above.
        match op.mnemonic {
            BRK => {
                self.push8(bus, self.r.pb);
                self.push16(bus, self.r.pc);
                self.push8(bus, self.r.p);
                self.r.p &= !FLAG_D;
                self.r.p |= FLAG_I;
                self.r.pb = 0;
                self.r.pc = bus.read16(0x00FFFE);
                return 8;
            }
            COP => {
                self.push8(bus, self.r.pb);
                self.push16(bus, self.r.pc);
                self.push8(bus, self.r.p);
                self.r.p &= !FLAG_D;
                self.r.p |= FLAG_I;
                self.r.pb = 0;
                self.r.pc = bus.read16(0x00FFF4);
                return 8;
            }
            WDM => return 2,
            _ => {}
        }

        if op.mode == Block {
            let dst = self.fetch8(bus);
            let src = self.fetch8(bus);
            let mv = op.mnemonic == MVN;
            // Interrupts are polled between bytes; block moves are interruptible
            // on real hardware. Step one byte here.
            let dst_addr = ((dst as u32) << 16) | self.r.x as u32;
            let src_addr = ((src as u32) << 16) | self.r.y as u32;
            let byte = bus.read(src_addr);
            bus.write(dst_addr, byte);
            self.r.db = dst;
            if mv {
                self.r.x = self.r.x.wrapping_add(1);
                self.r.y = self.r.y.wrapping_add(1);
            } else {
                self.r.x = self.r.x.wrapping_sub(1);
                self.r.y = self.r.y.wrapping_sub(1);
            }
            let count = self.r.a.wrapping_sub(1);
            self.r.a = count;
            if count != 0 {
                // Repeat the instruction.
                self.r.pc = self.r.pc.wrapping_sub(3);
            }
            return 7;
        }

        let mem_op = matches!(
            op.mnemonic,
            ORA | AND
                | EOR
                | ADC
                | SBC
                | CMP
                | CPX
                | CPY
                | BIT
                | LDA
                | LDX
                | LDY
                | STA
                | STX
                | STY
                | STZ
                | TRB
                | TSB
                | ASL
                | LSR
                | ROL
                | ROR
                | INC
                | DEC
        );
        let ea = if mem_op { self.ea(bus, op.mode) } else { 0 };

        match op.mnemonic {
            ORA => {
                let v = self.read_m(bus, ea);
                let r = self.get_a() | v;
                self.set_a(r);
                if self.m8() {
                    self.set_nz8(r as u8)
                } else {
                    self.set_nz16(r)
                }
            }
            AND => {
                let v = self.read_m(bus, ea);
                let r = self.get_a() & v;
                self.set_a(r);
                if self.m8() {
                    self.set_nz8(r as u8)
                } else {
                    self.set_nz16(r)
                }
            }
            EOR => {
                let v = self.read_m(bus, ea);
                let r = self.get_a() ^ v;
                self.set_a(r);
                if self.m8() {
                    self.set_nz8(r as u8)
                } else {
                    self.set_nz16(r)
                }
            }
            ADC => {
                let v = self.read_m(bus, ea);
                self.adc16(v);
            }
            SBC => {
                let v = self.read_m(bus, ea);
                self.sbc16(v);
            }
            CMP => {
                let v = self.read_m(bus, ea);
                let bits = if self.m8() { 8 } else { 16 };
                self.cmp16(self.get_a(), v, bits);
            }
            CPX => {
                let v = self.read_x(bus, ea);
                let bits = if self.x8() { 8 } else { 16 };
                self.cmp16(self.r.x, v, bits);
            }
            CPY => {
                let v = self.read_x(bus, ea);
                let bits = if self.x8() { 8 } else { 16 };
                self.cmp16(self.r.y, v, bits);
            }
            BIT => {
                let v = self.read_m(bus, ea);
                self.r.p &= !(FLAG_N | FLAG_V | FLAG_Z);
                if self.m8() {
                    if self.get_a() as u8 & v as u8 == 0 {
                        self.r.p |= FLAG_Z;
                    }
                    if v & 0x80 != 0 {
                        self.r.p |= FLAG_N;
                    }
                    if v & 0x40 != 0 {
                        self.r.p |= FLAG_V;
                    }
                } else {
                    if self.get_a() & v == 0 {
                        self.r.p |= FLAG_Z;
                    }
                    if v & 0x8000 != 0 {
                        self.r.p |= FLAG_N;
                    }
                    if v & 0x4000 != 0 {
                        self.r.p |= FLAG_V;
                    }
                }
            }
            LDA => {
                let v = self.read_m(bus, ea);
                self.set_a(v);
                if self.m8() {
                    self.set_nz8(v as u8)
                } else {
                    self.set_nz16(v)
                }
            }
            LDX => {
                let v = self.read_x(bus, ea);
                self.set_x(v);
                if self.x8() {
                    self.set_nz8(v as u8)
                } else {
                    self.set_nz16(v)
                }
            }
            LDY => {
                let v = self.read_x(bus, ea);
                self.set_y(v);
                if self.x8() {
                    self.set_nz8(v as u8)
                } else {
                    self.set_nz16(v)
                }
            }
            STA => {
                let v = self.get_a();
                self.write_m(bus, ea, v)
            }
            STX => {
                let v = self.r.x;
                self.write_x(bus, ea, v)
            }
            STY => {
                let v = self.r.y;
                self.write_x(bus, ea, v)
            }
            STZ => self.write_m(bus, ea, 0),
            TRB => {
                let v = self.read_m(bus, ea);
                let a = self.get_a();
                self.write_m(bus, ea, v & !a);
                self.r.p &= !FLAG_Z;
                if v & a == 0 {
                    self.r.p |= FLAG_Z;
                }
            }
            TSB => {
                let v = self.read_m(bus, ea);
                let a = self.get_a();
                self.write_m(bus, ea, v | a);
                self.r.p &= !FLAG_Z;
                if v & a == 0 {
                    self.r.p |= FLAG_Z;
                }
            }
            ASL => {
                if op.mode == Acc {
                    let v = self.get_a();
                    self.r.p &= !FLAG_C;
                    if self.m8() {
                        if v & 0x80 != 0 {
                            self.r.p |= FLAG_C;
                        }
                        let r = v << 1;
                        self.set_a(r);
                        self.set_nz8(r as u8);
                    } else {
                        if v & 0x8000 != 0 {
                            self.r.p |= FLAG_C;
                        }
                        let r = v << 1;
                        self.set_a(r);
                        self.set_nz16(r);
                    }
                } else {
                    let v = self.read_m(bus, ea);
                    self.r.p &= !FLAG_C;
                    if self.m8() {
                        if v & 0x80 != 0 {
                            self.r.p |= FLAG_C;
                        }
                        let r = v << 1;
                        self.write_m(bus, ea, r);
                        self.set_nz8(r as u8);
                    } else {
                        if v & 0x8000 != 0 {
                            self.r.p |= FLAG_C;
                        }
                        let r = v << 1;
                        self.write_m(bus, ea, r);
                        self.set_nz16(r);
                    }
                }
            }
            LSR => {
                if op.mode == Acc {
                    let v = self.get_a();
                    self.r.p &= !FLAG_C;
                    if v & 1 != 0 {
                        self.r.p |= FLAG_C;
                    }
                    let r = v >> 1;
                    self.set_a(r);
                    if self.m8() {
                        self.set_nz8(r as u8)
                    } else {
                        self.set_nz16(r)
                    }
                } else {
                    let v = self.read_m(bus, ea);
                    self.r.p &= !FLAG_C;
                    if v & 1 != 0 {
                        self.r.p |= FLAG_C;
                    }
                    let r = v >> 1;
                    self.write_m(bus, ea, r);
                    if self.m8() {
                        self.set_nz8(r as u8)
                    } else {
                        self.set_nz16(r)
                    }
                }
            }
            ROL => {
                let carry_in = self.r.c() as u16;
                if op.mode == Acc {
                    let v = self.get_a();
                    self.r.p &= !FLAG_C;
                    if self.m8() {
                        if v & 0x80 != 0 {
                            self.r.p |= FLAG_C;
                        }
                        let r = (v << 1) | carry_in;
                        self.set_a(r & 0xFF);
                        self.set_nz8(r as u8);
                    } else {
                        if v & 0x8000 != 0 {
                            self.r.p |= FLAG_C;
                        }
                        let r = (v << 1) | carry_in;
                        self.set_a(r);
                        self.set_nz16(r);
                    }
                } else {
                    let v = self.read_m(bus, ea);
                    self.r.p &= !FLAG_C;
                    if self.m8() {
                        if v & 0x80 != 0 {
                            self.r.p |= FLAG_C;
                        }
                        let r = (v << 1) | carry_in;
                        self.write_m(bus, ea, r);
                        self.set_nz8(r as u8);
                    } else {
                        if v & 0x8000 != 0 {
                            self.r.p |= FLAG_C;
                        }
                        let r = (v << 1) | carry_in;
                        self.write_m(bus, ea, r);
                        self.set_nz16(r);
                    }
                }
            }
            ROR => {
                let carry_in: u16 = if self.r.c() { 0x80 } else { 0 };
                if op.mode == Acc {
                    let v = self.get_a();
                    self.r.p &= !FLAG_C;
                    if v & 1 != 0 {
                        self.r.p |= FLAG_C;
                    }
                    if self.m8() {
                        let r = (v >> 1) | carry_in;
                        self.set_a(r & 0xFF);
                        self.set_nz8(r as u8);
                    } else {
                        let r = (v >> 1) | (carry_in << 8);
                        self.set_a(r);
                        self.set_nz16(r);
                    }
                } else {
                    let v = self.read_m(bus, ea);
                    self.r.p &= !FLAG_C;
                    if v & 1 != 0 {
                        self.r.p |= FLAG_C;
                    }
                    if self.m8() {
                        let r = (v >> 1) | carry_in;
                        self.write_m(bus, ea, r);
                        self.set_nz8(r as u8);
                    } else {
                        let r = (v >> 1) | (carry_in << 8);
                        self.write_m(bus, ea, r);
                        self.set_nz16(r);
                    }
                }
            }
            INC => {
                if op.mode == Acc {
                    let v = self.get_a().wrapping_add(1);
                    self.set_a(v);
                    if self.m8() {
                        self.set_nz8(v as u8)
                    } else {
                        self.set_nz16(v)
                    }
                } else {
                    let v = self.read_m(bus, ea).wrapping_add(1);
                    self.write_m(bus, ea, v);
                    if self.m8() {
                        self.set_nz8(v as u8)
                    } else {
                        self.set_nz16(v)
                    }
                }
            }
            DEC => {
                if op.mode == Acc {
                    let v = self.get_a().wrapping_sub(1);
                    self.set_a(v);
                    if self.m8() {
                        self.set_nz8(v as u8)
                    } else {
                        self.set_nz16(v)
                    }
                } else {
                    let v = self.read_m(bus, ea).wrapping_sub(1);
                    self.write_m(bus, ea, v);
                    if self.m8() {
                        self.set_nz8(v as u8)
                    } else {
                        self.set_nz16(v)
                    }
                }
            }
            INX => {
                let v = self.get_x().wrapping_add(1);
                self.set_x(v);
                if self.x8() {
                    self.set_nz8(v as u8)
                } else {
                    self.set_nz16(v)
                }
            }
            INY => {
                let v = self.get_y().wrapping_add(1);
                self.set_y(v);
                if self.x8() {
                    self.set_nz8(v as u8)
                } else {
                    self.set_nz16(v)
                }
            }
            DEX => {
                let v = self.get_x().wrapping_sub(1);
                self.set_x(v);
                if self.x8() {
                    self.set_nz8(v as u8)
                } else {
                    self.set_nz16(v)
                }
            }
            DEY => {
                let v = self.get_y().wrapping_sub(1);
                self.set_y(v);
                if self.x8() {
                    self.set_nz8(v as u8)
                } else {
                    self.set_nz16(v)
                }
            }
            XBA => {
                let a = self.r.a;
                let r = a.rotate_left(8);
                self.r.a = r;
                if self.m8() {
                    self.set_nz8(r as u8)
                } else {
                    self.set_nz16(r)
                }
            }
            TAX => {
                let v = self.get_a();
                self.set_x(v);
                if self.x8() {
                    self.set_nz8(v as u8)
                } else {
                    self.set_nz16(v)
                }
            }
            TAY => {
                let v = self.get_a();
                self.set_y(v);
                if self.x8() {
                    self.set_nz8(v as u8)
                } else {
                    self.set_nz16(v)
                }
            }
            TXA => {
                let v = self.get_x();
                self.set_a(v);
                if self.m8() {
                    self.set_nz8(v as u8)
                } else {
                    self.set_nz16(v)
                }
            }
            TYA => {
                let v = self.get_y();
                self.set_a(v);
                if self.m8() {
                    self.set_nz8(v as u8)
                } else {
                    self.set_nz16(v)
                }
            }
            TXY => {
                let v = self.get_x();
                self.set_y(v);
                if self.x8() {
                    self.set_nz8(v as u8)
                } else {
                    self.set_nz16(v)
                }
            }
            TYX => {
                let v = self.get_y();
                self.set_x(v);
                if self.x8() {
                    self.set_nz8(v as u8)
                } else {
                    self.set_nz16(v)
                }
            }
            TCD => {
                self.r.d = self.r.a;
                self.set_nz16(self.r.d);
            }
            TDC => {
                self.r.a = self.r.d;
                self.set_nz16(self.r.a);
            }
            TCS => {
                self.r.s = self.r.a;
            }
            TSC => {
                self.r.a = self.r.s;
                self.set_nz16(self.r.a);
            }
            TSX => {
                self.r.x = self.r.s;
                if self.x8() {
                    self.set_nz8(self.r.s as u8)
                } else {
                    self.set_nz16(self.r.s)
                }
            }
            TXS => {
                self.r.s = self.r.x;
            }
            PHA => {
                let v = self.get_a();
                if self.m8() {
                    self.push8(bus, v as u8)
                } else {
                    self.push16(bus, v)
                }
            }
            PLA => {
                if self.m8() {
                    let v = self.pop8(bus) as u16;
                    self.set_a(v);
                    self.set_nz8(v as u8);
                } else {
                    let v = self.pop16(bus);
                    self.set_a(v);
                    self.set_nz16(v);
                }
            }
            PHX => {
                let v = self.get_x();
                if self.x8() {
                    self.push8(bus, v as u8)
                } else {
                    self.push16(bus, v)
                }
            }
            PLX => {
                if self.x8() {
                    let v = self.pop8(bus) as u16;
                    self.set_x(v);
                    self.set_nz8(v as u8);
                } else {
                    let v = self.pop16(bus);
                    self.set_x(v);
                    self.set_nz16(v);
                }
            }
            PHY => {
                let v = self.get_y();
                if self.x8() {
                    self.push8(bus, v as u8)
                } else {
                    self.push16(bus, v)
                }
            }
            PLY => {
                if self.x8() {
                    let v = self.pop8(bus) as u16;
                    self.set_y(v);
                    self.set_nz8(v as u8);
                } else {
                    let v = self.pop16(bus);
                    self.set_y(v);
                    self.set_nz16(v);
                }
            }
            PHP => {
                let p = self.r.p | FLAG_M | FLAG_X;
                self.push8(bus, p)
            }
            PLP => {
                let p = self.pop8(bus);
                self.r.p = p;
                self.sync_flags();
            }
            PHK => self.push8(bus, self.r.pb),
            PHB => self.push8(bus, self.r.db),
            PLB => {
                let v = self.pop8(bus);
                self.r.db = v;
                self.set_nz8(v);
            }
            PHD => self.push16(bus, self.r.d),
            PLD => {
                let v = self.pop16(bus);
                self.r.d = v;
                self.set_nz16(v);
            }
            PEI => {
                let o = self.fetch8(bus);
                let p = self.dp(o);
                let v = self.dp16(bus, p);
                self.push16(bus, v as u16)
            }
            PER => {
                let off = self.fetch16(bus) as i16 as i32;
                let v = self.r.pc.wrapping_add(off as u16);
                self.push16(bus, v)
            }
            JMP | JML => {
                let target = match op.mode {
                    Ind => {
                        let p = self.fetch16(bus) as u32;
                        (self.r.pb as u32) << 16 | bus.read16(p) as u32
                    }
                    IndX => {
                        let p = self.fetch16(bus).wrapping_add(self.get_x());
                        (self.r.pb as u32) << 16 | bus.read16(p as u32) as u32
                    }
                    IndLong => {
                        let p = self.fetch16(bus) as u32;
                        (bus.read(p) as u32)
                            | ((bus.read(p + 1) as u32) << 8)
                            | ((bus.read(p + 2) as u32) << 16)
                    }
                    Long | LongX if op.mnemonic == JML => {
                        let a = self.fetch24(bus);
                        if op.mode == LongX {
                            a.wrapping_add(self.get_x() as u32) & 0xFFFFFF
                        } else {
                            a
                        }
                    }
                    _ => {
                        let a = self.fetch16(bus);
                        ((self.r.pb as u32) << 16) | a as u32
                    }
                };
                self.r.pb = (target >> 16) as u8;
                self.r.pc = target as u16;
            }
            JSR => {
                let target = self.fetch16(bus);
                let ret = self.r.pc.wrapping_sub(1);
                self.push16(bus, ret);
                self.r.pc = target;
            }
            JSL => {
                let target = self.fetch24(bus);
                let ret = self.r.pc.wrapping_sub(1);
                self.push8(bus, self.r.pb);
                self.push16(bus, ret);
                self.r.pb = (target >> 16) as u8;
                self.r.pc = target as u16;
            }
            RTS => {
                let v = self.pop16(bus);
                self.r.pc = v.wrapping_add(1);
            }
            RTL => {
                let v = self.pop16(bus);
                let bk = self.pop8(bus);
                self.r.pc = v.wrapping_add(1);
                self.r.pb = bk;
            }
            RTI => {
                let p = self.pop8(bus);
                let pc = self.pop16(bus);
                let pb = self.pop8(bus);
                self.r.p = p;
                self.r.pc = pc;
                self.r.pb = pb;
                self.sync_flags();
            }
            BRA => {
                let off = self.fetch8(bus) as i8 as i32;
                self.r.pc = self.r.pc.wrapping_add(off as u16);
            }
            BRL => {
                let off = self.fetch16(bus) as i16 as i32;
                self.r.pc = self.r.pc.wrapping_add(off as u16);
            }
            BPL | BMI | BVC | BVS | BCC | BCS | BNE | BEQ => {
                let off = self.fetch8(bus) as i8 as i32;
                let take = match op.mnemonic {
                    BPL => !self.r.n(),
                    BMI => self.r.n(),
                    BVC => !self.r.v(),
                    BVS => self.r.v(),
                    BCC => !self.r.c(),
                    BCS => self.r.c(),
                    BNE => !self.r.z(),
                    BEQ => self.r.z(),
                    _ => false,
                };
                if take {
                    self.r.pc = self.r.pc.wrapping_add(off as u16);
                }
            }
            CLC => self.r.p &= !FLAG_C,
            SEC => self.r.p |= FLAG_C,
            CLI => self.r.p &= !FLAG_I,
            SEI => self.r.p |= FLAG_I,
            CLD => self.r.p &= !FLAG_D,
            SED => self.r.p |= FLAG_D,
            CLV => self.r.p &= !FLAG_V,
            XCE => {
                let carry = self.r.c();
                let old_e = self.r.e;
                if carry {
                    self.r.p |= FLAG_C;
                } else {
                    self.r.p &= !FLAG_C;
                }
                self.r.e = carry;
                if old_e != self.r.e {
                    // XCE clears the high bytes of X and Y in both directions.
                    self.r.x &= 0x00FF;
                    self.r.y &= 0x00FF;
                }
                if self.r.e {
                    self.r.s = 0x0100 | (self.r.s & 0xFF);
                    self.r.p |= FLAG_M | FLAG_X;
                    self.r.pb = 0;
                }
            }
            NOP => {}
            WAI => self.waiting = true,
            STP => self.stopped = true,
            _ => {}
        }

        self.base_cycles(op)
    }

    fn sync_flags(&mut self) {
        if self.m8() {
            self.r.a &= 0x00FF;
        }
        if self.x8() {
            self.r.x &= 0x00FF;
            self.r.y &= 0x00FF;
        }
        if self.r.e {
            self.r.p |= FLAG_M | FLAG_X;
        }
    }

    fn base_cycles(&self, op: OpInfo) -> u32 {
        use Mnemonic::*;
        use Mode::*;
        let mut c = match op.mnemonic {
            ASL | LSR | ROL | ROR | INC | DEC if op.mode != Acc => 5,
            ASL | LSR | ROL | ROR | INC | DEC => 2,
            LDA | LDX | LDY | STA | STX | STY | STZ => 3,
            ORA | AND | EOR | ADC | SBC | CMP | CPX | CPY => 3,
            BIT => 3,
            TSB | TRB => 5,
            PHA | PHX | PHY | PHP | PHK | PHB | PHD => 3,
            PLA | PLX | PLY | PLP | PLB | PLD => 4,
            PEA => 5,
            PEI => 6,
            PER => 6,
            JSR | RTS | RTI | RTL => 6,
            JSL => 8,
            JMP | JML => 3,
            BRA | BPL | BMI | BVC | BVS | BCC | BCS | BNE | BEQ => 2,
            BRL => 4,
            BRK | COP => 8,
            NOP => 2,
            WAI => 3,
            STP => 3,
            XBA => 3,
            XCE => 2,
            _ => 2,
        };
        c += match op.mode {
            Dp | DpX | DpY => 1,
            DpInd | DpIndX | DpIndY | DpLong | DpLongY | Sr | SrY | SrIndY => 2,
            Abs | AbsX | AbsY | Ind | IndX | IndLong | Rel16 | Block => 1,
            Long | LongX => 2,
            _ => 0,
        };
        c
    }
}

fn bcd_add(a: u8, b: u8, carry: u16) -> (u8, bool) {
    let mut lo = (a & 0x0F) as u16 + (b & 0x0F) as u16 + carry;
    let mut hi = (a >> 4) as u16 + (b >> 4) as u16;
    if lo > 9 {
        lo += 6;
        hi += 1;
    }
    let mut carry_out = false;
    if hi > 9 {
        hi += 6;
        carry_out = true;
    }
    (((hi << 4) | (lo & 0x0F)) as u8, carry_out)
}

fn bcd_add16(a: u16, b: u16, carry: u16) -> (u16, bool) {
    let (lo, c0) = bcd_add(a as u8, b as u8, carry);
    let (hi, c1) = bcd_add((a >> 8) as u8, (b >> 8) as u8, c0 as u16);
    (((hi as u16) << 8) | lo as u16, c1)
}

fn bcd_sub(a: u8, b: u8, carry: u16) -> (u8, bool) {
    let borrow = 1 - carry;
    let mut lo = (a & 0x0F) as i16 - (b & 0x0F) as i16 - borrow as i16;
    let mut hi = (a >> 4) as i16 - (b >> 4) as i16;
    if lo < 0 {
        lo += 10;
        hi -= 1;
    }
    let mut borrow_out = false;
    if hi < 0 {
        hi += 10;
        borrow_out = true;
    }
    (((hi << 4) | (lo & 0x0F)) as u8, borrow_out)
}

fn bcd_sub16(a: u16, b: u16, carry: u16) -> (u16, bool) {
    let (lo, b0) = bcd_sub(a as u8, b as u8, carry);
    let (hi, b1) = bcd_sub((a >> 8) as u8, (b >> 8) as u8, 1 - b0 as u16);
    (((hi as u16) << 8) | lo as u16, b1)
}
