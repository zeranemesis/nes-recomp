//! Public test ROMs (github.com/christopherpow/nes-test-roms), folder given by NES_TEST_ROMS.
use std::path::PathBuf;

fn open(p: &str) -> Box<nes_recomp::Nes> {
    let root = PathBuf::from(std::env::var("NES_TEST_ROMS").expect("NES_TEST_ROMS"));
    let rom = std::fs::read(root.join(p)).unwrap_or_else(|e| panic!("{p}: {e}"));
    nes_recomp::load(rom.leak()).unwrap_or_else(|e| panic!("{p}: {e}"))
}

/// Every register and the cycle count, before each of the ~9000 instructions of the reference log.
#[test]
#[ignore = "needs NES_TEST_ROMS"]
fn nestest_matches_the_reference_log() {
    let log = std::fs::read_to_string(PathBuf::from(std::env::var("NES_TEST_ROMS").unwrap()).join("other/nestest.log")).unwrap();
    let mut n = open("other/nestest.nes");
    n.pc = 0xC000;
    let mut table = nes_recomp::Table::default();
    let mut count = 0;
    for (i, l) in log.lines().enumerate() {
        let hex = |k: &str| { let p = l.find(k).unwrap() + k.len(); u8::from_str_radix(&l[p..p + 2], 16).unwrap() };
        let want = (u16::from_str_radix(&l[..4], 16).unwrap(), hex("A:"), hex(" X:"), hex(" Y:"), hex(" P:"), hex("SP:"));
        assert_eq!((n.pc, n.a, n.x, n.y, n.flags(), n.sp), want, "ligne {}: {l}", i + 1);
        if let Some(p) = l.rfind("CYC:") {
            let c: u64 = l[p + 4..].split_whitespace().next().unwrap().parse().unwrap();
            // Older logs count PPU dots modulo 341 instead of CPU cycles.
            if l.contains("PPU:") { assert_eq!(n.cyc, c, "ligne {}: {l}", i + 1); }
            else { assert_eq!((n.cyc - 7) * 3 % 341, c, "ligne {}: {l}", i + 1); }
        }
        table.alone(&mut n);
        count += 1;
    }
    assert!(count > 8000, "journal incomplet: {count} lignes");
}

/// Runs a ROM reporting through $6000 and returns its verdict.
fn verdict(p: &str) -> Result<(), String> {
    let mut n = open(p);
    let mut table = nes_recomp::Table::default();
    for _ in 0..3600 {
        n.run_frame(&mut table);
        if n.wram[1..4] == [0xDE, 0xB0, 0x61] && n.wram[0] < 0x80 {
            let text: String = n.wram[4..].iter().take_while(|b| **b != 0).map(|&b| b as char).collect();
            return if n.wram[0] == 0 { Ok(()) } else { Err(format!("code {}: {}", n.wram[0], text.trim().replace('\n', " | "))) };
        }
    }
    Err("pas de resultat apres 60 s".into())
}

#[test]
#[ignore = "needs NES_TEST_ROMS"]
fn blargg_all_instructions() { assert_eq!(verdict("instr_test-v5/all_instrs.nes"), Ok(())); }

/// Report only: shows what the PPU and MMC3 timing gets right.
#[test]
#[ignore = "needs NES_TEST_ROMS"]
fn accuracy_report() {
    for p in ["instr_misc/instr_misc.nes",
        "ppu_vbl_nmi/rom_singles/01-vbl_basics.nes", "ppu_vbl_nmi/rom_singles/02-vbl_set_time.nes", "ppu_vbl_nmi/rom_singles/03-vbl_clear_time.nes",
        "ppu_vbl_nmi/rom_singles/04-nmi_control.nes", "ppu_vbl_nmi/rom_singles/05-nmi_timing.nes", "ppu_vbl_nmi/rom_singles/06-suppression.nes",
        "ppu_vbl_nmi/rom_singles/07-nmi_on_timing.nes", "ppu_vbl_nmi/rom_singles/08-nmi_off_timing.nes", "cpu_interrupts_v2/rom_singles/1-cli_latency.nes",
        "mmc3_test_2/rom_singles/1-clocking.nes", "mmc3_test_2/rom_singles/2-details.nes", "mmc3_test_2/rom_singles/3-A12_clocking.nes",
        "mmc3_test_2/rom_singles/4-scanline_timing.nes", "apu_test/rom_singles/1-len_ctr.nes", "apu_test/rom_singles/2-len_table.nes", "apu_test/rom_singles/3-irq_flag.nes",
        "apu_test/rom_singles/4-jitter.nes", "apu_test/rom_singles/5-len_timing.nes", "apu_test/rom_singles/6-irq_flag_timing.nes",
        "apu_test/rom_singles/7-dmc_basics.nes", "apu_test/rom_singles/8-dmc_rates.nes", "mmc3_test_2/rom_singles/5-MMC3.nes", "oam_read/oam_read.nes", "ppu_open_bus/ppu_open_bus.nes"] {
        let r = std::panic::catch_unwind(|| verdict(p)).unwrap_or_else(|_| Err("erreur de chargement".into()));
        println!("RAPPORT {p}: {r:?}");
    }
}
