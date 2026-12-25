//! Sound. Channels are advanced lazily, from one output change to the next, so silence costs nothing.
//! Mixing is the linear approximation documented by NESdev.
use crate::{fm::{Fm, FM_STEP}, Nes};

/// Loudness of Sunsoft's 16 volume steps, 3 dB apart.
const STEPS_5B: [i32; 16] = [0, 1, 1, 2, 3, 5, 7, 11, 15, 22, 31, 44, 63, 89, 126, 177];

pub const SAMPLE_RATE: u32 = 48000;
/// Samples per CPU cycle, 24-bit fixed point: American, European, and the Dendy: an American sound chip on a slower clock.
const STEP: [u64; 3] = [((SAMPLE_RATE as u64) << 24) / 1_789_773, ((SAMPLE_RATE as u64) << 24) / 1_662_607, ((SAMPLE_RATE as u64) << 24) / 1_773_448];
const LEN: [u8; 32] = [10,254,20,2,40,4,80,6,160,8,60,10,14,12,26,14,12,16,24,18,48,20,96,22,192,24,72,26,16,28,32,30];
const NOISE: [[u16; 16]; 2] = [
    [4,8,16,32,64,96,128,160,202,254,380,508,762,1016,2034,4068],
    [4,8,14,30,60,88,118,148,188,236,354,472,708,944,1890,3778]];
const DMC: [[u16; 16]; 2] = [
    [428,380,340,320,286,254,226,214,190,160,142,128,106,84,72,54],
    [398,354,316,298,276,236,210,198,176,148,132,118,98,78,66,50]];
/// Sequencer steps: two quarters, third quarter, last clock of the short and long sequences.
const SEQ: [[u64; 5]; 2] = [[7457, 14913, 22371, 29829, 37281], [8313, 16627, 24939, 33253, 41565]];
const DUTY: [u8; 4] = [0x40, 0x60, 0x78, 0x9F];
/// Four channels of the console, then up to three more from the cartridge.
const GAIN: [i32; 7] = [195, 195, 221, 128, 195, 195, 0];
/// Place of the cartridge among the voices of `Stage`.
const CARTRIDGE: usize = 5;
const DMC_GAIN: i32 = 87;
const VRC6_GAIN: i32 = 248;
const SUNSOFT_GAIN: i32 = 50;
const NAMCO_GAIN: i32 = 66;
const FM_GAIN: i32 = 3;
const FRAME_IRQ: u8 = 2;
const DMC_IRQ: u8 = 4;

crate::state::fields!(Chan: at period step len halt on vol start div decay sweep sweep_div sweep_reload out; );
#[derive(Clone, Copy)]
pub(crate) struct Chan {
    /// Clock of the next timer tick.
    at: u64,
    period: u16, step: u8, len: u8, halt: bool, on: bool,
    vol: u8, start: bool, div: u8, decay: u8,
    sweep: u8, sweep_div: u8, sweep_reload: bool,
    out: i32,
}

crate::state::fields!(Apu: ch namco namco_at namco_mute namco_next namco_turn namco_out namco_sum ym fm pal now seq_base seq five inhibit linear linear_set linear_reload lfsr noise_short dmc_at dmc_ctrl dmc_addr dmc_len dmc_ptr dmc_left dmc_buf dmc_bits dmc_shift dmc_quiet dmc_level dmc_out pcm5 pcm5_reads delta first acc low; owed stage);
#[derive(Clone)]
pub(crate) struct Apu {
    ch: [Chan; 7],
    /// Namco 163: its memory holds the waves and the state of up to eight channels.
    namco: [u8; 128], pub(crate) namco_at: u8, pub(crate) namco_mute: bool, namco_next: u64, namco_turn: u8, namco_out: [i32; 8], namco_sum: i32,
    /// Sunsoft 5B registers; the last one is the selected register.
    ym: [u8; 17],
    pub(crate) fm: Fm,
    /// 1 on European consoles: index of the tables above.
    pal: usize,
    now: u64, seq_base: u64, seq: usize, five: bool, inhibit: bool,
    linear: u8, linear_set: u8, linear_reload: bool,
    lfsr: u16, noise_short: bool,
    dmc_at: u64, dmc_ctrl: u8, dmc_addr: u8, dmc_len: u8, dmc_ptr: u16, dmc_left: u16,
    dmc_buf: Option<u8>, dmc_bits: u8, dmc_shift: u8, dmc_quiet: bool, dmc_level: u8, dmc_out: i32,
    /// Samples written to the MMC5, and whether it takes them from the program instead.
    pcm5: u8, pcm5_reads: bool,
    delta: [i32; 1024], first: u64, acc: i32, low: i32,
    /// Cycles taken from the processor by the samples just read; 0 outside `apu_run` and `apu_wr`.
    owed: u64,
    pub(crate) stage: Stage,
}

