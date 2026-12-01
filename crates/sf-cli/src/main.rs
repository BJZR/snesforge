//! snesforge command line tools.
//!
//! Subcommands: `run` (headless frames + PPM screenshot), `info`, `bench`,
//! `disasm`, `recomp` (static recompiler to C) and `version`.

use sf_core::disasm::disassemble;
use sf_core::{System, SCREEN_H, SCREEN_W};
use std::io::Write;
use std::time::Instant;

fn usage() -> ! {
    eprintln!(
        "snesforge {version}

usage:
  snesforge run <rom> [--frames N] [--dump out.ppm] [--save out.srm]
  snesforge info <rom>
  snesforge bench <rom> [--frames N]
  snesforge disasm <rom> [--at HEX] [--count N]
  snesforge recomp <rom> [-o out.c]
  snesforge version
",
        version = env!("CARGO_PKG_VERSION")
    );
    std::process::exit(2);
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.is_empty() {
        usage();
    }
    let result = match args[0].as_str() {
        "run" => cmd_run(&args[1..]),
        "info" => cmd_info(&args[1..]),
        "bench" | "benchmark" => cmd_bench(&args[1..]),
        "disasm" => cmd_disasm(&args[1..]),
        "recomp" => cmd_recomp(&args[1..]),
        "version" | "--version" | "-V" => {
            println!("snesforge {}", env!("CARGO_PKG_VERSION"));
            Ok(())
        }
        "help" | "--help" | "-h" => usage(),
        other => {
            eprintln!("unknown command: {other}");
            usage();
        }
    };
    if let Err(e) = result {
        eprintln!("error: {e}");
        std::process::exit(1);
    }
}

fn flag<'a>(args: &'a [String], name: &str) -> Option<&'a str> {
    args.iter()
        .position(|a| a == name)
        .and_then(|i| args.get(i + 1))
        .map(|s| s.as_str())
}

fn rom_arg(args: &[String]) -> Result<&str, String> {
    args.iter()
        .find(|a| !a.starts_with("--"))
        .map(|s| s.as_str())
        .ok_or_else(|| "missing <rom> argument".to_string())
}

fn load(rom: &str) -> Result<System, String> {
    let data = std::fs::read(rom).map_err(|e| format!("{rom}: {e}"))?;
    System::from_rom(&data).map_err(|e| format!("{rom}: {e}"))
}

fn cmd_info(args: &[String]) -> Result<(), String> {
    let sys = load(rom_arg(args)?)?;
    let i = sys.info();
    println!("title      : {}", i.title);
    println!("mapping    : {:?}", i.map);
    println!("rom size   : {} KiB", i.rom_size / 1024);
    println!("sram size  : {} KiB", i.sram_size / 1024);
    println!("battery    : {}", i.has_battery);
    println!(
        "coprocessor: {}",
        i.coprocessor.unwrap_or("none (plain 65C816)")
    );
    Ok(())
}

fn cmd_run(args: &[String]) -> Result<(), String> {
    let rom = rom_arg(args)?;
    let frames: u32 = flag(args, "--frames")
        .unwrap_or("600")
        .parse()
        .map_err(|_| "invalid --frames".to_string())?;
    let mut sys = load(rom)?;
    for _ in 0..frames {
        sys.run_frame();
    }
    println!(
        "ran {frames} frames ({} cpu cycles, {:.1} MHz-equivalent)",
        sys.cpu_cycles,
        sys.cpu_cycles as f64 / (frames as f64 / 60.0) / 1e6
    );
    if let Some(path) = flag(args, "--dump") {
        let ppm = encode_ppm(sys.framebuffer());
        std::fs::write(path, ppm).map_err(|e| format!("{path}: {e}"))?;
        println!("wrote {path} ({}x{})", SCREEN_W, SCREEN_H);
    }
    if let Some(path) = flag(args, "--save") {
        std::fs::write(path, &sys.bus.cart.sram).map_err(|e| format!("{path}: {e}"))?;
        println!("wrote {path} ({} bytes SRAM)", sys.bus.cart.sram.len());
    }
    Ok(())
}

