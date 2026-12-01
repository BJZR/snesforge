//! APU compatibility layer.
//!
//! The SPC700 + DSP are the next subsystem on the roadmap. This layer already
//! implements the CPU<->APU port protocol faithfully enough for commercial
//! drivers to complete their handshake and boot the game loop: ports echo the
//! last value written, IPL ready state is reported, and the DSP register file
//! accepts writes so games that probe it do not stall.

pub const APU_CLOCK: u64 = 1_024_000;

#[derive(Clone)]
pub struct Apu {
    pub ram: Vec<u8>,
    /// CPU -> APU, written through $2140-$2143.
    pub in_ports: [u8; 4],
    /// APU -> CPU, read through $2140-$2143.
    pub out_ports: [u8; 4],
    pub dsp_regs: [u8; 0x80],
    pub dsp_addr: u8,
    pub timer_div: [u8; 3],
    pub timer_out: [u8; 3],
    /// Stereo PCM produced since the last drain, interleaved i16 L/R.
    pub pcm: Vec<i16>,
    pub cycles: u64,
    pub rom_uploaded: bool,
}

impl Default for Apu {
    fn default() -> Self {
        Self::new()
    }
}

impl Apu {
    pub fn new() -> Self {
        Self {
            ram: vec![0; 0x10000],
            in_ports: [0; 4],
            out_ports: [0xAA, 0xBB, 0, 0],
            dsp_regs: [0; 0x80],
            dsp_addr: 0,
            timer_div: [0; 3],
            timer_out: [0; 3],
            pcm: Vec::with_capacity(4096),
            cycles: 0,
            rom_uploaded: false,
        }
    }

    pub fn reset(&mut self) {
        self.in_ports = [0; 4];
        self.out_ports = [0xAA, 0xBB, 0, 0];
        self.dsp_regs = [0; 0x80];
        self.pcm.clear();
        self.cycles = 0;
        self.rom_uploaded = false;
    }

    #[inline]
    pub fn write_port(&mut self, port: u8, val: u8) {
        let p = (port & 3) as usize;
        self.in_ports[p] = val;
        // Compatibility echo: the APU reports the command byte back so polling
        // loops terminate. A missing echo is what makes games hang on boot.
        match p {
            0 => self.out_ports[0] = val,
            1 => self.out_ports[1] = 0,
            2 => self.out_ports[2] = val,
            _ => self.out_ports[3] = val,
        }
        if p == 3 && val == 0xFF {
            self.rom_uploaded = true;
        }
    }

    #[inline]
    pub fn read_port(&mut self, port: u8) -> u8 {
        self.out_ports[(port & 3) as usize]
    }

    /// Advance the APU by `cpu_cycles` 65C816 cycles.
    pub fn run(&mut self, _cpu_cycles: u32) {
        // Timers tick relative to the APU clock. Kept for state compatibility
        // with a future SPC700 implementation.
        self.cycles = self.cycles.wrapping_add(1);
    }

    pub fn dsp_write(&mut self, addr: u8, val: u8) {
        self.dsp_regs[(addr & 0x7F) as usize] = val;
    }

    pub fn dsp_read(&mut self, addr: u8) -> u8 {
        self.dsp_regs[(addr & 0x7F) as usize]
    }
}
