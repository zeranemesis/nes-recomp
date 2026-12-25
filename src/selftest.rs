//! Compile-time tests: `cargo check` fails if one of them does, and no program has to run.
#![allow(long_running_const_eval)]
use crate::{Nes, M, W};

const fn rom(code: &[u8]) -> [u8; 0x4000] {
    let mut p = [0u8; 0x4000];
    let mut i = 0;
    while i < code.len() { p[i] = code[i]; i += 1; }
    p[0x3FFD] = 0x80; // reset vector = $8000
    p
}

const fn run(n: &mut Nes, mut steps: u32) { while steps > 0 { n.step(); steps -= 1; } }

// Arithmetic, flags, stack, indirect addressing, loop and page-cross timing.
const _: () = {
    static P: [u8; 0x4000] = rom(&[
        0xA9, 0x50, 0x18, 0x69, 0x50, // LDA #$50; CLC; ADC #$50 -> $A0, V=1 N=1 C=0
        0x08,                         // PHP
        0x38, 0xE9, 0xA1,             // SEC; SBC #$A1 -> $FF, C=0
        0x85, 0x10,                   // STA $10
        0xA2, 0x03, 0xCA, 0xD0, 0xFD, // LDX #3; DEX; BNE -3
        0x20, 0x20, 0x80,             // JSR $8020
        0x4C, 0x13, 0x80,             // JMP self
        0, 0, 0, 0, 0, 0, 0, 0, 0, 0,
        0xA9, 0x02, 0x85, 0x21, 0xA9, 0xFF, 0x85, 0x20, // $20 -> $02FF
        0xA0, 0x01, 0x91, 0x20, 0xB1, 0x20, 0x60,       // LDY #1; STA/LDA ($20),Y; RTS
    ]);
    let mut n = Nes::new(&P, &[], 0, 1);
    assert!(n.pc == 0x8000);
    run(&mut n, 4);
    assert!(n.a == 0xA0 && n.ram[0x1FD] == 0xF4);
    run(&mut n, 3);
    assert!(n.ram[0x10] == 0xFF && n.flags() & 1 == 0);
    let c = n.cyc;
    run(&mut n, 7);
    assert!(n.x == 0 && n.cyc - c == 2 + 3 * 2 + 3 + 3 + 2);
    run(&mut n, 1);
    assert!(n.pc == 0x8020);
    run(&mut n, 6);
    let c = n.cyc;
    run(&mut n, 1);
    assert!(n.a == 0xFF && n.ram[0x300] == 0xFF && n.cyc - c == 6);
    run(&mut n, 1);
    assert!(n.pc == 0x8013);
    run(&mut n, 1);
    assert!(n.pc == 0x8013 && n.cyc < n.next && n.next - n.cyc <= 3); // idle loop skipped up to the next event
    let at = n.cyc;
    n.next += 1000;
    n.nmi = true;
    n.idle(3);
    assert!(n.cyc == at); // but not past an interrupt that waits
};

// An instruction read from memory and the same given leave the same state.
const _: () = {
    static P: [u8; 0x4000] = rom(&[0xA9, 0x81, 0x4A, 0x6A, 0x8D, 0x34, 0x02]);
    let (mut a, mut b) = (Nes::new(&P, &[], 0, 1), Nes::new(&P, &[], 0, 1));
    run(&mut a, 4);
    b.exec(0xA9, 0x8002, 0x81);
    b.exec(0x4A, 0x8003, 0);
    b.exec(0x6A, 0x8004, 0);
    b.exec(0x8D, 0x8007, 0x234);
    assert!(a.a == 0xA0 && a.a == b.a && a.cyc == b.cyc);
    assert!(a.flags() == b.flags() && b.ram[0x234] == 0xA0);
    // Overflow with a carry into bit 7 only.
    b.exec(0xA9, 0, 0x7F);
    b.exec(0x18, 0, 0);
    b.exec(0x69, 0, 1);
    assert!(b.a == 0x80 && b.flags() & 0xC1 == 0xC0);
};

