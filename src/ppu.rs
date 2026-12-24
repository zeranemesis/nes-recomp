use crate::{pack::{Line, Sprite}, Band, Nes, BANDS, M, W, CHR_RAM};

pub(crate) const NO_HIT: u64 = u64::MAX / 2;


/// Room for tiles that overlap the edges of a line.
const PAD: usize = 8;
type Row = [u8; W + 2 * PAD];
const ONES: u64 = 0x0101_0101_0101_0101;
/// Spreads the bits of a pattern byte into the masks of eight pixels, leftmost first.
static SPREAD: [u64; 256] = {
    let mut t = [0; 256];
    let mut i = 0;
    while i < 2048 { t[i / 8] |= ((i / 8 >> (7 - i % 8) & 1) as u64 * 0xFF) << (i % 8 * 8); i += 1; }
    t
};
#[inline(always)]
const fn get(row: &Row, i: usize) -> u64 { match row.split_at(i).1.first_chunk::<8>() { Some(p) => u64::from_le_bytes(*p), None => 0 } }
#[inline(always)]
const fn put(row: &mut Row, i: usize, v: u64) {
    if let Some(p) = row.split_at_mut(i).1.first_chunk_mut::<8>() { *p = v.to_le_bytes(); }
}

/// Dot of each PPU event: 240 visible lines, vblank, flag clear, pre-render line.
/// Lines are drawn at dot 257, in one piece unless the game changed something on the way: see `cut`.
// shortcut: pattern banks switched in mid-line, and the emphasis of colours, still apply to the whole line.
const NOTHING: u16 = u16::MAX;
/// Set in cells the console still holds.
const LIVE: u16 = 0x1000;

impl Nes {
    const fn lines(&self) -> u64 { if self.pal50 { 312 } else { 262 } }
    /// 240, the vblank, comes one dot before its flag can be read: the interrupt is that early.
    pub(crate) const fn ev_dot(&self, ev: u16) -> u64 {
        let last = (self.lines() - 1 + self.extra) * 341;
        match ev { 240 => (self.extra + if self.dendy { 291 } else { 241 }) * 341, 241 => last + 1, 242 => last + 257, l => l as u64 * 341 + 257 }
    }
    /// First CPU clock at or after a dot: 3 dots per cycle, 3.2 on European consoles.
    pub(crate) const fn clock_at(&self, dot: u64) -> u64 { if self.pal50 && !self.dendy { (dot * 5).div_ceil(16) } else { dot.div_ceil(3) } }
    const fn dot(&self) -> u64 { if self.pal50 && !self.dendy { self.cyc * 16 / 5 } else { self.cyc * 3 } }
}

/// Shortest signed distance between two scroll positions on the 512-pixel ring.
const fn ring(to: i32, from: i32) -> i32 { ((to - from + 256) & 511) - 256 }

impl Nes {
    pub(crate) const fn sync(&mut self) {
        while self.cyc >= self.next {
            // Not compared to `cyc`, which depends on how far the current block ran.
            if self.apu_at() <= self.next { self.apu_run(); }
            if self.timer_at <= self.next {
                if !matches!(self.mapper, 64 | 158) || self.irq_en { self.irq |= 8; }
                self.timer_at = if self.timer_every > 0 { self.timer_at + self.timer_every } else { u64::MAX };
            }
            if self.ev_at > self.next { self.set_next(); continue; }
            let on = self.mask & 0x18 != 0;
            // Drawing brings the sprite address back to 0: the next copy starts at sprite 0.
            if on && !matches!(self.ev, 240 | 241) { self.oam_addr = 0; }
            match self.ev {
                240 => {
                    if self.cur_n > 0 {
                        self.old = self.cur;
                        self.old_n = self.cur_n;
                        self.cur_n = 0;
                        // A margin made of odd rows looks worse than a plain one.
                        self.open = [self.uneven[0].count_ones() <= 3, self.uneven[1].count_ones() <= 3];
                        self.uneven = [0; 2];
                    }
                    self.frame += 1;
                    self.halt[0] = true;
                    self.status |= 0x80;
                    if self.ctrl & 0x80 != 0 {
                        self.nmi = true;
                        // Too late for the instruction that ends right now.
                        if self.cyc == self.ev_at { self.late_at = self.cyc; }
                    }
                }
                241 => { self.status = 0; self.m5_status = 0; if on { self.mapper_start(); } }
                242 => if on { self.va = self.ta; self.line_fx = self.fx; self.mapper_line(); },
                y => {
                    self.draw(y as usize);
                    (self.kept_to, self.turn) = (0, 0);
                    if self.hit_x != NO_HIT { self.status |= 0x40; }
                    if on { self.next_line(); self.mapper_line(); self.mmc5_line(y as u8); }
                }
            }
            self.ev += 1;
            if self.ev == 243 {
                self.ev = 0;
                self.frame_start += 341 * (self.lines() + self.extra);
                self.unheard += self.hold.1;
                self.extra = self.boost;
                let begin = self.clock_at(self.frame_start + 240 * 341);
                self.hold = (begin, self.clock_at(self.frame_start + (240 + self.extra) * 341) - begin);
            }
            self.set_next();
        }
    }