/// The sound as the player wants it: each voice at its own strength on each side. Never part of a state, and nothing hears it but the player.
#[derive(Clone)]
pub(crate) struct Stage {
    pub(crate) on: bool,
    /// Left and right of each voice, out of 256: both pulses, triangle, noise, samples, cartridge.
    pub(crate) gains: [[i32; 2]; 6],
    delta: [[i32; 2]; 1024], acc: [i32; 2], low: [i32; 2], pub(crate) pcm: [[i16; 2]; 1024],
}
impl Stage {
    const NEW: Stage = Stage { on: false, gains: [[256; 2]; 6], delta: [[0; 2]; 1024], acc: [0; 2], low: [0; 2], pcm: [[0; 2]; 1024] };
    /// As `Apu::mix`, for the two sides.
    const fn mix(&mut self, n: usize) {
        let mut k = 0;
        while k < 2 {
            let mut i = 0;
            while i < n {
                self.acc[k] += self.delta[i][k];
                self.delta[i][k] = 0;
                let v = self.acc[k] - self.low[k];
                self.low[k] += v >> 8;
                let s = v >> 8;
                self.pcm[i][k] = if s > 32767 { 32767 } else if s < -32768 { -32768 } else { s as i16 };
                i += 1;
            }
            self.delta[0][k] = self.delta[n][k];
            self.delta[1][k] = self.delta[n + 1][k];
            if n > 1 { self.delta[n][k] = 0; self.delta[n + 1][k] = 0; }
            k += 1;
        }
    }
}

impl Apu {
    pub const fn new() -> Apu {
        const C: Chan = Chan { at: 0, period: 0, step: 0, len: 0, halt: false, on: false, vol: 0, start: false, div: 0, decay: 0, sweep: 0, sweep_div: 0, sweep_reload: false, out: 0 };
        Apu {
            ch: [C; 7], namco: [0; 128], namco_at: 0, namco_mute: false, namco_next: 0, namco_turn: 7, namco_out: [0; 8], namco_sum: 0, ym: [0; 17], fm: Fm::NEW, pal: 0, now: 0, seq_base: 0, seq: 0, five: false, inhibit: false,
            linear: 0, linear_set: 0, linear_reload: false, lfsr: 1, noise_short: false,
            dmc_at: 0, dmc_ctrl: 0, dmc_addr: 0, dmc_len: 0, dmc_ptr: 0xC000, dmc_left: 0,
            dmc_buf: None, dmc_bits: 8, dmc_shift: 0, dmc_quiet: true, dmc_level: 0, dmc_out: 0, pcm5: 0, pcm5_reads: false,
            delta: [0; 1024], first: 0, acc: 0, low: 0, owed: 0, stage: Stage::NEW,
        }
    }

    const fn seq_time(&self) -> u64 {
        let t = &SEQ[self.pal & 1];
        self.seq_base + match self.seq { 3 if self.five => t[4], 3 => t[3] - 1, 4 => t[3], 5 => t[3] + 1, s => t[s] }
    }

