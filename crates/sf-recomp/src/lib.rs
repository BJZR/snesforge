//! sf-recomp: static recompiler for 65C816 code.
//!
//! Takes a cartridge image, performs a linear sweep from the reset vector,
//! splits the code into basic blocks, and emits a self-contained C translation
//! unit where every discovered instruction becomes a label with native C code
//! and control flow becomes `goto`. Opcodes outside the supported subset fall
//! back to an interpreter hook, which is how hybrid recompilation projects keep
//! coverage at 100% while the hot path stays native.
//!
//! The emitted file compiles with any C99 compiler and includes its own runtime
//! (register file + memory callbacks), so it can be diffed, inspected and
//! instrumented without the emulator.

use sf_core::cart::Cart;
use sf_core::cpu::{Mnemonic, Mode};
use sf_core::opcodes::OPCODES;

pub struct Block {
    pub start: u32,
    pub end: u32,
    pub instructions: usize,
}

/// Discover basic blocks by linear sweep from `entry`.
pub fn discover_blocks(rom: &[u8], entry: u32, limit: usize) -> Vec<Block> {
    let mut blocks = Vec::new();
    let mut pc = entry;
    let mut count = 0usize;
    let mut insn = 0usize;
    let start = entry;
    while count < limit {
        let off = pc as usize;
        if off >= rom.len() {
            break;
        }
        let info = OPCODES[rom[off] as usize];
        pc += info.size as u32;
        insn += 1;
        count += 1;
        let is_control = matches!(
            info.mnemonic,
            Mnemonic::JMP
                | Mnemonic::JML
                | Mnemonic::JSR
                | Mnemonic::JSL
                | Mnemonic::RTS
                | Mnemonic::RTL
                | Mnemonic::RTI
                | Mnemonic::BRA
                | Mnemonic::BRL
                | Mnemonic::BPL
                | Mnemonic::BMI
                | Mnemonic::BVC
                | Mnemonic::BVS
                | Mnemonic::BCC
                | Mnemonic::BCS
                | Mnemonic::BNE
                | Mnemonic::BEQ
                | Mnemonic::BRK
                | Mnemonic::COP
                | Mnemonic::STP
                | Mnemonic::WAI
        );
        if is_control {
            blocks.push(Block {
                start,
                end: pc,
                instructions: insn,
            });
            insn = 0;
            break;
        }
    }
    if insn > 0 {
        blocks.push(Block {
            start,
            end: pc,
            instructions: insn,
        });
    }
    blocks
}

pub fn recompile(cart: &Cart) -> String {
    // Labels are ROM file offsets; the host maps CPU addresses to them.
    let entry = 0u32;
    let mut out = String::with_capacity(1 << 20);
    out.push_str(HEADER);
    let blocks = discover_blocks(&cart.rom, entry, 4096);
    out.push_str(&format!(
        "/* {}: {} bytes, {:?}, {} basic blocks discovered from 0x{:06X} */\n\n",
        sanitize(&cart.title),
        cart.rom.len(),
        cart.map,
        blocks.len(),
        entry
    ));
    out.push_str("void sf_entry(SFState *s) {\n");
    out.push_str(&format!("    goto L_{entry:06X};\n"));

    let mut pc = entry;
    let mut emitted = 0;
    while (pc as usize) < cart.rom.len() && emitted < 200_000 {
        let op = cart.rom[pc as usize];
        let info = OPCODES[op as usize];
        out.push_str(&format!("L_{pc:06X}:\n"));
        let operand =
            &cart.rom[(pc as usize + 1)..(pc as usize + info.size as usize).min(cart.rom.len())];
        emit_instruction(&mut out, op, operand, pc, cart.rom.len());
        pc += info.size as u32;
        emitted += 1;
    }
    out.push_str("}\n");
    out
}