    const fn next_line(&mut self) {
        if self.va & 0x7000 != 0x7000 { self.va += 0x1000; }
        else {
            self.va &= 0x0FFF;
            match self.va >> 5 & 31 {
                29 => self.va = (self.va & !0x3E0) ^ 0x800,
                31 => self.va &= !0x3E0,
                _ => self.va += 0x20,
            }
        }
        self.va = self.va & !0x41F | self.ta & 0x41F;
        self.line_fx = self.fx;
    }

    /// Moves the world far away so that old tags stop matching (they could again after 64 scenes).
    const fn new_scene(&mut self) {
        self.epoch = (self.epoch + 8192) & 0x7FFFF;
        self.rows = [(self.epoch >> 3, false); 32];
    }

    /// Finds the band of line `y`, following each band's camera from the previous frame.
    const fn band(&mut self, y: i32, sx: i32, sy: i32) -> Option<Band> {
        if self.cur_n > 0 && self.cur[self.cur_n - 1].sx == sx { return Some(self.cur[self.cur_n - 1]); }
        if self.cur_n == BANDS { return None; }
        // Same band = small move, then closest on screen (a status bar at 0 must not capture the playfield).
        let (mut best, mut gap, mut i) = (BANDS, i32::MAX, 0);
        while i < self.old_n {
            let g = (self.old[i].start - y).abs();
            if ring(sx, self.old[i].sx).abs() <= 16 && g < gap { best = i; gap = g; }
            i += 1;
        }
        let b = if best < BANDS {
            let o = self.old[best];
            let d = ring(sx, o.sx);
            // A vertical jump leads to another place of the memorised map.
            let dy = (sy - o.sy + 720) % 480 - 240;
            let wy = o.wy + if dy.abs() <= 16 { dy } else { dy + 4800 };
            Band { start: y, sx, sy, wy, world: o.world + d, scrolled: o.scrolled || d != 0, left: if d == 0 { o.left } else { d < 0 } }
        } else {
            if self.old_n > 0 { self.new_scene(); }
            Band { start: y, sx, sy, wy: sy, world: self.epoch + sx, scrolled: false, left: false }
        };
        self.cur[self.cur_n] = b;
        self.cur_n += 1;
        Some(b)
    }

    /// The game is about to change what the rest of the line looks like: keeps what the beam has already drawn.
    /// `delay`: dots before the change shows. `fetch`: it only shows with the next tile; `moved`: and that one is where the game says.
    #[inline(never)]
    const fn cut(&mut self, delay: u64, fetch: bool, moved: bool) {
        let line = self.frame_start + self.ev as u64 * 341;
        if self.ev >= 240 || self.dot() <= line { return; }
        let dot = self.dot() - line;
        // Two tiles are always read ahead.
        let column = (dot + 2).div_ceil(8) + 2;
        let x = if fetch { column * 8 - self.line_fx as u64 } else { dot + delay };
        // Meant for the whole line, a little late.
        if x <= 8 { return; }
        self.draw(self.ev as usize);
        self.kept.copy_from_slice(self.fb.split_at(self.ev as usize * W).1.split_at(W).0);
        self.kept_hit = if self.hit_x < x { self.hit_x } else { NO_HIT };
        self.kept_to = if x >= 256 { W } else { M + x as usize };
        if moved { self.turn = column as i32 * 8; }
    }

    /// A line, the part already kept included.
    const fn draw(&mut self, y: usize) {
        if self.kept_to == 0 { self.line(y); return; }
        if self.kept_to < W {
            // A texture pack is told of one state for each line: that of the larger part.
            let (lines, uneven) = (self.lines, self.uneven);
            if self.turn > 0 || self.kept_to > W / 2 { self.lines = std::ptr::null_mut(); }
            self.line(y);
            (self.lines, self.uneven) = (lines, uneven);
        }
        let row = self.fb.split_at_mut(y * W).1.split_at_mut(W).0;
        let mut i = 0;
        while i < W { if i < self.kept_to || self.turn > 0 && i >= M + 256 { row[i] = self.kept[i]; } i += 1; }
        if self.kept_to == W || self.kept_hit < self.hit_x { self.hit_x = self.kept_hit; }
        else if self.hit_x != NO_HIT && self.hit_x < (self.kept_to - M) as u64 { self.hit_x = NO_HIT; }
    }