const fn ppu(n: &mut Nes, a: u16, v: u8) {
    n.ppu_wr(6, (a >> 8) as u8);
    n.ppu_wr(6, a as u8);
    n.ppu_wr(7, v);
}
const fn scroll(n: &mut Nes, x: u16) {
    n.ppu_wr(0, (x >> 8 & 1) as u8);
    n.ppu_wr(5, x as u8);
    n.ppu_wr(5, 0);
}
const fn frame(n: &mut Nes) {
    let f = n.frame;
    while n.frame == f { n.cyc = n.next; n.sync(); }
}

/// Fills columns 33 and 60 (right margin, stale area) of an otherwise empty two-screen map.
const fn scene(flags: u16) -> Nes {
    static P: [u8; 0x4000] = rom(&[]);
    let mut n = Nes::new(&P, &[], 0, flags);
    let mut i = 0;
    while i < 8 { ppu(&mut n, 0x10 + i, 0xFF); i += 1; }
    ppu(&mut n, 0x3F00, 0x21);
    ppu(&mut n, 0x3F01, 0x16);
    ppu(&mut n, 0x2401, 1);
    ppu(&mut n, 0x241C, 1);
    n
}

// 16:9: preloaded scenery shows on the right, stale tiles never show on the left.
const _: () = {
    let mut n = scene(1);
    n.ppu_wr(1, 0x0A);
    scroll(&mut n, 0);
    frame(&mut n);
    frame(&mut n);
    let col33 = M + 33 * 8;
    assert!(n.fb[col33] == 0x21); // nothing before the game has scrolled
    scroll(&mut n, 1);
    frame(&mut n);
    scroll(&mut n, 2);
    frame(&mut n);
    assert!(n.fb[col33 - 2] == 0x16 && n.fb[col33 - 3] == 0x21 && n.fb[col33 + 6] == 0x21);
    let col60 = M - 4 * 8 - 2; // column 60 wraps to -4 on the left
    assert!(n.fb[col60] == 0x21 && n.fb[W - 1] == 0x21);
    // Scene cut: margins go back to plain.
    scroll(&mut n, 200);
    frame(&mut n);
    frame(&mut n);
    assert!(!n.old[0].scrolled);
};

// Fixed screen: a side that repeats goes on into the margin, the other one stays plain.
const _: () = {
    let mut n = scene(1);
    let mut i = 1;
    while i < 5 { ppu(&mut n, 0x2400 + i, 1); i += 1; }
    n.ppu_wr(1, 0x08);
    scroll(&mut n, 0);
    n.ppu_wr(0, 1);
    frame(&mut n);
    frame(&mut n);
    assert!(n.fb[0] == 0x16 && n.fb[M] == 0x16 && n.fb[M + 39] == 0x16 && n.fb[M + 40] == 0x21);
    assert!(n.fb[M + 28 * 8] == 0x16 && n.fb[M + 256] == 0x21 && n.fb[W - 1] == 0x21);
};

// A level loaded with the picture off has its right margin ready as soon as it scrolls.
const _: () = {
    let mut n = scene(1);
    n.ppu_wr(1, 0x0A);
    scroll(&mut n, 100);
    frame(&mut n);
    frame(&mut n);
    n.ppu_wr(1, 0);
    frame(&mut n);
    ppu(&mut n, 0x2402, 1);
    scroll(&mut n, 0);
    n.ppu_wr(1, 0x0A);
    frame(&mut n);
    scroll(&mut n, 1);
    frame(&mut n);
    assert!(n.fb[M + 34 * 8 - 1] == 0x16);  // new tile
    assert!(n.fb[M + 33 * 8 - 1] == 0x21);  // tile left over from the previous scene
};

// Ten sprites on a line are all drawn; eight stacked ones still mask the ninth.
const _: () = {
    let mut n = scene(1);
    ppu(&mut n, 0x3F11, 0x2A);
    n.oam = [0xFF; 256];
    let mut i = 0;
    while i < 10 { n.oam[i * 4] = 19; n.oam[i * 4 + 1] = 1; n.oam[i * 4 + 2] = 0; n.oam[i * 4 + 3] = 16 * i as u8; i += 1; }
    n.ppu_wr(1, 0x1E);
    frame(&mut n);
    assert!(n.fb[20 * W + M + 144] == 0x2A);
    i = 0;
    while i < 8 { n.oam[i * 4 + 3] = 0; i += 1; }
    frame(&mut n);
    assert!(n.fb[20 * W + M] == 0x2A && n.fb[20 * W + M + 144] == 0x21);
};