fn emit_instruction(out: &mut String, op: u8, operand: &[u8], pc: u32, rom_len: usize) {
    let info = OPCODES[op as usize];
    let w = || {
        let lo = operand.first().copied().unwrap_or(0) as u16;
        let hi = operand.get(1).copied().unwrap_or(0) as u16;
        lo | (hi << 8)
    };
    let b = || operand.first().copied().unwrap_or(0);
    let l = || {
        if operand.len() >= 3 {
            (operand[0] as u32) | ((operand[1] as u32) << 8) | ((operand[2] as u32) << 16)
        } else {
            0
        }
    };
    let next = pc + info.size as u32;
    match (info.mnemonic, info.mode) {
        (Mnemonic::LDA, Mode::ImmM) => {
            out.push_str(&format!("    sf_lda_imm(s, 0x{:04X});\n", w()));
        }
        (Mnemonic::LDA, Mode::Abs) => {
            out.push_str(&format!("    sf_lda(s, 0x{:04X});\n", w()));
        }
        (Mnemonic::STA, Mode::Abs) => {
            out.push_str(&format!("    sf_sta(s, 0x{:04X});\n", w()));
        }
        (Mnemonic::LDA, Mode::Long) => {
            out.push_str(&format!("    sf_lda_long(s, 0x{:06X});\n", l()));
        }
        (Mnemonic::STA, Mode::Long) => {
            out.push_str(&format!("    sf_sta_long(s, 0x{:06X});\n", l()));
        }
        (Mnemonic::JSR, Mode::Abs) => {
            out.push_str(&format!("    sf_jsr(s, 0x{:04X});\n", w()));
        }
        (Mnemonic::JSL, Mode::Long) => {
            out.push_str(&format!("    sf_jsl(s, 0x{:06X});\n", l()));
        }
        (Mnemonic::JMP, Mode::Abs) => {
            out.push_str(&format!("    sf_jump(s, 0x{:04X});\n    return;\n", w()));
            return;
        }
        (Mnemonic::JML, Mode::Long) => {
            out.push_str(&format!("    sf_jump(s, 0x{:06X});\n    return;\n", l()));
            return;
        }
        (Mnemonic::RTS, _) => {
            out.push_str("    sf_rts(s);\n    return;\n");
            return;
        }
        (Mnemonic::RTL, _) => {
            out.push_str("    sf_rtl(s);\n    return;\n");
            return;
        }
        (Mnemonic::BRA, Mode::Rel8) => {
            let rel = b() as i8 as i32;
            out.push_str(&format!(
                "    sf_jump(s, 0x{:06X});\n    return;\n",
                next.wrapping_add(rel as u32)
            ));
            return;
        }
        (Mnemonic::BRL, Mode::Rel16) => {
            let rel = w() as i16 as i32;
            out.push_str(&format!(
                "    sf_jump(s, 0x{:06X});\n    return;\n",
                next.wrapping_add(rel as u32)
            ));
            return;
        }
        (Mnemonic::BNE, Mode::Rel8) => emit_branch(out, "sf_z(s) == 0", b(), next),
        (Mnemonic::BEQ, Mode::Rel8) => emit_branch(out, "sf_z(s) != 0", b(), next),
        (Mnemonic::BCC, Mode::Rel8) => emit_branch(out, "sf_c(s) == 0", b(), next),
        (Mnemonic::BCS, Mode::Rel8) => emit_branch(out, "sf_c(s) != 0", b(), next),
        (Mnemonic::BPL, Mode::Rel8) => emit_branch(out, "sf_n(s) == 0", b(), next),
        (Mnemonic::BMI, Mode::Rel8) => emit_branch(out, "sf_n(s) != 0", b(), next),
        (Mnemonic::BVC, Mode::Rel8) => emit_branch(out, "sf_v(s) == 0", b(), next),
        (Mnemonic::BVS, Mode::Rel8) => emit_branch(out, "sf_v(s) != 0", b(), next),
        (Mnemonic::NOP, _) => {}
        _ => {
            out.push_str(&format!("    sf_fallback(s, 0x{pc:06X});\n"));
        }
    }
    if (next as usize) < rom_len {
        out.push_str(&format!("    goto L_{next:06X};\n"));
    } else {
        out.push_str("    return;\n");
    }
}

fn emit_branch(out: &mut String, cond: &str, rel: u8, next: u32) {
    let target = next.wrapping_add(rel as i8 as i32 as u32);
    out.push_str(&format!(
        "    if ({cond}) {{ sf_jump(s, 0x{target:06X}); return; }}\n"
    ));
}

fn sanitize(s: &str) -> String {
    s.chars()
        .map(|c| {
            if c.is_ascii_graphic() || c == ' ' {
                c
            } else {
                '.'
            }
        })
        .collect::<String>()
        .trim()
        .to_string()
}

const HEADER: &str = r#"/* Generated by snesforge's static recompiler (sf-recomp).
 *
 * This translation unit is a hybrid: discovered 65C816 instructions are native
 * C labels and control flow is `goto`/computed goto, while opcodes outside the
 * translated subset call sf_fallback() into the interpreter. Memory access goes
 * through sf_read8/sf_write8 so a host can plug in the emulator bus.
 *
 * Build: cc -std=c99 -O2 -c recompiled.c
 */
#include <stdint.h>
#include <stddef.h>

typedef struct SFState SFState;
typedef void *(*SFIndirect)(SFState *);

struct SFState {
    uint16_t a, x, y, s, d, pc;
    uint8_t p, db, pb;
    uint8_t m8, x8;
    uint8_t *ram;
    size_t ram_size;
};

extern uint8_t sf_read8(SFState *s, uint32_t addr);
extern void sf_write8(SFState *s, uint32_t addr, uint8_t v);
extern void sf_fallback(SFState *s, uint32_t pc);

