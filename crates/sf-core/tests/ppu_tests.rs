use sf_core::cart::Cart;
use sf_core::System;

#[test]
fn ppu_renders_cgram_backdrop() {
    // LoROM image: enable the screen, set backdrop colour to pure red.
    let mut rom = vec![0u8; 0x8000];
    let code: &[u8] = &[
        0xA9, 0x0F, 0x8D, 0x00, 0x21, // LDA #$0F ; STA $2100 (brightness 15, screen on)
        0xA9, 0x00, 0x8D, 0x21, 0x21, // LDA #$00 ; STA $2121 (CGADD = 0)
        0xA9, 0x1F, 0x8D, 0x22, 0x21, // LDA #$1F ; STA $2122 (red, low byte)
        0xA9, 0x00, 0x8D, 0x22, 0x21, // LDA #$00 ; STA $2122 (high byte)
        0x4C, 0x00, 0x80, // JMP $8000
    ];
    rom[..code.len()].copy_from_slice(code);
    rom[0x7FC0..0x7FC0 + 21].copy_from_slice(b"PPU TEST             ");
    rom[0x7FFC] = 0x00;
    rom[0x7FFD] = 0x80;
    let mut sys = System::new(Cart::from_bytes(&rom).unwrap());
    let fb = sys.run_frame();
    assert_eq!(fb[0], 0xFF0000, "backdrop should be pure red");
    assert_eq!(fb[0], fb[100 * 256 + 100]);
}