    /// Adds an output change at clock `t`, spread over two samples.
    #[inline(always)]
    const fn emit(&mut self, voice: usize, gain: i32, change: i32, t: u64) {
        let p = t * STEP[self.pal];
        let i = ((p >> 24) - self.first) as usize;
        if change != 0 && i < 1023 {
            let f = (p >> 16 & 255) as i32;
            self.delta[i] += change * gain * (256 - f);
            self.delta[i + 1] += change * gain * f;
            if self.stage.on {
                let mut k = 0;
                while k < 2 {
                    let v = change * (gain * self.stage.gains[voice][k] >> 8);
                    self.stage.delta[i][k] += v * (256 - f);
                    self.stage.delta[i + 1][k] += v * f;
                    k += 1;
                }
            }
        }
    }
    #[inline(always)]
    const fn level(&mut self, c: usize, v: i32, t: u64) { self.level_gain(c, v, t, GAIN[c]); }
    #[inline(always)]
    const fn level_gain(&mut self, c: usize, v: i32, t: u64, gain: i32) {
        let old = self.ch[c].out;
        if v != old { self.ch[c].out = v; self.emit(if c < 4 { c } else { CARTRIDGE }, gain, v - old, t); }
    }

    const fn volume(&self, c: usize) -> i32 {
        let h = &self.ch[c];
        (if h.vol & 0x10 != 0 { h.vol & 15 } else { h.decay }) as i32
    }
    const fn sweep_target(&self, c: usize) -> i32 {
        let h = &self.ch[c];
        let d = (h.period >> (h.sweep & 7)) as i32;
        // The first pulse subtracts one more (ones' complement).
        h.period as i32 + if h.sweep & 8 != 0 { -d - (c == 0) as i32 } else { d }
    }

    /// A silent channel keeps its timer running: ticks skipped up to `end`.
    const fn skip(&mut self, c: usize, end: u64, every: u64) -> u64 {
        let h = &mut self.ch[c];
        if h.at >= end { return 0; }
        let n = (end - h.at).div_ceil(every);
        h.at += n * every;
        n
    }

    const fn pulse(&mut self, c: usize, end: u64) {
        let h = self.ch[c];
        // The pulses of the MMC5 have no sweep unit to mute them.
        if h.len == 0 || c < 2 && (h.period < 8 || self.sweep_target(c) > 0x7FF) || self.volume(c) == 0 {
            self.level(c, 0, self.now);
            let n = self.skip(c, end, 2 * (h.period as u64 + 1));
            self.ch[c].step = (h.step as u64 + n) as u8 & 7;
            return;
        }
        let (vol, duty) = (self.volume(c), DUTY[(h.vol >> 6) as usize]);
        let (mut at, mut step) = (h.at, h.step);
        self.level(c, vol * (duty >> (7 - step) & 1) as i32, self.now);
        while at < end {
            step = (step + 1) & 7;
            self.level(c, vol * (duty >> (7 - step) & 1) as i32, at);
            at += 2 * (h.period as u64 + 1);
        }
        self.ch[c].at = at;
        self.ch[c].step = step;
    }

    const fn triangle(&mut self, end: u64) {
        let h = self.ch[2];
        // Ultrasonic periods are used as a mute.
        if h.len == 0 || self.linear == 0 || h.period < 2 { self.skip(2, end, h.period as u64 + 1); return; }
        let (mut at, mut step) = (h.at, h.step);
        while at < end {
            step = (step + 1) & 31;
            self.level(2, (if step < 16 { 15 - step } else { step - 16 }) as i32, at);
            at += h.period as u64 + 1;
        }
        self.ch[2].at = at;
        self.ch[2].step = step;
    }

    const fn noise(&mut self, end: u64) {
        let h = self.ch[3];
        let vol = if h.len == 0 { 0 } else { self.volume(3) };
        if vol == 0 { self.level(3, 0, self.now); self.skip(3, end, NOISE[self.pal & 1][(h.period & 15) as usize] as u64); return; }
        let mut at = h.at;
        self.level(3, if self.lfsr & 1 == 0 { vol } else { 0 }, self.now);
        while at < end {
            let tap = if self.noise_short { 6 } else { 1 };
            self.lfsr = self.lfsr >> 1 | ((self.lfsr ^ self.lfsr >> tap) & 1) << 14;
            self.level(3, if self.lfsr & 1 == 0 { vol } else { 0 }, at);
            at += NOISE[self.pal & 1][(h.period & 15) as usize] as u64;
        }
        self.ch[3].at = at;
    }