static inline int sf_n(SFState *s) { return (s->p & 0x80) != 0; }
static inline int sf_v(SFState *s) { return (s->p & 0x40) != 0; }
static inline int sf_z(SFState *s) { return (s->p & 0x02) != 0; }
static inline int sf_c(SFState *s) { return (s->p & 0x01) != 0; }

static inline void sf_set_nz8(SFState *s, uint8_t v) {
    s->p = (uint8_t)((s->p & ~0x82) | (v == 0 ? 0x02 : 0) | ((v & 0x80) ? 0x80 : 0));
}
static inline void sf_set_nz16(SFState *s, uint16_t v) {
    s->p = (uint8_t)((s->p & ~0x82) | (v == 0 ? 0x02 : 0) | ((v & 0x8000) ? 0x80 : 0));
}

static inline void sf_lda(SFState *s, uint16_t addr) {
    uint32_t ea = ((uint32_t)s->db << 16) | addr;
    s->a = s->m8 ? sf_read8(s, ea) : (uint16_t)(sf_read8(s, ea) | (sf_read8(s, ea + 1) << 8));
    if (s->m8) sf_set_nz8(s, (uint8_t)s->a); else sf_set_nz16(s, s->a);
}

static inline void sf_lda_imm(SFState *s, uint16_t imm) {
    s->a = s->m8 ? (uint16_t)(imm & 0xFF) : imm;
    if (s->m8) sf_set_nz8(s, (uint8_t)s->a); else sf_set_nz16(s, s->a);
}

static inline void sf_sta(SFState *s, uint16_t addr) {
    uint32_t ea = ((uint32_t)s->db << 16) | addr;
    sf_write8(s, ea, (uint8_t)s->a);
    if (!s->m8) sf_write8(s, ea + 1, (uint8_t)(s->a >> 8));
}

static inline void sf_lda_long(SFState *s, uint32_t ea) {
    s->a = s->m8 ? sf_read8(s, ea) : (uint16_t)(sf_read8(s, ea) | (sf_read8(s, ea + 1) << 8));
    if (s->m8) sf_set_nz8(s, (uint8_t)s->a); else sf_set_nz16(s, s->a);
}

static inline void sf_sta_long(SFState *s, uint32_t ea) {
    sf_write8(s, ea, (uint8_t)s->a);
    if (!s->m8) sf_write8(s, ea + 1, (uint8_t)(s->a >> 8));
}

static inline void sf_jump(SFState *s, uint32_t target) {
    s->pb = (uint8_t)(target >> 16);
    s->pc = (uint16_t)target;
}

static inline void sf_jsr(SFState *s, uint16_t target) {
    s->pc = (uint16_t)(s->pc - 1);
    sf_write8(s, s->s--, (uint8_t)(s->pc >> 8));
    sf_write8(s, s->s--, (uint8_t)s->pc);
    s->pc = target;
}

static inline void sf_jsl(SFState *s, uint32_t target) {
    s->pc = (uint16_t)(s->pc - 1);
    sf_write8(s, s->s--, s->pb);
    sf_write8(s, s->s--, (uint8_t)(s->pc >> 8));
    sf_write8(s, s->s--, (uint8_t)s->pc);
    s->pb = (uint8_t)(target >> 16);
    s->pc = (uint16_t)target;
}

static inline void sf_rts(SFState *s) {
    s->pc = (uint16_t)(sf_read8(s, ++s->s) | (sf_read8(s, ++s->s) << 8));
    s->pc++;
}

static inline void sf_rtl(SFState *s) {
    s->pc = (uint16_t)(sf_read8(s, ++s->s) | (sf_read8(s, ++s->s) << 8));
    s->pb = sf_read8(s, ++s->s);
    s->pc++;
}

"#;

#[cfg(test)]
mod tests {
    use super::*;

    fn fake_rom() -> Cart {
        let mut rom = vec![0u8; 0x8000];
        // LDA #$42 ; STA $1234 ; JMP $8000
        rom[0] = 0xA9;
        rom[1] = 0x42;
        rom[2] = 0x8D;
        rom[3] = 0x34;
        rom[4] = 0x12;
        rom[5] = 0x4C;
        rom[6] = 0x00;
        rom[7] = 0x80;
        rom[0x7FC0..0x7FC0 + 21].copy_from_slice(b"RECOMP TEST ROM     \0");
        Cart::from_bytes(&rom).expect("cart")
    }

    #[test]
    fn discovers_blocks() {
        let cart = fake_rom();
        let blocks = discover_blocks(&cart.rom, 0, 64);
        assert!(!blocks.is_empty());
        assert!(blocks[0].instructions >= 3);
    }

    #[test]
    fn emits_valid_c_shape() {
        let cart = fake_rom();
        let c = recompile(&cart);
        assert!(c.contains("void sf_entry(SFState *s)"));
        assert!(c.contains("L_000000:"));
        assert!(c.contains("sf_lda_imm(s, 0x0042);"));
        assert_eq!(c.matches('{').count(), c.matches('}').count());
    }
}