    /// Sets the sprite-0 flag at its exact dot while a game polls it.
    const fn poll_hit(&mut self) {
        let line = self.frame_start + self.ev as u64 * 341;
        let r = self.ev as i32 - 1 - self.oam[0] as i32;
        if self.ev < 240 && self.status & 0x40 == 0 && self.mask & 0x18 == 0x18 && r >= 0 && r < 16 && self.dot() >= line {
            self.draw(self.ev as usize);
            if self.dot() >= line + self.hit_x + 2 { self.status |= 0x40; }
        }
    }

    /// Light gun: a spot at least dark gray under it, drawn by the beam during the last 20 lines or so.
    pub(crate) const fn sees_light(&mut self) -> bool {
        self.sync();
        let beam = (self.dot().saturating_sub(self.frame_start) / 341) as i32;
        let mut y = if beam < 20 { 0 } else { beam - 20 };
        while y < beam && y < self.ev as i32 && y < 240 {
            let mut x = self.aim.0 - 4;
            while (y - self.aim.1).abs() <= 4 && x <= self.aim.0 + 4 {
                if x >= 0 && x < W as i32 { let c = self.fb[y as usize * W + x as usize]; if (c == 0 || c >= 0x10) && c & 15 < 13 { return true; } }
                x += 1;
            }
            y += 1;
        }
        false
    }

    pub(crate) const fn pal_index(a: u16) -> usize { (if a & 0x13 == 0x10 { a & 0x0F } else { a & 0x1F }) as usize }

    pub(crate) const fn chr_rd(&self, a: u16) -> u8 {
        self.chr_at(self.chr_map[(a >> 10 & 7) as usize] + (a & 0x3FF) as usize)
    }
    pub(crate) const fn chr_at(&self, o: usize) -> u8 { if o < self.chr.len() { self.chr[o] } else { self.chr_ram[(o - self.chr.len()) & (CHR_RAM - 1)] } }
    pub(crate) const fn chr_len(&self) -> usize { if !self.chr.is_empty() { self.chr.len() } else { match self.mapper { 13 => 0x4000, 96 => 0x8000, 168 => 0x10000, _ => 0x2000 } } }
    pub(crate) const fn nt_index(&self, a: u16) -> usize { self.nt[(a >> 10 & 3) as usize] as usize * 0x400 + (a & 0x3FF) as usize }

    const fn mem_wr(&mut self, a: u16, v: u8) {
        if a < 0x2000 {
            let o = self.chr_map[(a >> 10) as usize] + (a & 0x3FF) as usize;
            if o >= self.chr.len() { self.chr_ram[(o - self.chr.len()) & (CHR_RAM - 1)] = v; }
        } else if a < 0x3F00 {
            // The QTa board keeps the bank of each tile in a second video memory.
            let i = self.nt_index(a) | if self.mapper == 547 && self.m5[10] & 1 != 0 { 0x1000 } else { 0 };
            if i >= 0x1000 && !matches!(self.mapper, 512 | 547) { return; } // ROM used as a nametable
            self.vram[i] = v;
            self.cells_stale = true;
            // Off-screen tiles are assumed to be drawn for the side the camera is heading to.
            let (cam, left) = self.rows[(a >> 5 & 31) as usize];
            let rel = ((a >> 5 & 32 | a & 31) as i32 - cam) & 63;
            self.tags[i] = (cam + if left && rel > 32 { rel - 64 } else { rel }) as i16;
        } else {
            let i = Self::pal_index(a);
            if self.pal[i] != v & 0x3F && (i == 0 || self.mask & 0x18 != 0) { self.cut(0, false, false); }
            self.pal[i] = v & 0x3F;
        }
    }

    const fn bump(&mut self) { self.va = self.va.wrapping_add(if self.ctrl & 4 != 0 { 32 } else { 1 }) & 0x7FFF; self.mapper_a12(); }

    /// Dots since event 240, during the vblank.
    const fn since_vblank(&self) -> u64 { if self.ev == 241 { self.dot() - self.frame_start - self.ev_dot(240) } else { u64::MAX } }

    /// The lines of the PPU keep the last byte for about half a second.
    const fn floating(&self) -> u8 {
        const KEPT: u64 = 1_000_000;
        let (now, at) = (self.cyc, &self.bus_at);
        self.bus & (if now - at[0] < KEPT { 0x1F } else { 0 } | if now - at[1] < KEPT { 0x20 } else { 0 } | if now - at[2] < KEPT { 0xC0 } else { 0 })
    }
    #[inline(always)]
    const fn drive(&mut self, v: u8, low: bool) { self.bus = v; self.bus_at = [if low { self.cyc } else { self.bus_at[0] }, self.cyc, self.cyc]; }