    /// Konami VRC6: two pulses with 16-step duties, and a sawtooth.
    const fn vrc6(&mut self, c: usize, end: u64) {
        let h = self.ch[c];
        let period = (h.period >> h.sweep) as u64 + 1;
        if !h.on || h.halt { if !h.on { self.level_gain(c, 0, self.now, VRC6_GAIN); } self.skip(c, end, period); return; }
        let (mut at, mut step, mut acc) = (h.at, h.step, h.decay);
        while at < end {
            let v = if c < 6 {
                step = (step + 1) & 15;
                if h.vol & 0x80 != 0 || step <= h.vol >> 4 & 7 { h.vol & 15 } else { 0 }
            } else {
                step = (step + 1) % 14;
                if step == 0 { acc = 0; } else if step & 1 == 0 { acc = acc.wrapping_add(h.vol & 0x3F); }
                acc >> 3
            };
            self.level_gain(c, v as i32, at, VRC6_GAIN);
            at += period;
        }
        self.ch[c].at = at;
        self.ch[c].step = step;
        self.ch[c].decay = acc;
    }

    /// Sunsoft 5B square waves.
    // shortcut: neither noise nor envelopes, which its only game (Gimmick!) does not need.
    const fn sunsoft(&mut self, i: usize, end: u64) {
        let c = 4 + i;
        let h = self.ch[c];
        let period = self.ym[i * 2] as u64 | (self.ym[i * 2 + 1] as u64 & 15) << 8;
        let vol = if self.ym[7] >> i & 1 != 0 { 0 } else { STEPS_5B[(self.ym[8 + i] & 15) as usize] };
        if vol == 0 || period < 2 { self.level_gain(c, 0, self.now, SUNSOFT_GAIN); let n = self.skip(c, end, (period + (period == 0) as u64) * 16); self.ch[c].step = h.step ^ (n & 1) as u8; return; }
        let (mut at, mut step) = (h.at, h.step);
        while at < end {
            step ^= 1;
            self.level_gain(c, if step != 0 { vol } else { 0 }, at, SUNSOFT_GAIN);
            at += period * 16;
        }
        self.ch[c].at = at;
        self.ch[c].step = step;
    }

    /// Namco 163: one channel advances every 15 cycles, in turn.
    const fn namco163(&mut self, end: u64) {
        let extra = (self.namco[0x7F] >> 4 & 7) as i32;
        if self.namco_mute { if self.namco_next < end { self.namco_next = end; } return; }
        while self.namco_next < end {
            let c = self.namco_turn as usize;
            let r = 0x40 + c * 8;
            let m = &self.namco;
            let step = (m[r + 4] as u32 & 3) << 16 | (m[r + 2] as u32) << 8 | m[r] as u32;
            let length = (256 - (m[r + 4] as u32 & 0xFC)) << 16;
            let phase = ((m[r + 5] as u32) << 16 | (m[r + 3] as u32) << 8 | m[r + 1] as u32).wrapping_add(step) % length;
            let at = (phase >> 16) as u8;
            let at = at.wrapping_add(m[r + 6]);
            let sample = m[(at >> 1) as usize] >> ((at & 1) * 4) & 15;
            let out = (sample as i32 - 8) * (m[r + 7] as i32 & 15);
            self.namco[r + 1] = phase as u8;
            self.namco[r + 3] = (phase >> 8) as u8;
            self.namco[r + 5] = (phase >> 16) as u8;
            if out != self.namco_out[c] {
                self.namco_out[c] = out;
                let (mut sum, mut i) = (0, 7);
                while i >= 7 - extra { sum += self.namco_out[i as usize]; i -= 1; }
                sum /= extra + 1;
                let old = self.namco_sum;
                self.namco_sum = sum;
                self.emit(CARTRIDGE, NAMCO_GAIN, sum - old, self.namco_next);
            }
            self.namco_turn = if c as i32 <= 7 - extra { 7 } else { c as u8 - 1 };
            self.namco_next += 15;
        }
    }

