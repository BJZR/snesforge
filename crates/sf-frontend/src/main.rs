//! snesforge desktop frontend.
//!
//! Minimal, dependency-light window: minifb for video and input, the core for
//! everything else. Audio output is the next step (cpal behind a feature flag,
//! since it needs ALSA headers at build time).

use minifb::{Key, KeyRepeat, Scale, Window, WindowOptions};
use sf_core::bus::{
    JOY_A, JOY_B, JOY_DOWN, JOY_L, JOY_LEFT, JOY_R, JOY_RIGHT, JOY_SELECT, JOY_START, JOY_UP,
    JOY_X, JOY_Y,
};
use sf_core::{System, SCREEN_H, SCREEN_W};
use std::path::{Path, PathBuf};

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let Some(rom_path) = args.iter().find(|a| !a.starts_with("--")) else {
        eprintln!("usage: snesforge-gui <rom.sfc> [--scale 1..4]");
        std::process::exit(2);
    };
    let scale = args
        .iter()
        .position(|a| a == "--scale")
        .and_then(|i| args.get(i + 1))
        .and_then(|s| s.parse::<usize>().ok())
        .unwrap_or(3);
    let scale = match scale {
        1 => Scale::X1,
        2 => Scale::X2,
        _ => Scale::X4,
    };

    let data = match std::fs::read(rom_path) {
        Ok(d) => d,
        Err(e) => {
            eprintln!("{rom_path}: {e}");
            std::process::exit(1);
        }
    };
    let mut sys = match System::from_rom(&data) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("{rom_path}: {e}");
            std::process::exit(1);
        }
    };
    let srm_path = Path::new(rom_path).with_extension("srm");
    if sys.bus.cart.has_battery {
        if let Ok(srm) = std::fs::read(&srm_path) {
            let len = srm.len().min(sys.bus.cart.sram.len());
            sys.bus.cart.sram[..len].copy_from_slice(&srm[..len]);
            sys.bus.cart.sram_dirty = false;
            println!("loaded {}", srm_path.display());
        }
    }
    let info = sys.info();
    println!(
        "{} | {:?} | {} KiB ROM | {} KiB SRAM",
        info.title,
        info.map,
        info.rom_size / 1024,
        info.sram_size / 1024
    );

    let mut window = Window::new(
        "snesforge",
        SCREEN_W,
        SCREEN_H,
        WindowOptions {
            resize: true,
            scale,
            ..Default::default()
        },
    )
    .expect("cannot open window");
    window.set_target_fps(60);
    window.set_title(&format!("snesforge - {}", info.title));

    let state_path = state_path(Path::new(rom_path));
    let mut frame = 0u64;
    let mut paused = false;
    while window.is_open() && !window.is_key_down(Key::Escape) {
        let mut buttons = 0u16;
        if window.is_key_down(Key::Z) {
            buttons |= JOY_B;
        }
        if window.is_key_down(Key::X) {
            buttons |= JOY_A;
        }
        if window.is_key_down(Key::A) {
            buttons |= JOY_Y;
        }
        if window.is_key_down(Key::S) {
            buttons |= JOY_X;
        }
        if window.is_key_down(Key::Q) {
            buttons |= JOY_L;
        }
        if window.is_key_down(Key::W) {
            buttons |= JOY_R;
        }
        if window.is_key_down(Key::Enter) {
            buttons |= JOY_START;
        }
        if window.is_key_down(Key::RightShift) {
            buttons |= JOY_SELECT;
        }
        if window.is_key_down(Key::Up) {
            buttons |= JOY_UP;
        }
        if window.is_key_down(Key::Down) {
            buttons |= JOY_DOWN;
        }
        if window.is_key_down(Key::Left) {
            buttons |= JOY_LEFT;
        }
        if window.is_key_down(Key::Right) {
            buttons |= JOY_RIGHT;
        }
        sys.set_buttons(0, buttons);

        if window.is_key_pressed(Key::F5, KeyRepeat::No) {
            match std::fs::write(&state_path, sys.save_state()) {
                Ok(_) => println!("state saved to {}", state_path.display()),
                Err(e) => eprintln!("save state: {e}"),
            }
        }
        if window.is_key_pressed(Key::F8, KeyRepeat::No) {
            match std::fs::read(&state_path) {
                Ok(bytes) => match sys.load_state(&bytes) {
                    Ok(_) => println!("state loaded"),
                    Err(e) => eprintln!("load state: {e}"),
                },
                Err(e) => eprintln!("load state: {e}"),
            }
        }
        if window.is_key_pressed(Key::P, KeyRepeat::No) {
            paused = !paused;
            println!("{}", if paused { "paused" } else { "running" });
        }
        if window.is_key_pressed(Key::F2, KeyRepeat::No) {
            sys.reset();
            println!("reset");
        }

        if !paused {
            // Hold F to fast-forward: extra frames per presented frame.
            let frames = if window.is_key_down(Key::F) { 4 } else { 1 };
            for _ in 0..frames {
                sys.run_frame();
            }
            frame += frames as u64;
        }
        if frame % 600 == 0 {
            let title = format!(
                "snesforge - {} - {} fps target - {} frames",
                info.title, 60, frame
            );
            window.set_title(&title);
        }
        if window
            .update_with_buffer(sys.framebuffer(), SCREEN_W, SCREEN_H)
            .is_err()
        {
            break;
        }
    }

    // Persist battery-backed SRAM on exit.
    if sys.bus.cart.has_battery && sys.bus.cart.sram_dirty {
        let srm = Path::new(rom_path).with_extension("srm");
        if let Err(e) = std::fs::write(&srm, &sys.bus.cart.sram) {
            eprintln!("could not write {}: {e}", srm.display());
        } else {
            println!("saved {}", srm.display());
        }
    }
}

fn state_path(rom: &Path) -> PathBuf {
    rom.with_extension("state")
}