    #[inline(never)]
    pub(crate) const fn ppu_rd(&mut self, r: u16) -> u8 {
        self.sync();
        match r {
            2 => {
                self.poll_hit();
                let (mut s, since) = (self.status, self.since_vblank());
                self.status &= 0x7F;
                self.latch = false;
                // Read as it rises, the flag is lost, or its interrupt.
                if since < 3 { self.nmi = false; }
                if since == 0 { s &= 0x7F; }
                let v = s & 0xE0 | self.floating() & 0x1F;
                self.drive(v, false);
                v
            }
            4 => {
                let v = self.oam[self.oam_addr as usize] & if self.oam_addr & 3 == 2 { 0xE3 } else { 0xFF };
                self.drive(v, true);
                v
            }
            7 => {
                let a = self.va & 0x3FFF;
                let old = self.buf;
                self.buf = if a < 0x2000 { if self.chr_off { a as u8 | 1 } else { self.chr_rd(a) } } else { self.vram[self.nt_index(a)] };
                self.bump();
                let v = if a >= 0x3F00 { self.pal[Self::pal_index(a)] | self.floating() & 0xC0 } else { old };
                // The palette leaves the two upper lines alone.
                let high = self.bus_at[2];
                self.drive(v, true);
                if a >= 0x3F00 { self.bus_at[2] = high; }
                v
            }
            _ => self.floating(),
        }
    }

    #[inline(never)]
    pub(crate) const fn ppu_wr(&mut self, r: u16, v: u8) {
        self.sync();
        if self.mapper == crate::COPIER { self.copier_spy(r, v); }
        self.drive(v, true);
        let w = v as u16;
        match r {
            0 => {
                // The flag falls one dot sooner for the interrupt too.
                let over = self.ev == 241 && self.dot() + 1 >= self.frame_start + self.ev_dot(241);
                if v & !self.ctrl & self.status & 0x80 != 0 && !over { self.nmi = true; self.late_at = self.cyc; }
                if v & 0x80 == 0 && self.since_vblank() < 3 { self.nmi = false; }
                if (v ^ self.ctrl) & 0x30 != 0 && self.mask & 0x18 != 0 { self.cut(0, true, false); }
                self.ctrl = v;
                self.ta = self.ta & !0xC00 | (w & 3) << 10;
            }
            1 => {
                let starts = self.mask & 0x18 == 0 && v & 0x18 != 0;
                if (v ^ self.mask) & 0x1F != 0 { self.cut(2, starts, starts); }
                self.mask = v;
            }
            3 => self.oam_addr = v,
            4 => { self.oam_new = true; self.oam[self.oam_addr as usize] = v; self.oam_addr = self.oam_addr.wrapping_add(1); }
            5 => {
                if self.latch { self.ta = self.ta & 0x0C1F | (w & 7) << 12 | (w & 0xF8) << 2; }
                else { self.ta = self.ta & !31 | w >> 3; self.fx = v & 7; }
                self.latch = !self.latch;
            }
            6 => {
                if self.latch { if self.mask & 0x18 != 0 { self.cut(0, true, true); } self.ta = self.ta & 0xFF00 | w; self.va = self.ta; self.line_fx = self.fx; self.mapper_a12(); }
                else { self.ta = self.ta & 0xFF | (w & 0x3F) << 8; }
                self.latch = !self.latch;
            }
            7 => { let a = self.va & 0x3FFF; self.mem_wr(a, v); self.bump(); }
            _ => {}
        }
    }