// A fixed status bar and two layers at different speeds each keep their own margins.
const _: () = {
    let mut n = scene(1);
    // Tile column 33 on every layer: row 0 (status), row 10 (far), row 20 (near).
    ppu(&mut n, 0x2541, 1);
    ppu(&mut n, 0x2681, 1);
    n.ppu_wr(6, 0x20);
    n.ppu_wr(6, 0);
    n.ppu_wr(1, 0x0A);
    let mut f = 0;
    while f < 12 {
        scroll(&mut n, 0);
        let seen = n.frame;
        while n.frame == seen {
            if n.ev == 40 { scroll(&mut n, 500 + f); }
            if n.ev == 120 { scroll(&mut n, (500 + 4 * f) & 511); }
            n.cyc = n.next;
            n.sync();
        }
        f += 1;
    }
    // Last frame: far layer at 511, near layer wrapped to 32 while the status bar stayed at 0.
    assert!(n.old_n == 3 && !n.old[0].scrolled && n.old[1].scrolled && n.old[2].scrolled);
    assert!(n.old[2].sx == 32 && n.old[1].sx == 511);
    // Cameras kept counting past the wrap instead of jumping onto the status bar's.
    assert!(n.old[1].world == 511 && n.old[2].world == 544);
    assert!(n.fb[M + 33 * 8] == 0x21);                     // status bar: plain margin
    assert!(n.fb[165 * W + M + 33 * 8 - 32] == 0x16);      // near layer: tile now on screen
};

// Single-width maps must not repeat the picture in the margins.
const _: () = {
    let mut n = scene(0);
    n.ppu_wr(1, 0x0A);
    scroll(&mut n, 1);
    frame(&mut n);
    scroll(&mut n, 2);
    frame(&mut n);
    assert!(n.old[0].scrolled && n.fb[M + 8 - 2] == 0x16 && n.fb[M + 33 * 8 - 2] == 0x21);
};

// NMI delivery, sprite-0 hit and bank switching.
const _: () = {
    let mut n = scene(1);
    ppu(&mut n, 0x2021, 1);
    n.oam[1] = 1; n.oam[3] = 8; n.oam[0] = 7;
    n.ppu_wr(1, 0x1E);
    scroll(&mut n, 0);
    frame(&mut n);
    n.ppu_wr(0, 0x80);
    assert!(n.nmi);
    n.service();
    assert!(n.nmi && !n.go()); // one more instruction first
    n.cyc += 2;
    n.service();
    assert!(!n.nmi && n.pc == 0 && n.sp == 0xFA);
    // CLI, then RTI: a pending interrupt waits, and finds them forbidden again.
    n.i = 1; n.irq = 2; n.pc = 0; n.sp = 0xFA;
    n.ram[0] = 0x58; n.ram[1] = 0x40; n.ram[0x1FB] = 4;
    n.step(); n.service(); n.step(); n.service();
    assert!(n.sp == 0xFD && n.i == 1);
    n.i = 0; n.service();
    assert!(n.sp == 0xFA);
    // CLI, then SEI: taken once all the same.
    n.i = 1; n.pc = 0; n.sp = 0xFD; n.ram[1] = 0x78;
    n.step(); n.service(); n.step(); n.service();
    assert!(n.sp == 0xFA && n.i == 1);
    n.cyc += 2; n.service();
    assert!(n.sp == 0xFA);
    n.irq = 0;
    while n.ev != 8 { n.cyc = n.next; n.sync(); }
    // The hit is on line 8, pixel 8: seen at once by a poll, not at the end of the line.
    let line = n.frame_start + 8 * 341;
    n.cyc = line / 3 + 1;
    assert!(n.ppu_rd(2) & 0x40 == 0);
    n.cyc = (line + 10).div_ceil(3);
    assert!(n.ppu_rd(2) & 0x40 != 0 && n.ev == 8);
};
const _: () = {
    static P: [u8; 0x20000] = { let mut p = [0; 0x20000]; let mut i = 0; while i < 16 { p[i * 0x2000] = i as u8; i += 1; } p };
    let mut n = Nes::new(&P, &[], 4, 0);
    assert!(n.rd(0xE000) == 15 && n.rd(0xC000) == 14);
    n.wr(0x8000, 6); n.wr(0x8001, 5);
    assert!(n.rd(0x8000) == 5);
    n.wr(0x8000, 0x46);
    assert!(n.rd(0x8000) == 14 && n.rd(0xC000) == 5);
    let mut n = Nes::new(&P, &[], 1, 0);
    assert!(n.rd(0xC000) == 14);
    let mut i = 0;
    while i < 5 { n.cyc += 4; n.wr(0xE000, 3 >> i); i += 1; }
    assert!(n.rd(0x8000) == 6 && n.rd(0xC000) == 14);
};