    const fn synth(&mut self, end: u64, ym: bool) {
        while self.fm.next < end {
            let (old, v) = (self.fm.sum, self.fm.sample(ym));
            self.fm.sum = v;
            self.emit(CARTRIDGE, FM_GAIN, v - old, self.fm.next);
            self.fm.next += FM_STEP;
        }
    }

    /// The 4-step sequence raises its interrupt on three cycles in a row (steps 3 to 5) and clocks on the middle one.
    const fn clock_sequencer(&mut self) {
        match (self.seq, self.five) {
            (0 | 2, _) => self.clock_units(false),
            (1, _) | (3, true) | (4, false) => self.clock_units(true),
            _ => {}
        }
        self.seq += 1;
        if self.five && self.seq == 4 { self.seq = 0; self.seq_base += SEQ[self.pal & 1][4] + 1; }
        else if self.seq == 6 { self.seq = 0; self.seq_base += SEQ[self.pal & 1][3] + 1; }
    }

    /// Envelopes and linear counter; with `half`, lengths and sweeps too.
    const fn clock_units(&mut self, half: bool) {
        let mut c = 0;
        while c < 6 {
            let target = if c < 2 { self.sweep_target(c) } else { 0 };
            let h = &mut self.ch[c];
            if h.start { h.start = false; h.decay = 15; h.div = h.vol & 15; }
            else if h.div > 0 { h.div -= 1; }
            else {
                h.div = h.vol & 15;
                if h.decay > 0 { h.decay -= 1; } else if h.halt { h.decay = 15; }
            }
            // The MMC5 clocks its lengths twice as often.
            if half || c >= 4 {
                if h.len > 0 && !h.halt { h.len -= 1; }
                if c < 2 {
                    if h.sweep_div == 0 && h.sweep & 0x80 != 0 && h.sweep & 7 != 0 && h.period >= 8 && target <= 0x7FF && target >= 0 { h.period = target as u16; }
                    if h.sweep_div == 0 || h.sweep_reload { h.sweep_div = h.sweep >> 4 & 7; h.sweep_reload = false; }
                    else { h.sweep_div -= 1; }
                }
            }
            c += 1;
        }
        if self.linear_reload { self.linear = self.linear_set & 0x7F; } else if self.linear > 0 { self.linear -= 1; }
        if self.linear_set & 0x80 == 0 { self.linear_reload = false; }
    }

    /// Turns the finished samples of a frame into PCM, through a 30 Hz high-pass.
    const fn mix(&mut self, pcm: &mut [i16; 1024]) -> usize {
        let total = (self.now * STEP[self.pal] >> 24) - self.first;
        let n = if total > 1022 { 1022 } else { total as usize };
        if self.stage.on { self.stage.mix(n); }
        let mut i = 0;
        while i < n {
            self.acc += self.delta[i];
            self.delta[i] = 0;
            let v = self.acc - self.low;
            self.low += v >> 8;
            let s = v >> 8;
            pcm[i] = if s > 32767 { 32767 } else if s < -32768 { -32768 } else { s as i16 };
            i += 1;
        }
        self.delta[0] = self.delta[n];
        self.delta[1] = self.delta[n + 1];
        if n > 1 { self.delta[n] = 0; self.delta[n + 1] = 0; }
        self.first += total;
        n
    }
}

impl Nes {
    /// Clock of the sound: it stops during the lines added to each picture.
    pub(crate) const fn heard(&self) -> u64 {
        let (begin, long) = self.hold;
        let t = if self.cyc < begin { self.cyc } else if self.cyc < begin + long { begin } else { self.cyc - long };
        t - self.unheard
    }