    // Notes for a texture pack: apart, so that drawing costs nothing more without one.
    const fn noted(&mut self, y: usize) -> &mut Line {
        // Sound: only called when `note_lines` was given 240 lines, and `y` is a visible one.
        unsafe { &mut *self.lines.add(y) }
    }
    #[cold]
    #[inline(never)]
    const fn note_line(&mut self, y: usize) {
        // With the picture off, only this colour tells two lines apart.
        let back = self.pal[0];
        let l = self.noted(y);
        *l = Line::EMPTY;
        l.back = [back; W];
    }
    #[cold]
    #[inline(never)]
    const fn note_tiles(&mut self, y: usize, tiles: &[u32; 56], start: i32, edges: (usize, usize)) {
        let row = (self.va >> 12 & 7) as usize;
        let l = self.noted(y);
        (l.tiles, l.start, l.row, l.edges) = (*tiles, start, row, edges);
    }
    #[cold]
    #[inline(never)]
    const fn note_back(&mut self, y: usize, row: &Row, opaque: &Row, scroll: (i32, i32), wide: bool) {
        let (pal, clip) = (self.pal, self.mask & 4 == 0 && !wide);
        let l = self.noted(y);
        l.back.copy_from_slice(row.split_at(PAD).1.split_at(W).0);
        l.solid.copy_from_slice(opaque.split_at(PAD).1.split_at(W).0);
        (l.pal, l.scroll) = (pal, scroll);
        l.sprite_edges = (if clip { M + 8 } else { M }, if wide { W } else { M + 256 });
    }
    #[cold]
    #[inline(never)]
    const fn note_sprite(&mut self, y: usize, t: u16, x: usize, at: u8) {
        let tile = (self.chr_map[(t >> 10 & 7) as usize] + (t & 0x3F0) as usize) as u32;
        let l = self.noted(y);
        if l.n < 64 { l.sprites[l.n] = Sprite { tile, row: (t & 7) as u8, x: x as u8, at }; l.n += 1; }
    }

    pub(crate) const fn line(&mut self, y: usize) {
        self.hit_x = NO_HIT;
        if !self.lines.is_null() { self.note_line(y); }
        let mut row = [self.pal[0]; W + 2 * PAD];
        // Picture off = a new scene is being loaded: what gets drawn from now on belongs to it.
        if y == 32 && self.cur_n == 0 && self.old_n > 0 { self.old_n = 0; self.new_scene(); }
        if self.mask & 0x18 != 0 {
            let mut opaque = [0u8; W + 2 * PAD];
            let sx = ((self.va >> 5 & 32 | self.va & 31) << 3) as i32 + self.line_fx as i32 - self.turn & 511;
            let sy = ((self.va >> 11 & 1) * 240 + (self.va >> 5 & 31) * 8 + (self.va >> 12 & 7)) as i32;
            let band = if self.turn > 0 { None } else { self.band(y as i32, sx, (sy + 480 - y as i32) % 480) };
            // A band that never scrolled (status bar, menu) keeps plain margins.
            let wide = matches!(band, Some(Band { scrolled: true, .. }));
            if self.mask & 8 != 0 {
                let (cam, place) = if let Some(b) = band {
                    if self.va >> 12 == 0 || y == 0 { self.rows[(self.va >> 5 & 31) as usize] = (b.world >> 3, b.left); }
                    (b.world, b.wy + y as i32)
                } else { (sx, 0) };
                // MMC5 keeps separate pattern banks for the background when sprites are tall.
                let split = self.mapper == 5 && self.ctrl & 0x20 != 0;
                let sprites = self.chr_map;
                if split { self.chr_map = self.chr_b; }
                if matches!(self.mapper, 5 | 9 | 10 | 547) {
                    self.background::<true>(&mut row, &mut opaque, cam, y, place >> 3, band.is_some(), wide);
                } else {
                    self.background::<false>(&mut row, &mut opaque, cam, y, place >> 3, band.is_some(), wide);
                }
                if split { self.chr_map = sprites; }
                if self.mapper == 5 && self.m5[0x3D] & 0x80 != 0 && self.m5[4] & 3 < 2 { self.mmc5_split(&mut row, &mut opaque, y); }
            }
            if !self.lines.is_null() { self.note_back(y, &row, &opaque, (sx, sy - y as i32), wide); }
            if self.mask & 16 != 0 { self.sprites(&mut row, &opaque, y as i32, wide); }
        }
        let line = self.fb.split_at_mut(y * W).1.split_at_mut(W).0;
        line.copy_from_slice(row.split_at(PAD).1.split_at(W).0);
        // Black and white, then the emphasis, whose red and green trade places in Europe.
        if self.mask & 1 != 0 { let mut i = 0; while i < W { line[i] &= 0x30; i += 1; } }
        let t = self.mask >> 5;
        self.tint[y] = if self.pal50 { t & 4 | t >> 1 & 1 | (t & 1) << 1 } else { t };
    }

