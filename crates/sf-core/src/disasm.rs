//! 65C816 disassembler. Shared by the CLI and the static recompiler.

use crate::cpu::Mode;
use crate::opcodes::OPCODES;

/// Decode one instruction at `pc`, reading bytes through `peek`.
/// Returns the formatted text and the instruction length in bytes.
pub fn disassemble<F: Fn(u32) -> u8>(bank: u8, pc: u16, peek: F) -> (String, u8) {
    let op = peek(((bank as u32) << 16) | pc as u32);
    let info = OPCODES[op as usize];
    let mut bytes = [0u8; 3];
    let n = (info.size - 1) as usize;
    for (i, b) in bytes.iter_mut().enumerate().take(n) {
        *b = peek(((bank as u32) << 16) | (pc.wrapping_add(1 + i as u16)) as u32);
    }
    let text = format_instruction(op, &bytes[..n]);
    (text, info.size)
}

pub fn format_instruction(op: u8, operand: &[u8]) -> String {
    let info = OPCODES[op as usize];
    let name = info.mnemonic.name();
    let b = |i: usize| operand.get(i).copied().unwrap_or(0);
    let w = |i: usize| u16::from_le_bytes([b(i), b(i + 1)]);
    let l = |i: usize| u32::from_le_bytes([b(i), b(i + 1), b(i + 2), 0]);
    let ea = match info.mode {
        Mode::Imp => String::new(),
        Mode::Acc => " A".into(),
        Mode::ImmM | Mode::ImmX | Mode::Imm8 => format!(" #${:02X}", b(0)),
        Mode::Imm16 => format!(" #${:04X}", w(0)),
        Mode::Dp => format!(" ${:02X}", b(0)),
        Mode::DpX => format!(" ${:02X},X", b(0)),
        Mode::DpY => format!(" ${:02X},Y", b(0)),
        Mode::DpInd => format!(" (${:02X})", b(0)),
        Mode::DpIndX => format!(" (${:02X},X)", b(0)),
        Mode::DpIndY => format!(" (${:02X}),Y", b(0)),
        Mode::DpLong => format!(" [${:02X}]", b(0)),
        Mode::DpLongY => format!(" [${:02X}],Y", b(0)),
        Mode::Sr => format!(" ${:02X},S", b(0)),
        Mode::SrY => format!(" ${:02X},S,Y", b(0)),
        Mode::SrIndY => format!(" (${:02X},S),Y", b(0)),
        Mode::Abs => format!(" ${:04X}", w(0)),
        Mode::AbsX => format!(" ${:04X},X", w(0)),
        Mode::AbsY => format!(" ${:04X},Y", w(0)),
        Mode::Long => format!(" ${:06X}", l(0)),
        Mode::LongX => format!(" ${:06X},X", l(0)),
        Mode::Ind => format!(" (${:04X})", w(0)),
        Mode::IndX => format!(" (${:04X},X)", w(0)),
        Mode::IndLong => format!(" [${:04X}]", w(0)),
        Mode::Rel8 => {
            let off = b(0) as i8 as i32;
            format!(" ${:04X}", (0x8000i32.wrapping_add(off)) as u16)
        }
        Mode::Rel16 => {
            let off = w(0) as i16 as i32;
            format!(" ${:04X}", (0x8000i32.wrapping_add(off)) as u16)
        }
        Mode::Block => format!(" ${:02X},${:02X}", b(0), b(1)),
    };
    format!("{name}{ea}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_common_instructions() {
        assert_eq!(format_instruction(0xEA, &[]), "NOP");
        assert_eq!(format_instruction(0xA9, &[0x42]), "LDA #$42");
        assert_eq!(format_instruction(0xAD, &[0x34, 0x12]), "LDA $1234");
        assert_eq!(format_instruction(0x22, &[0x00, 0x80, 0x00]), "JSL $008000");
        assert_eq!(format_instruction(0x9D, &[0x00, 0x20]), "STA $2000,X");
    }
}
