//! Step 3 Memorial Room checks.
//!
//! The engine-side checks always run. The data checks run when
//! STEP3_DATA_DIR points at a folder produced by scripts/build_step3_memorial.py.

use std::io::Cursor;
use std::path::PathBuf;

use crate::engine_constants::EngineConstants;
use crate::game::map::{Map, NPCData};
use crate::game::scripting::tsc::text_script::{TextScript, TextScriptEncoding};
use crate::graphics::bmfont::BMFontMetadata;
use crate::graphics::hd2d;

const TRACKS: [(usize, &str); 8] = [
    (9, "mura"),
    (8, "vivi"),
    (14, "kodou"),
    (5, "weed"),
    (13, "plant"),
    (25, "oside"),
    (29, "lastcave"),
    (1, "wanpaku"),
];

fn decrypt(buf: &mut [u8]) {
    let half = buf.len() / 2;
    let key = if buf[half] == 0 { 7 } else { buf[half] };
    for (i, b) in buf.iter_mut().enumerate() {
        if i != half {
            *b = b.wrapping_sub(key);
        }
    }
}

fn encrypt(buf: &mut [u8]) {
    let half = buf.len() / 2;
    let key = if buf[half] == 0 { 7 } else { buf[half] };
    for (i, b) in buf.iter_mut().enumerate() {
        if i != half {
            *b = b.wrapping_add(key);
        }
    }
}

fn gbk(b: &[u8]) -> String {
    let (s, _, err) = encoding_rs::GBK.decode(b);
    assert!(!err, "invalid GBK");
    s.into_owned()
}

fn field(b: &[u8]) -> String {
    let end = b.iter().position(|&c| c == 0).unwrap_or(b.len());
    gbk(&b[..end])
}

fn check_sprite(b: &[u8]) {
    assert_eq!(&b[0..2], b"BM");
    let pix = u32::from_le_bytes(b[10..14].try_into().unwrap()) as usize;
    let hdr = u32::from_le_bytes(b[14..18].try_into().unwrap()) as usize;
    let w = i32::from_le_bytes(b[18..22].try_into().unwrap());
    let h = i32::from_le_bytes(b[22..26].try_into().unwrap());
    let bpp = u16::from_le_bytes(b[28..30].try_into().unwrap());
    assert_eq!((w, h, bpp), (320, 240, 4));
    assert!(b.ends_with(b"(C)Pixel"));
    let stride = 160;
    let opaque = |x: usize, y: usize| {
        let v = b[pix + (239 - y) * stride + x / 2];
        let idx = if x % 2 == 0 { v >> 4 } else { v & 15 } as usize;
        let p = 14 + hdr + idx * 4;
        b[p..p + 3] != [0, 0, 0]
    };
    let consts = EngineConstants::defaults();
    for r in consts.npc.n130_puppy_sitting.0.iter() {
        assert_eq!((r.right - r.left, r.bottom - r.top), (16, 16));
        assert!(r.right as i32 <= w && r.bottom as i32 <= h);
        let mut n = 0;
        for y in r.top..r.bottom {
            for x in r.left..r.right {
                n += opaque(x as usize, y as usize) as usize;
            }
        }
        assert!(n > 40, "empty n130 frame at {},{}", r.left, r.top);
    }
    assert!(!opaque(0, 0));
}

#[test]
fn hdt_opcode_compiles() {
    let src = b"#0001\r\n<KEY<HDT0002<END\r\n#0002\r\n<END\r\n";
    let script = TextScript::compile(src, true, TextScriptEncoding::GBK).unwrap();
    assert!(script.decompile_event(1).unwrap().contains("HDT(2)"));
}

#[test]
fn jukebox_tracks_match_music_table() {
    let consts = EngineConstants::defaults();
    for (id, name) in TRACKS {
        assert_eq!(consts.music_table[id], name);
    }
}

#[test]
fn memorial_preset_is_warm() {
    let preset = hd2d::db().preset_for_stage(95);
    assert_eq!(preset.particle_type, "gold_dust");
    assert!(preset.ambient_rgb[0] >= preset.ambient_rgb[2]);
    assert!(preset.min_light_floor >= 0.9);
}

#[test]
fn kitten_sprite_matches_n130() {
    check_sprite(include_bytes!("../assets/easter-egg/NpcGuoguo.pbm"));
}