    /// Draws eight pixels at a time, already coloured.
    const fn background<const SPECIAL: bool>(&mut self, row: &mut Row, opaque: &mut Row, cam: i32, y: usize, place: i32, near: bool, wide: bool) {
        let m = M as i32;
        // Games with a single-width map hide the column they are redrawing under the left mask.
        let hidden = wide && self.mask & 2 == 0 && self.nt[0] == self.nt[1];
        let from = if hidden { 0 } else { -8 };
        let (x0, x1) = (-m, 256 + m);
        let (ty, fy) = ((self.va >> 5 & 31) as usize, self.va >> 12 & 7);
        let table = (self.ctrl as u16 & 0x10) << 8;
        let v = (self.va >> 10 & 2) as usize;
        let pages = [self.nt[v] as usize * 0x400, self.nt[v + 1] as usize * 0x400];
        let mark = near && (fy == 0 || y == 0);
        let extended = SPECIAL && self.mapper == 5 && self.m5[4] & 3 == 1;
        let latches = SPECIAL && matches!(self.mapper, 9 | 10);
        let first = (cam + x0) >> 3;
        let key = [cam, place, (pages[0] | pages[1] << 4 | ty | (hidden as usize) << 5 | (wide as usize) << 6 | table as usize >> 5) as i32];
        let old = self.cells_for;
        if mark || y == 0 || self.cells_stale || key[0] != old[0] || key[1] != old[1] || key[2] != old[2] {
            self.cells_for = key;
            self.cells_stale = false;
            if self.mapper == 96 { self.oeka_quarter(ty as u8 >> 3); }
            self.fetch_row(first, x1, ty, pages, from, mark, table);
        }
        let back = self.pal[0] as u64 * ONES;
        let mut colors = [[0; 3]; 4];
        let mut i = 0;
        while i < 12 { colors[i / 3][i % 3] = self.pal[i / 3 * 4 + i % 3 + 1] as u64 * ONES; i += 1; }
        let ram = self.chr.is_empty();
        // The first tile starts 0 to 7 pixels before the margin.
        let start = (first * 8 - cam + m + PAD as i32) as usize;
        let (row8, _) = row.split_at_mut(start).1.as_chunks_mut::<8>();
        let (opaque8, _) = opaque.split_at_mut(start).1.as_chunks_mut::<8>();
        // Where the tiles really come from, on the boards that choose at the last moment.
        let mut places = if SPECIAL { self.tiles } else { [0; 56] };
        i = 0;
        while i < row8.len() && i < opaque8.len() && i < 56 {
            let tile = self.tiles[i];
            if tile != u32::MAX {
                let (mut p, lo, hi);
                if SPECIAL {
                    let cell = self.cells[i];
                    let t = table | (cell & 0xFF) << 4 | fy;
                    p = (tile & 3) as usize;
                    places[i] = (self.chr_map[(t >> 10 & 7) as usize] + (t & 0x3F0) as usize) as u32 | p as u32;
                    let x = (first + i as i32) * 8 - cam;
                    if extended && cell & LIVE != 0 {
                        // MMC5 extended attributes: one bank and one palette per tile.
                        let e = self.vram[0x800 | ty << 5 | (first + i as i32 & 31) as usize];
                        let o = ((e as usize & 0x3F | (self.m5[0x30] as usize & 3) << 6) * 0x1000 + (t & 0xFFF) as usize) % self.chr_len();
                        (lo, hi) = (self.chr_at(o), self.chr_at(o + 8));
                        p = e as usize >> 6;
                        places[i] = o as u32 & !15 | p as u32;
                    } else if self.mapper == 547 {
                        let column = first + i as i32;
                        let e = self.vram[(0x1000 | pages[(column >> 5 & 1) as usize] | ty << 5 | (column & 31) as usize) & 0x1FFF];
                        let o = (t & 0xFFF) as usize;
                        if e & 0x40 != 0 { (lo, hi) = (self.chr_at((e as usize & 0x3F) << 12 | o), if e & 0x80 != 0 { 0xFF } else { 0 }); }
                        else { let o = self.chr.len() + ((e as usize & 1) << 12 | o); (lo, hi) = (self.chr_at(o), self.chr_at(o + 8)); }
                    } else { (lo, hi) = (self.chr_rd(t), self.chr_rd(t + 8)); }
                    if latches && x > from && x < 256 { self.mmc2_latch(t); }
                } else {
                    p = (tile & 3) as usize;
                    let o = (tile & !15) as usize | fy as usize;
                    (lo, hi) = if ram { (self.chr_ram[o & (CHR_RAM - 1)], self.chr_ram[(o | 8) & (CHR_RAM - 1)]) }
                        else if o | 8 < self.chr.len() { (self.chr[o], self.chr[o | 8]) } else { (self.chr_at(o), self.chr_at(o | 8)) };
                }
                if lo | hi != 0 {
                    let (lo, hi, c) = (SPREAD[lo as usize], SPREAD[hi as usize], &colors[p]);
                    row8[i] = (back & !(lo | hi) | c[0] & lo & !hi | c[1] & hi & !lo | c[2] & lo & hi).to_le_bytes();
                    opaque8[i] = (lo | hi).to_le_bytes();
                }
            }
            i += 1;
        }
        let mut edges = (0, W);
        // Tiles overlap the edges of a plain picture by up to 7 pixels.
        if !wide {
            let plain = self.cells[((cam >> 3) - first) as usize - 1] == NOTHING;
            let ends = self.cells[((cam + 255 >> 3) - first) as usize + 1] == NOTHING;
            if plain { put(row, M, back); }
            if ends { put(row, PAD + M + 256, back); }
            edges = (if !plain { 0 } else if self.mask & 2 == 0 { M + 8 } else { M }, if ends { M + 256 } else { W });
            if self.mask & 2 == 0 { if plain { put(row, PAD + M, back); } put(opaque, PAD + M, 0); }
        }
        if !self.lines.is_null() { let tiles = if SPECIAL { places } else { self.tiles }; self.note_tiles(y, &tiles, start as i32 - PAD as i32, edges); }
    }