    /// Clock of the next audio interrupt; always later than what `apu_run` has done.
    pub(crate) const fn apu_irq_at(&self) -> u64 {
        let a = &self.apu;
        let frame = if a.five || a.inhibit || a.seq > 3 { u64::MAX } else { a.seq_base + SEQ[a.pal & 1][3] - 1 };
        let dmc = if a.dmc_ctrl & 0x80 == 0 || a.dmc_left == 0 { u64::MAX }
            else { a.dmc_at + 1 + (a.dmc_left as u64 * 8 + a.dmc_bits as u64 - 9) * DMC[a.pal & 1][(a.dmc_ctrl & 15) as usize] as u64 };
        let t = if frame < dmc { frame } else { dmc };
        self.when(t)
    }
    /// Clock of the processor for a clock of the sound.
    const fn when(&self, t: u64) -> u64 {
        if t == u64::MAX { return t; }
        let t = t + self.unheard;
        if t < self.hold.0 { t } else { t + self.hold.1 }
    }
    /// Clock of the next sample to read: the processor waits for it.
    pub(crate) const fn dmc_at(&self) -> u64 {
        let a = &self.apu;
        if a.dmc_left == 0 { return u64::MAX; }
        self.when(a.dmc_at + 1 + (a.dmc_bits as u64 - 1) * DMC[a.pal & 1][(a.dmc_ctrl & 15) as usize] as u64)
    }
    /// The first of the two.
    pub(crate) const fn apu_at(&self) -> u64 { let (irq, read) = (self.apu_irq_at(), self.dmc_at()); if read < irq { read } else { irq } }
    const fn pay(&mut self) {
        let owed = self.apu.owed;
        if owed == 0 { return; }
        self.apu.owed = 0;
        // What is said of the instruction that ends now stays true.
        if self.late_at == self.cyc { self.late_at += owed; }
        if self.sei_at == self.cyc { self.sei_at += owed; }
        self.cyc += owed;
    }

    /// Samples still to be read must come from the bank in place so far.
    pub(crate) const fn dmc_before_switch(&mut self) { if self.apu.dmc_left > 0 { self.apu_run(); } }

    pub(crate) const fn apu_run(&mut self) {
        let to = self.heard();
        while self.apu.now < to {
            let seq = self.apu.seq_time();
            let end = if seq < to { seq } else { to };
            self.apu.pulse(0, end);
            self.apu.pulse(1, end);
            self.apu.triangle(end);
            self.apu.noise(end);
            match self.mapper {
                5 => { self.apu.pulse(4, end); self.apu.pulse(5, end); }
                19 => self.apu.namco163(end),
                24 | 26 => { self.apu.vrc6(4, end); self.apu.vrc6(5, end); self.apu.vrc6(6, end); }
                85 | 515 => self.apu.synth(end, self.mapper == 515),
                69 => { self.apu.sunsoft(0, end); self.apu.sunsoft(1, end); self.apu.sunsoft(2, end); }
                _ => {}
            }
            self.dmc(end);
            self.apu.now = end;
            if end == seq {
                if self.apu.seq >= 3 && !self.apu.five && !self.apu.inhibit { self.irq |= FRAME_IRQ; }
                self.apu.clock_sequencer();
            }
        }
        self.pay();
    }