fn cmd_bench(args: &[String]) -> Result<(), String> {
    let rom = rom_arg(args)?;
    let frames: u32 = flag(args, "--frames")
        .unwrap_or("600")
        .parse()
        .map_err(|_| "invalid --frames".to_string())?;
    // The interpreter is the only CPU backend today; the flag exists so scripts
    // written against the planned block cache keep working unchanged.
    let _ = args.iter().any(|a| a == "--no-recompiler");
    let json = args.iter().any(|a| a == "--json");
    let mut sys = load(rom)?;
    // Warm up caches and the PPU.
    for _ in 0..10 {
        sys.run_frame();
    }
    let t = Instant::now();
    for _ in 0..frames {
        sys.run_frame();
    }
    let dt = t.elapsed().as_secs_f64();
    let fps = frames as f64 / dt;
    let speed = fps / 60.0988;
    if json {
        println!(
            "{{\"frames\":{frames},\"elapsed_seconds\":{dt:.4},\"fps\":{fps:.2},\"realtime\":{speed:.3},\"cpu_cycles\":{}}}",
            sys.cpu_cycles
        );
    } else {
        println!("frames   : {frames}");
        println!("elapsed  : {dt:.3} s");
        println!("fps      : {fps:.1}");
        println!("realtime : {speed:.2}x");
        println!("cycles   : {}", sys.cpu_cycles);
    }
    Ok(())
}

fn cmd_disasm(args: &[String]) -> Result<(), String> {
    let rom = rom_arg(args)?;
    let sys = load(rom)?;
    let at = flag(args, "--at")
        .map(|s| u32::from_str_radix(s.trim_start_matches("0x"), 16))
        .transpose()
        .map_err(|_| "invalid --at".to_string())?
        .unwrap_or(0x008000);
    let count: usize = flag(args, "--count")
        .unwrap_or("32")
        .parse()
        .map_err(|_| "invalid --count".to_string())?;
    let mut addr = at;
    let out = std::io::stdout();
    let mut lock = out.lock();
    for _ in 0..count {
        let bank = (addr >> 16) as u8;
        let pc = addr as u16;
        let (text, len) = disassemble(bank, pc, |a| {
            sys.bus
                .cart
                .rom_offset(a)
                .map(|o| sys.bus.cart.rom[o])
                .unwrap_or(0)
        });
        let raw: Vec<String> = (0..len)
            .map(|i| {
                format!(
                    "{:02X}",
                    sys.bus
                        .cart
                        .rom_offset(addr + i as u32)
                        .map(|o| sys.bus.cart.rom[o])
                        .unwrap_or(0)
                )
            })
            .collect();
        let _ = writeln!(lock, "{bank:02X}:{pc:04X}  {:<10} {text}", raw.join(" "));
        addr = addr.wrapping_add(len as u32);
    }
    Ok(())
}

fn cmd_recomp(args: &[String]) -> Result<(), String> {
    let rom = rom_arg(args)?;
    let data = std::fs::read(rom).map_err(|e| format!("{rom}: {e}"))?;
    let cart = sf_core::cart::Cart::from_bytes(&data).map_err(|e| e.to_string())?;
    let out = flag(args, "-o").unwrap_or("recompiled.c");
    let c = sf_recomp::recompile(&cart);
    std::fs::write(out, c).map_err(|e| format!("{out}: {e}"))?;
    println!("wrote {out}");
    Ok(())
}

fn encode_ppm(fb: &[u32]) -> Vec<u8> {
    let mut out = Vec::with_capacity(fb.len() * 3 + 32);
    out.extend_from_slice(format!("P6\n{SCREEN_W} {SCREEN_H}\n255\n").as_bytes());
    for px in fb {
        out.push((px >> 16) as u8);
        out.push((px >> 8) as u8);
        out.push(*px as u8);
    }
    out
}