// Sound: a 440 Hz pulse crosses zero about 880 times a second, and a stopped one is silent.
const _: () = {
    let mut n = scene(1);
    n.wr(0x4017, 0x40);
    n.wr(0x4015, 1);
    n.wr(0x4000, 0xBF);
    n.wr(0x4002, 0xFD);
    n.wr(0x4003, 0);
    let (mut f, mut total, mut turns, mut up) = (0, 0, 0, false);
    while f < 6 {
        frame(&mut n);
        n.mix();
        let mut i = 0;
        while i < n.pcm_len {
            if (n.pcm[i] > 0) != up { up = !up; if f > 0 { turns += 1; } }
            i += 1;
        }
        if f > 0 { total += n.pcm_len; }
        f += 1;
    }
    assert!(total > 3985 && total < 4000);  // 5 frames at 48 kHz
    assert!(turns > 70 && turns < 76);      // 5 frames of 880 half periods per second
    n.wr(0x4015, 0);
    assert!(n.apu_status() & 1 == 0);
};

// Scenery already shown stays in the margin after a single-width map has been redrawn for what comes next.
const _: () = {
    let mut n = scene(0);
    n.ppu_wr(1, 0x0A);
    let mut x = 0;
    while x <= 40 { scroll(&mut n, x); frame(&mut n); x += 8; }
    ppu(&mut n, 0x2001, 0);
    scroll(&mut n, 40);
    n.ppu_wr(1, 0x0A);
    frame(&mut n);
    assert!(n.fb[M + 8 - 40] == 0x16);        // tile 1, remembered on the left
    assert!(n.fb[M + 33 * 8 - 40] == 0x21);   // same cell of the map, now showing tile 33
};

// European timing: 312 lines at 3.2 dots per cycle.
const _: () = {
    let mut n = scene(1);
    n.region(1);
    frame(&mut n);
    let c = n.cyc;
    frame(&mut n);
    assert!(n.cyc - c >= 33247 && n.cyc - c <= 33248);
};