    // shortcut: always four cycles; the console takes two or three when it falls on some writes and copies.
    const fn dmc_fetch(&mut self) {
        if self.apu.dmc_buf.is_some() || self.apu.dmc_left == 0 { return; }
        self.apu.dmc_buf = Some(self.rd(self.apu.dmc_ptr));
        self.apu.dmc_ptr = self.apu.dmc_ptr.wrapping_add(1) | 0x8000;
        self.apu.dmc_left -= 1;
        self.apu.owed += 4;
        if self.apu.dmc_left == 0 {
            if self.apu.dmc_ctrl & 0x40 != 0 { self.dmc_start(); }
            else if self.apu.dmc_ctrl & 0x80 != 0 { self.irq |= DMC_IRQ; }
        }
    }
    const fn dmc_start(&mut self) {
        self.apu.dmc_ptr = 0xC000 | (self.apu.dmc_addr as u16) << 6;
        self.apu.dmc_left = (self.apu.dmc_len as u16) << 4 | 1;
    }
    const fn dmc_level(&mut self, v: u8, t: u64) {
        self.apu.dmc_level = v;
        let old = self.apu.dmc_out;
        self.apu.dmc_out = v as i32;
        self.apu.emit(4, DMC_GAIN, v as i32 - old, t);
    }
    const fn dmc(&mut self, end: u64) {
        let rate = DMC[self.apu.pal & 1][(self.apu.dmc_ctrl & 15) as usize] as u64;
        while self.apu.dmc_at < end {
            if self.apu.dmc_quiet && self.apu.dmc_buf.is_none() && self.apu.dmc_left == 0 {
                // Idle: skip whole bits at once, keeping the phase.
                let k = (end - self.apu.dmc_at).div_ceil(rate);
                self.apu.dmc_at += k * rate;
                self.apu.dmc_bits = ((self.apu.dmc_bits as u64 + 7 + 7 * (k & 7)) & 7) as u8 + 1;
                return;
            }
            if !self.apu.dmc_quiet {
                let l = self.apu.dmc_level;
                let v = if self.apu.dmc_shift & 1 != 0 { if l <= 125 { l + 2 } else { l } } else if l >= 2 { l - 2 } else { l };
                self.dmc_level(v, self.apu.dmc_at);
            }
            self.apu.dmc_shift >>= 1;
            self.apu.dmc_bits -= 1;
            if self.apu.dmc_bits == 0 {
                self.apu.dmc_bits = 8;
                match self.apu.dmc_buf {
                    Some(b) => { self.apu.dmc_shift = b; self.apu.dmc_quiet = false; self.apu.dmc_buf = None; self.dmc_fetch(); }
                    None => self.apu.dmc_quiet = true,
                }
            }
            self.apu.dmc_at += rate;
        }
    }

    pub(crate) const fn vrc6_sound(&mut self, c: usize, r: u8, v: u8) {
        self.apu_run();
        if r == 3 {
            if c == 0 {
                let shift = if v & 4 != 0 { 8 } else if v & 2 != 0 { 4 } else { 0 };
                let mut i = 4;
                while i < 7 { self.apu.ch[i].sweep = shift; self.apu.ch[i].halt = v & 1 != 0; i += 1; }
            }
            return;
        }
        let h = &mut self.apu.ch[4 + c];
        match r {
            0 => h.vol = v,
            1 => h.period = h.period & 0xF00 | v as u16,
            _ => {
                h.period = h.period & 0xFF | (v as u16 & 15) << 8;
                h.on = v & 0x80 != 0;
                if !h.on { h.step = 0; h.decay = 0; }
            }
        }
    }
    pub(crate) const fn sunsoft_sound(&mut self, a: u16, v: u8) {
        self.apu_run();
        if a < 0xE000 { self.apu.ym[16] = v; } else if self.apu.ym[16] < 16 { self.apu.ym[self.apu.ym[16] as usize] = v; }
    }
    /// Address of the sound memory, moving on by itself if asked to.
    const fn namco_slot(&mut self) -> usize {
        let at = self.apu.namco_at;
        if at & 0x80 != 0 { self.apu.namco_at = at.wrapping_add(1) | 0x80; }
        (at & 0x7F) as usize
    }
    pub(crate) const fn namco_sound_wr(&mut self, v: u8) { self.apu_run(); let i = self.namco_slot(); self.apu.namco[i] = v; }
    pub(crate) const fn namco_sound_rd(&mut self) -> u8 { self.apu_run(); let i = self.namco_slot(); self.apu.namco[i] }
    // shortcut: samples read by the MMC5 itself are left out, no game is known to use them.
    pub(crate) const fn mmc5_sound(&mut self, a: u16, v: u8) {
        self.apu_run();
        if a == 0x5015 {
            let mut c = 4;
            while c < 6 { self.apu.ch[c].on = v >> (c - 4) & 1 != 0; if !self.apu.ch[c].on { self.apu.ch[c].len = 0; } c += 1; }
        }
        if a == 0x5010 { self.apu.pcm5_reads = v & 1 != 0; }
        // 0 is no sample.
        if a == 0x5011 && v != 0 && !self.apu.pcm5_reads {
            self.apu.emit(CARTRIDGE, DMC_GAIN, v as i32 - self.apu.pcm5 as i32, self.heard());
            self.apu.pcm5 = v;
        }
        if a < 0x5008 && a & 3 != 1 { self.pulse_wr(4 + (a >> 2 & 1) as usize, a & 3, v); }
    }
    pub(crate) const fn mmc5_sound_status(&mut self) -> u8 {
        self.apu_run();
        (self.apu.ch[4].len > 0) as u8 | ((self.apu.ch[5].len > 0) as u8) << 1
    }
    const fn pulse_wr(&mut self, c: usize, r: u16, v: u8) {
        let h = &mut self.apu.ch[c];
        match r {
            0 => { h.vol = v; h.halt = v & 0x20 != 0; }
            2 => h.period = h.period & 0x700 | v as u16,
            _ => {
                h.period = h.period & 0xFF | (v as u16 & 7) << 8;
                h.step = 0;
                if h.on { h.len = LEN[(v >> 3) as usize]; }
                h.start = true;
            }
        }
    }

