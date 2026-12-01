use sf_core::cart::Cart;
use sf_core::{System, SCREEN_H, SCREEN_W};

fn sys_with(code: &[u8]) -> System {
    let mut sys = System::new(Cart::empty());
    for (i, b) in code.iter().enumerate() {
        sys.bus.write(i as u32, *b);
    }
    sys.cpu.r.pb = 0;
    sys.cpu.r.pc = 0;
    sys.cpu.r.e = false;
    sys.cpu.r.p = 0;
    sys.cpu.r.s = 0x01FF;
    sys.cpu.r.d = 0;
    sys.cpu.r.db = 0;
    sys
}

#[test]
fn lda_immediate_8bit() {
    let mut sys = sys_with(&[0xA9, 0x42]);
    sys.cpu.r.p = 0x20; // M set: 8-bit accumulator
    sys.cpu.step(&mut sys.bus);
    assert_eq!(sys.cpu.r.a & 0xFF, 0x42);
    assert_eq!(sys.cpu.r.pc, 2);
    assert_eq!(sys.cpu.r.p & 0x82, 0); // no N, no Z
}

#[test]
fn lda_immediate_16bit() {
    let mut sys = sys_with(&[0xA9, 0x34, 0x12]);
    sys.cpu.r.p = 0; // 16-bit accumulator
    sys.cpu.step(&mut sys.bus);
    assert_eq!(sys.cpu.r.a, 0x1234);
    assert_eq!(sys.cpu.r.pc, 3);
}

#[test]
fn adc_sets_overflow_and_negative() {
    let mut sys = sys_with(&[0x18, 0xA9, 0x7F, 0x69, 0x01]);
    sys.cpu.r.p = 0x20; // 8-bit
    sys.cpu.step(&mut sys.bus); // CLC
    sys.cpu.step(&mut sys.bus); // LDA #$7F
    sys.cpu.step(&mut sys.bus); // ADC #$01
    assert_eq!(sys.cpu.r.a & 0xFF, 0x80);
    assert_eq!(sys.cpu.r.p & 0x80, 0x80, "N set");
    assert_eq!(sys.cpu.r.p & 0x40, 0x40, "V set");
    assert_eq!(sys.cpu.r.p & 0x01, 0, "C clear");
}

#[test]
fn jsr_and_rts() {
    // 0000: JSR $0008
    // 0003: LDA #$01
    // 0005: NOP
    // 0006: NOP
    // 0007: NOP
    // 0008: LDA #$AA
    // 000A: RTS
    let code = [
        0x20, 0x08, 0x00, 0xA9, 0x01, 0xEA, 0xEA, 0xEA, 0xA9, 0xAA, 0x60,
    ];
    let mut sys = sys_with(&code);
    sys.cpu.r.p = 0x20;
    sys.cpu.step(&mut sys.bus); // JSR
    assert_eq!(sys.cpu.r.pc, 0x0008);
    sys.cpu.step(&mut sys.bus); // LDA #$AA
    assert_eq!(sys.cpu.r.a & 0xFF, 0xAA);
    sys.cpu.step(&mut sys.bus); // RTS
    assert_eq!(sys.cpu.r.pc, 0x0003);
}

#[test]
fn branch_loop() {
    // 0000: LDX #$03
    // 0002: DEX
    // 0003: BNE $0002
    // 0005: NOP
    let mut sys = sys_with(&[0xA2, 0x03, 0xCA, 0xD0, 0xFD, 0xEA]);
    sys.cpu.r.p = 0x30;
    for _ in 0..20 {
        sys.cpu.step(&mut sys.bus);
        if sys.cpu.r.pc == 5 {
            break;
        }
    }
    assert_eq!(sys.cpu.r.x, 0);
    assert_eq!(sys.cpu.r.pc, 5);
}

#[test]
fn direct_page_store_and_load() {
    let code = [0xA9, 0x55, 0x85, 0x10, 0xA9, 0x00, 0xA5, 0x10];
    let mut sys = sys_with(&code);
    sys.cpu.r.p = 0x20;
    for _ in 0..4 {
        sys.cpu.step(&mut sys.bus);
    }
    assert_eq!(sys.bus.read(0x10), 0x55);
    assert_eq!(sys.cpu.r.a & 0xFF, 0x55);
}

#[test]
fn indirect_indexed_load() {
    // dp $10 holds $2000; LDA ($10),Y with Y=2 reads $2002.
    let mut sys = sys_with(&[0xA0, 0x02, 0xB1, 0x10]);
    sys.bus.write(0x10, 0x00);
    sys.bus.write(0x11, 0x04);
    sys.bus.write(0x0402, 0x99);
    sys.cpu.r.p = 0x30; // 8-bit A/X/Y
    sys.cpu.step(&mut sys.bus); // LDY #2
    sys.cpu.step(&mut sys.bus); // LDA ($10),Y
    assert_eq!(sys.cpu.r.a & 0xFF, 0x99);
}

#[test]
fn stack_push_pull() {
    let code = [0xA9, 0x77, 0x48, 0xA9, 0x00, 0x68];
    let mut sys = sys_with(&code);
    sys.cpu.r.p = 0x20;
    for _ in 0..4 {
        sys.cpu.step(&mut sys.bus);
    }
    assert_eq!(sys.cpu.r.a & 0xFF, 0x77);
    assert_eq!(sys.cpu.r.pc, 6);
}

#[test]
fn block_move_copies_bytes() {
    // MVN $01,$02 copies from bank $02 to bank $01, A = count-1.
    let mut sys = sys_with(&[0x54, 0x01, 0x02]);
    sys.bus.write(0x02_0000, 0xDE);
    sys.bus.write(0x02_0001, 0xAD);
    sys.cpu.r.a = 1;
    sys.cpu.r.p = 0;
    sys.cpu.r.x = 0;
    sys.cpu.r.y = 0;
    sys.cpu.step(&mut sys.bus);
    sys.cpu.step(&mut sys.bus);
    assert_eq!(sys.bus.read(0x01_0000), 0xDE);
    assert_eq!(sys.bus.read(0x01_0001), 0xAD);
}

#[test]
fn frame_loop_is_stable() {
    let mut sys = System::new(Cart::empty());
    for _ in 0..3 {
        let fb = sys.run_frame();
        assert_eq!(fb.len(), SCREEN_W * SCREEN_H);
    }
    assert!(sys.frame_count >= 3);
}

#[test]
fn save_state_roundtrip() {
    let mut sys = System::new(Cart::empty());
    sys.cpu.r.a = 0xBEEF;
    sys.cpu.r.x = 0x1234;
    sys.bus.wram[0x1234] = 0x56;
    let st = sys.save_state();
    sys.cpu.r.a = 0;
    sys.cpu.r.x = 0;
    sys.bus.wram[0x1234] = 0;
    sys.load_state(&st).unwrap();
    assert_eq!(sys.cpu.r.a, 0xBEEF);
    assert_eq!(sys.cpu.r.x, 0x1234);
    assert_eq!(sys.bus.wram[0x1234], 0x56);
}