// Bank switching of the less common boards: byte 0 of each 8K PRG bank and of each 1K CHR bank holds its number.
const _: () = {
    static P: [u8; 0x20000] = { let mut p = [0; 0x20000]; let mut i = 0; while i < 16 { p[i * 0x2000] = i as u8; i += 1; } p };
    static C: [u8; 0x20000] = { let mut c = [0; 0x20000]; let mut i = 0; while i < 128 { c[i * 0x400] = i as u8; i += 1; } c };
    // MMC2: three fixed banks, pattern bank chosen by the tile drawn.
    let mut n = Nes::new(&P, &C, 9, 0);
    n.wr(0xA000, 3); n.wr(0xB000, 4); n.wr(0xC000, 5);
    assert!(n.rd(0x8000) == 3 && n.rd(0xA000) == 13 && n.rd(0xE000) == 15);
    assert!(n.chr_rd(0) == 16);
    n.mmc2_latch(0xFE8);
    assert!(n.chr_rd(0) == 20);
    n.mmc2_latch(0xFD8);
    assert!(n.chr_rd(0) == 16);
    // MMC5: 8K banks, fill mode, multiplier.
    let mut n = Nes::new(&P, &C, 5, 0);
    assert!(n.rd(0xE000) == 15);
    n.wr(0x5114, 0x82); n.wr(0x5101, 3); n.wr(0x5121, 9); n.wr(0x5128, 7);
    assert!(n.rd(0x8000) == 2 && n.chr_rd(0x400) == 9 && n.chr[n.chr_b[4]] == 7);
    n.wr(0x5205, 200); n.wr(0x5206, 100);
    assert!(n.rd(0x5205) as u16 | (n.rd(0x5206) as u16) << 8 == 20000);
    n.wr(0x5105, 0xFF); n.wr(0x5106, 0x42);
    assert!(n.vram[n.nt_index(0x2C05)] == 0x42);
    // VRC4 (mapper 23): swapped fixed bank, nibble-wide CHR registers.
    let mut n = Nes::new(&P, &C, 23, 0);
    n.wr(0x8000, 6); n.wr(0xB000, 5); n.wr(0xB001, 2);
    assert!(n.rd(0x8000) == 6 && n.rd(0xC000) == 14 && n.chr_rd(0) == 0x25);
    n.wr(0x9002, 2);
    assert!(n.rd(0x8000) == 14 && n.rd(0xC000) == 6);
    // Its timer in cycle mode fires after 256 - latch cycles, again and again.
    n.wr(0xF000, 0); n.wr(0xF001, 0xF); n.wr(0xF002, 7);
    let c = n.cyc;
    n.cyc = c + 15; n.sync();
    assert!(n.irq & 8 == 0);
    n.cyc = c + 16; n.sync();
    assert!(n.irq & 8 != 0);
    n.wr(0xF003, 0);
    assert!(n.irq & 8 == 0);
    n.cyc = c + 32; n.sync();
    assert!(n.irq & 8 != 0);
    // FME-7: 16-bit counter.
    let mut n = Nes::new(&P, &C, 69, 0);
    n.wr(0x8000, 10); n.wr(0xA000, 5);
    assert!(n.rd(0xA000) == 5 && n.rd(0xE000) == 15);
    n.wr(0x8000, 14); n.wr(0xA000, 9); n.wr(0x8000, 15); n.wr(0xA000, 0); n.wr(0x8000, 13); n.wr(0xA000, 0x81);
    let c = n.cyc;
    n.cyc = c + 9; n.sync();
    assert!(n.irq & 8 == 0);
    n.cyc = c + 10; n.sync();
    assert!(n.irq & 8 != 0);
    // Mapper 180: the first half is the fixed one.
    let mut n = Nes::new(&P, &C, 180, 0);
    n.wr(0x8000, 3);
    assert!(n.rd(0x8000) == 0 && n.rd(0xC000) == 6);
    // Mapper 87 listens below $8000.
    let mut n = Nes::new(&P, &C, 87, 0);
    n.wr(0x6000, 1);
    assert!(n.chr_rd(0) == 16);
};

// A tile rewritten in the middle of its row shows on the lines below.
const _: () = {
    let mut n = scene(0);
    n.ppu_wr(1, 0x0A);
    frame(&mut n);
    while n.ev != 4 { n.cyc = n.next; n.sync(); }
    assert!(!n.cells_stale);
    ppu(&mut n, 0x2000, 9);
    assert!(n.cells_stale);
};

// The sprite address stays while the screen is off, and drawing a line brings it back to 0.
const _: () = {
    const P: [u8; 0x4000] = [0; 0x4000];
    let mut n = Nes::new(&P, &[], 0, 0);
    n.wr(0x2003, 4);
    while n.ev != 4 { n.cyc = n.next; n.sync(); }
    assert!(n.oam_addr == 4);
    n.wr(0x2001, 0x18);
    while n.ev != 6 { n.cyc = n.next; n.sync(); }
    assert!(n.oam_addr == 0);
};