    pub(crate) const fn apu_status(&mut self) -> u8 {
        self.apu_run();
        let mut s = (self.irq & FRAME_IRQ) << 5 | (self.irq & DMC_IRQ) << 5 | ((self.apu.dmc_left > 0) as u8) << 4;
        let mut c = 0;
        while c < 4 { s |= ((self.apu.ch[c].len > 0) as u8) << c; c += 1; }
        self.irq &= !FRAME_IRQ;
        s
    }

    pub(crate) const fn apu_wr(&mut self, a: u16, v: u8) {
        self.apu_run();
        let c = (a >> 2 & 3) as usize;
        match a {
            0x4000..=0x400F => {
                let h = &mut self.apu.ch[c];
                match (a & 3, c) {
                    (0, 2) => { h.halt = v & 0x80 != 0; self.apu.linear_set = v; }
                    (0, _) => { h.vol = v; h.halt = v & 0x20 != 0; }
                    (1, 0 | 1) => { h.sweep = v; h.sweep_reload = true; }
                    (1, _) => {}
                    (2, 3) => { h.period = v as u16 & 15; self.apu.noise_short = v & 0x80 != 0; }
                    (2, _) => h.period = h.period & 0x700 | v as u16,
                    _ => {
                        if c < 3 { h.period = h.period & 0xFF | (v as u16 & 7) << 8; }
                        if c < 2 { h.step = 0; }
                        if h.on { h.len = LEN[(v >> 3) as usize]; }
                        h.start = true;
                        if c == 2 { self.apu.linear_reload = true; }
                    }
                }
            }
            0x4010 => { self.apu.dmc_ctrl = v; if v & 0x80 == 0 { self.irq &= !DMC_IRQ; } }
            0x4011 => self.dmc_level(v & 0x7F, self.heard()),
            0x4012 => self.apu.dmc_addr = v,
            0x4013 => self.apu.dmc_len = v,
            0x4015 => {
                let mut c = 0;
                while c < 4 {
                    self.apu.ch[c].on = v >> c & 1 != 0;
                    if !self.apu.ch[c].on { self.apu.ch[c].len = 0; }
                    c += 1;
                }
                self.irq &= !DMC_IRQ;
                if v & 0x10 == 0 { self.apu.dmc_left = 0; }
                else if self.apu.dmc_left == 0 { self.dmc_start(); self.dmc_fetch(); }
            }
            0x4017 => {
                self.apu.five = v & 0x80 != 0;
                self.apu.inhibit = v & 0x40 != 0;
                if self.apu.inhibit { self.irq &= !FRAME_IRQ; }
                self.apu.seq = 0;
                let now = self.heard();
                self.apu.seq_base = now + 3 + (now & 1);
                if self.apu.five { self.apu.clock_units(true); }
            }
            _ => {}
        }
        self.pay();
        self.set_next();
    }

    /// Timings of the console sold there: 1 = Europe, 3 = Dendy; to be called before the first instruction.
    pub(crate) const fn region(&mut self, r: u8) {
        self.pal50 = r & 1 != 0;
        self.dendy = r == 3;
        self.apu.pal = match r { 1 => 1, 3 => 2, _ => 0 };
        self.set_next();
    }

    pub(crate) const fn mix(&mut self) {
        self.apu_run();
        self.pcm_len = self.apu.mix(&mut self.pcm);
    }
}