#[test]
fn generated_memorial_data() {
    let Ok(dir) = std::env::var("STEP3_DATA_DIR") else {
        eprintln!("STEP3_DATA_DIR not set; skipping generated data checks");
        return;
    };
    let root = PathBuf::from(dir);
    let data = root.join("data");
    let rd = |p: &str| std::fs::read(data.join(p)).unwrap();

    let sect = rd("stage.sect");
    assert_eq!(sect.len(), 96 * 0xC8);
    let exe = std::fs::read(root.join("Doukutsu.exe")).unwrap();
    assert_eq!(&sect[..95 * 0xC8], &exe[0x937b0..0x937b0 + 95 * 0xC8]);
    let e = &sect[95 * 0xC8..];
    assert_eq!(field(&e[0..32]), "Pens");
    assert_eq!(field(&e[32..64]), "Memorial");
    assert_eq!(field(&e[100..132]), "Guoguo");
    assert_eq!(field(&e[132..164]), "0");
    assert_eq!(field(&e[165..197]), "纪念室");

    let pxa = rd("Stage/Pens.pxa");
    let load_map = |n: &str| Map::load_pxm(Cursor::new(rd(&format!("Stage/{n}.pxm"))), Cursor::new(pxa.clone())).unwrap();
    let pens = load_map("Pens1");
    let mem = load_map("Memorial");
    let walkable = |m: &Map, x: usize, y: usize| {
        assert!(matches!(m.get_attribute(x, y), 0x00 | 0x01), "({x},{y}) blocked");
        assert_eq!(m.get_attribute(x, y + 1), 0x41, "({x},{y}) has no floor");
    };

    let pens_npcs = NPCData::load_from(Cursor::new(rd("Stage/Pens1.pxe"))).unwrap();
    let entrance: Vec<_> = pens_npcs.iter().filter(|n| n.event_num == 8000).collect();
    assert_eq!(entrance.len(), 1);
    assert_eq!((entrance[0].x, entrance[0].y, entrance[0].flag_num, entrance[0].flags), (18, 11, 0, 0x2000));
    walkable(&pens, 18, 11);

    let mem_npcs = NPCData::load_from(Cursor::new(rd("Stage/Memorial.pxe"))).unwrap();
    assert!(mem_npcs.iter().all(|n| n.npc_type != 16));
    assert_eq!(mem_npcs.iter().filter(|n| n.npc_type == 130).count(), 1);
    for n in &mem_npcs {
        walkable(&mem, n.x as usize, n.y as usize);
    }

    let load_tsc = |n: &str| {
        let raw = rd(&format!("Stage/{n}.tsc"));
        let mut dec = raw.clone();
        decrypt(&mut dec);
        let mut again = dec.clone();
        encrypt(&mut again);
        assert_eq!(again, raw);
        (TextScript::compile(&dec, false, TextScriptEncoding::GBK).unwrap(), gbk(&dec), dec)
    };
    let (pens_tsc, pens_text, _) = load_tsc("Pens1");
    let (mem_tsc, mem_text, mem_dec) = load_tsc("Memorial");
    TextScript::compile(&mem_dec, true, TextScriptEncoding::GBK).unwrap();
    assert!(pens_tsc.has_event(94) && pens_tsc.has_event(210) && pens_tsc.has_event(8000));
    assert!(pens_tsc.decompile_event(8000).unwrap().contains("TRA(95, 94, 3, 10)"));
    walkable(&mem, 3, 10);
    assert!(mem_tsc.decompile_event(100).unwrap().contains("TRA(1, 94, 18, 11)"));
    assert!(mem_tsc.decompile_event(500).unwrap().contains("HDT(501)"));
    for n in mem_npcs.iter().filter(|n| n.flags & 0x2000 != 0) {
        assert!(mem_tsc.has_event(n.event_num));
    }
    for (id, _) in TRACKS {
        assert!(mem_text.contains(&format!("<CMU{id:04}")));
    }

    check_sprite(&rd("Npc/NpcGuoguo.pbm"));

    let mut text = format!("{pens_text}{mem_text}");
    for entry in sect.chunks_exact(0xC8) {
        text.push_str(&field(&entry[165..197]));
    }
    check_glyphs(&rd("zh_font.fnt"), &rd("zh_font_0.png"), &text);
}

/// Every char must exist and have a real bitmap: not blank and not the hollow 12x12 .notdef box.
fn check_glyphs(fnt: &[u8], png: &[u8], text: &str) {
    let font = BMFontMetadata::load_from(Cursor::new(fnt)).unwrap();
    assert_eq!(font.pages, 1);
    let atlas = image::load_from_memory(png).unwrap().to_rgba8();
    let mut seen = std::collections::BTreeSet::new();
    let mut bad = String::new();
    for c in text.chars() {
        if c < ' ' || !seen.insert(c) {
            continue;
        }
        let Some(g) = font.chars.get(&c) else {
            bad.push(c);
            continue;
        };
        if c == ' ' || c == '\u{3000}' {
            continue;
        }
        let (w, h) = (g.width as u32, g.height as u32);
        let mut lit = 0;
        let mut hollow_box = (w, h) == (12, 12);
        for y in 0..h {
            for x in 0..w {
                let on = atlas.get_pixel(g.x as u32 + x, g.y as u32 + y)[3] > 0;
                lit += on as u32;
                if on != (x == 0 || y == 0 || x == w - 1 || y == h - 1) {
                    hollow_box = false;
                }
            }
        }
        if lit == 0 || (hollow_box && c != '\u{25a1}') {
            bad.push(c);
        }
    }
    assert!(bad.is_empty(), "missing, blank or .notdef glyphs: {bad}");
}

#[test]
fn bundled_font_has_no_notdef_boxes() {
    let fnt = include_bytes!("../assets/fonts/zh_font.fnt");
    let png = include_bytes!("../assets/fonts/zh_font_0.png");
    let font = BMFontMetadata::load_from(Cursor::new(&fnt[..])).unwrap();
    let all: String = font.chars.keys().collect();
    let locale = include_str!("data/builtin/builtin_data/locale/zh.json");
    check_glyphs(fnt, png, &format!("{all}{locale}窗摇拖"));
}