// A cartridge without RAM: reading there gives back the high byte of the address, until the game writes.
const _: () = {
    const P: [u8; 0x4000] = [0; 0x4000];
    let mut n = Nes::new(&P, &[], 4, 0);
    n.wr(0x7D7D, 5);
    assert!(n.rd(0x7D7D) == 5);
    (n.ram_len, n.wmap) = (0, crate::WRAM);
    assert!(n.rd(0x7D7D) == 0x7D);
    n.wr(0x7D7D, 6); // the file was wrong
    assert!(n.rd(0x7D7D) == 6);
};

// The interrupt of the sound is seen at its clock, even between two far events of the picture.
const _: () = {
    const P: [u8; 0x4000] = [0; 0x4000];
    let mut n = Nes::new(&P, &[], 0, 0);
    n.wr(0x4017, 0);
    let at = n.apu_irq_at();
    while n.irq == 0 { n.cyc = n.next; n.sync(); }
    assert!(n.cyc == at);
    n.wr(0x4017, 0x40);
    n.wr(0x4010, 0x8F);
    n.wr(0x4013, 1);
    n.wr(0x4015, 0x10);
    assert!(n.irq == 0);
    let begin = n.cyc;
    while n.irq == 0 { n.cyc = n.next; n.sync(); }
    let long = n.cyc - begin; // 17 bytes, less the first one or two, at 54 clocks per bit
    assert!(long > 15 * 8 * 54 && long <= 17 * 8 * 54);
};

// Pads and other devices, read the way games do.
const _: () = {
    const P: [u8; 0x4000] = [0; 0x4000];
    const fn read(n: &mut Nes, port: u16, times: u32) -> u32 {
        let (mut v, mut i) = (0, 0);
        n.wr(0x4016, 1);
        n.wr(0x4016, 0);
        while i < times { v |= (n.rd(port) as u32 & 1) << i; i += 1; }
        v
    }
    let mut n = Nes::new(&P, &[], 0, 0);
    n.pad = [0x81, 0x42, 0x24, 0x18];
    assert!(read(&mut n, 0x4016, 10) == 0x381); // two plain pads: ones afterwards
    n.device = 2;
    assert!(read(&mut n, 0x4016, 24) == 0x08_24_81);
    assert!(read(&mut n, 0x4017, 24) == 0x04_18_42);
    // Family BASIC: the second key of the first row, RETURN, then nothing on the second row.
    n.device = 0x23;
    n.keys = 2;
    n.wr(0x4016, 5);
    n.wr(0x4016, 4);
    assert!(n.rd(0x4017) & 0x1E == 0x1A);
    n.wr(0x4016, 6);
    n.wr(0x4016, 4);
    assert!(n.rd(0x4017) & 0x1E == 0x1E);
    // Mat: third contact of the first row, on its front then on its back.
    n.device = 0x0D;
    n.keys = 4;
    n.wr(0x4016, 3);
    assert!(n.rd(0x4017) & 0x1E == 0x1A);
    n.device = 0x0E;
    assert!(n.rd(0x4017) & 0x1E == 0x16);
};

// A pure tone: the carrier alone, at 440 Hz, comes back 22 times in a twentieth of a second and reaches full scale.
const _: () = {
    let mut f = crate::fm::Fm::NEW;
    // Instrument 0 with a silent modulator, instant attack, no decay.
    let set = [(1, 0x21), (2, 0x3F), (4, 0xF0), (5, 0xF0), (6, 0x0F), (7, 0x0F), (0x30, 0), (0x10, 34), (0x20, 0x10 | 4 << 1 | 1)];
    let mut i = 0;
    while i < set.len() { f.at = set[i].0; f.write(set[i].1); i += 1; }
    let (mut last, mut turns, mut top, mut i) = (0, 0, 0, 0);
    while i < 2486 + 500 {
        let v = f.sample(false);
        if i >= 500 { if last < 0 && v >= 0 { turns += 1; } if v > top { top = v; } }
        last = v;
        i += 1;
    }
    assert!(turns >= 21 && turns <= 23 && top > 1900 && top < 2100);
};