    /// MMC5: some columns show another map, with its own scroll and patterns.
    #[inline(never)]
    const fn mmc5_split(&self, row: &mut Row, opaque: &mut Row, y: usize) {
        let mode = self.m5[0x3D];
        let line = (y + self.m5[0x3E] as usize) % 240;
        let mut c = 0;
        while c < 32 {
            if (c < (mode & 31) as usize) == (mode & 0x40 == 0) {
                let tile = self.vram[0x800 | line >> 3 << 5 | c] as usize;
                let p = (self.vram[0xBC0 | line >> 5 << 3 | c >> 2] >> ((line >> 3 & 2) << 1 | c & 2) & 3) as usize * 4;
                let o = (self.m5[0x3F] as usize * 0x1000 + tile * 16 + (line & 7)) % self.chr_len();
                let (lo, hi) = (SPREAD[self.chr_at(o) as usize], SPREAD[self.chr_at(o + 8) as usize]);
                let ink = [self.pal[0] as u64 * ONES, self.pal[p + 1] as u64 * ONES, self.pal[p + 2] as u64 * ONES, self.pal[p + 3] as u64 * ONES];
                put(row, PAD + M + c * 8, ink[0] & !(lo | hi) | ink[1] & lo & !hi | ink[2] & hi & !lo | ink[3] & lo & hi);
                put(opaque, PAD + M + c * 8, lo | hi);
            }
            c += 1;
        }
    }

    /// Tiles and palettes of a row, used for its 8 lines: what the console holds,
    /// else what was last seen at this place of the level.
    #[inline(never)]
    const fn fetch_row(&mut self, first: i32, x1: i32, ty: usize, pages: [usize; 2], from: i32, mark: bool, table: u16) {
        let [cam, place, flags] = self.cells_for;
        let (hidden, wide) = (flags & 0x20 != 0, flags & 0x40 != 0);
        let mut i = 0;
        while i < 56 {
            let wc = first + i as i32;
            let x = wc * 8 - cam;
            if x >= x1 { break; }
            let col = (wc & 31) as usize;
            let page = pages[(wc >> 5 & 1) as usize];
            let ti = (page | ty << 5 | col) & 0x1FFF;
            let visible = x > from && x < 256;
            let slot = (wc & 511) as usize | (place & 63) as usize * 512;
            let here = (wc as u32 & 0xFFFF) << 16 | place as u32 & 0xFFFF;
            // Games clear or half draw what is off screen: what was really seen there comes first,
            // except on the boards whose tiles have more to them than `seen` keeps.
            let known = wide && self.seen_at[slot] == here;
            let live = wide && self.tags[ti] == wc as i16 && !(hidden && x > -8 && x <= 0) && (!known || matches!(self.mapper, 5 | 547));
            self.cells[i] = if visible || live {
                let at = self.vram[(page | 0x3C0 | ty >> 2 << 3 | col >> 2) & 0x1FFF];
                let cell = self.vram[ti] as u16 | ((at >> ((ty & 2) << 1 | col & 2) & 3) as u16) << 10;
                if visible && mark {
                    self.tags[ti] = wc as i16;
                    // At the edges, the game may still be drawing: tiles first, colours later.
                    if !self.scout || x > 8 && x < 240 { self.seen_at[slot] = here; self.seen[slot] = cell; }
                }
                cell | LIVE
            } else if known { self.seen[slot] } else { NOTHING };
            i += 1;
        }
        if !wide && !(self.mapper == 5 && self.m5[4] & 3 == 1) { self.extend(first, cam, ty); }
        i = 0;
        while i < 56 {
            let cell = self.cells[i];
            let t = table | (cell & 0xFF) << 4;
            self.tiles[i] = if cell == NOTHING { u32::MAX } else { (self.chr_map[(t >> 10) as usize] + (t & 0x3F0) as usize) as u32 | (cell >> 10 & 3) as u32 };
            i += 1;
        }
    }

    /// Fixed screens: a side whose tiles repeat, one or two columns wide, goes on into the margin,
    /// provided that nearly every row of the previous picture did.
    const fn extend(&mut self, first: i32, cam: i32, ty: usize) {
        let c = &mut self.cells;
        // The left mask often hides an unfinished column.
        let mut i = ((cam >> 3) - first) as usize + (self.mask & 2 == 0) as usize;
        if c[i] != c[i + 2] || c[i + 1] != c[i + 3] { self.uneven[0] |= 1 << ty; }
        else if self.open[0] { while i > 0 { i -= 1; c[i] = c[i + 2]; } }
        let mut i = ((cam + 255 >> 3) - first) as usize;
        if c[i] != c[i - 2] || c[i - 1] != c[i - 3] { self.uneven[1] |= 1 << ty; }
        else if self.open[1] { while i < 55 { i += 1; c[i] = c[i - 2]; } }
    }

    const fn sprites(&mut self, row: &mut Row, opaque: &Row, y: i32, wide: bool) {
        let tall = self.ctrl & 0x20 != 0;
        let h = if tall { 16 } else { 8 };
        if self.oam_new || self.tall != tall { self.sort_sprites(tall, h as usize); }
        let mut left = self.on_line[y as usize];
        if left == 0 { return; }
        let mut taken = [0; W + 2 * PAD];
        let (mut count, mut first, mut same) = (0, 0, true);
        while left != 0 {
            let i = left.trailing_zeros() as usize;
            left &= left - 1;
            let o = i * 4;
            let mut r = y - 1 - self.oam[o] as i32;
            if r >= 0 && r < h {
                // The 8-per-line limit (flicker) is lifted, unless 8 stacked copies are there to mask others.
                if count == 0 { first = o; }
                if count < 8 { same = same && self.oam[o + 1] == self.oam[first + 1] && self.oam[o + 3] == self.oam[first + 3]; }
                else { self.status |= 0x20; if same { return; } }
                count += 1;
                let (tile, at, x) = (self.oam[o + 1] as u16, self.oam[o + 2], self.oam[o + 3] as usize);
                if at & 0x80 != 0 { r = h - 1 - r; }
                let t = if tall { (tile & 1) << 12 | (tile & 0xFE | (r >> 3) as u16) << 4 }
                    else { (self.ctrl as u16 & 8) << 9 | tile << 4 } | (r & 7) as u16;
                let (lo, hi) = (self.chr_rd(t), self.chr_rd(t + 8));
                if matches!(self.mapper, 9 | 10) { self.mmc2_latch(t); }
                if !self.lines.is_null() { self.note_sprite(y as usize, t, x, at); }
                if lo | hi == 0 { continue; }
                // Eight pixels at a time, like the background: one mask for each colour bit.
                let (lo, hi) = if at & 0x40 != 0 { (lo.reverse_bits(), hi.reverse_bits()) } else { (lo, hi) };
                let (lo, hi, k) = (SPREAD[lo as usize], SPREAD[hi as usize], x + M + PAD);
                let mut dots = lo | hi;
                if !wide {
                    if x > 248 { dots &= u64::MAX >> ((x - 248) * 8); }
                    if x < 8 && self.mask & 4 == 0 { dots &= if x == 0 { 0 } else { u64::MAX << ((8 - x) * 8) }; }
                }
                let back = get(opaque, k);
                if i == 0 && dots & back != 0 {
                    let px = x as u64 + (dots & back).trailing_zeros() as u64 / 8;
                    if px < 255 && px < self.hit_x { self.hit_x = px; }
                }
                // Opaque pixels of the lowest OAM entry win, even behind the background.
                let over = get(&taken, k);
                put(&mut taken, k, over | dots);
                let new = dots & !over & if at & 0x20 != 0 { !back } else { u64::MAX };
                let p = 0x10 | (at as usize & 3) << 2;
                let c = [self.pal[p + 1] as u64 * ONES, self.pal[p + 2] as u64 * ONES, self.pal[p + 3] as u64 * ONES];
                put(row, k, get(row, k) & !new | new & (c[0] & lo & !hi | c[1] & hi & !lo | c[2] & lo & hi));
            }
        }
    }

    /// Which sprites each line shows, worked out once per picture.
    #[inline(never)]
    const fn sort_sprites(&mut self, tall: bool, h: usize) {
        (self.oam_new, self.tall) = (false, tall);
        self.on_line = [0; 240];
        let mut i = 0;
        while i < 64 {
            let mut y = self.oam[i * 4] as usize + 1;
            let end = y + h;
            while y < end && y < 240 { self.on_line[y] |= 1 << i; y += 1; }
            i += 1;
        }
    }
}
