//! TASK-624 (RS-03 R22): procedural LUMI atlas, ported from
//! `examples/lumi/arte/generar.py` (TASK-556) to pure Rust.
//!
//! The Python generator is the frozen reference: same seed =>
//! same pixels. The canonical identity of the atlas is the
//! SHA-256 of the uncompressed RGBA bytes (`sha256_rgba` in
//! `receta.json`); the PNG container hash varies with the zlib
//! build, so this port's tests pin the RGBA hash (seed 4201:
//! `0a7c9bc5…706`) and only require the PNG encoding to be valid.
//!
//! Seed semantics (unchanged): the LCG noise is consumed only by
//! the `tierra` cell (index 5), so seed 4202 differs from 4201
//! exclusively inside that cell — the replacement-under-same-name
//! recorrido of TASK-556/RS-03 relies on it.

use std::io::Write;

/// Atlas geometry from `receta.json`: 8 columns x 1 row of 32px cells.
pub const ATLAS_WIDTH: u32 = 256;
pub const ATLAS_HEIGHT: u32 = 32;
pub const CELL_PX: usize = 32;
/// Canonical seed of the committed atlas (`lumi.png`).
pub const CANONICAL_SEED: u32 = 4201;
/// Variant seed used by the replacement probe (TASK-556 AC3).
pub const VARIANT_SEED: u32 = 4202;
/// Cell order in the atlas (`receta.json` `orden`).
pub const CELL_ORDER: [&str; 8] = [
    "reposo",
    "paso",
    "salto",
    "semilla",
    "enemigo",
    "tierra",
    "puerta",
    "plataforma",
];

const PALETTE_HEX: [&str; 16] = [
    "211d37", "583149", "9c4938", "e37745", "ffb85b", "ffe9a8", "103849", "105456", "249988",
    "64df9e", "dcfc92", "fffde6", "522c60", "a44065", "f57979", "72e5e3",
];

fn palette() -> Vec<[u8; 4]> {
    PALETTE_HEX
        .iter()
        .map(|h| {
            let rgb = u32::from_str_radix(h, 16).expect("palette hex");
            [
                ((rgb >> 16) & 0xff) as u8,
                ((rgb >> 8) & 0xff) as u8,
                (rgb & 0xff) as u8,
                0xff,
            ]
        })
        .collect()
}

/// Generate the atlas RGBA pixels for `seed` (row-major, no
/// per-scanline filter bytes) — byte-identical to the Python
/// `atlas(seed)` output.
pub fn atlas_rgba(seed: u32) -> Vec<u8> {
    let palette = palette();
    let mut px = vec![0u8; (ATLAS_WIDTH * ATLAS_HEIGHT * 4) as usize];
    let mut state: u32 = seed;
    let mut noise = move |limit: u32| -> u32 {
        state = state.wrapping_mul(1664525).wrapping_add(1013904223);
        (state >> 8) % limit
    };

    // Closures over `px`/`cell` mirror the Python `rect`/`box`
    // helpers; `cell` is repositioned per drawing phase exactly
    // as in generar.py.
    macro_rules! rect {
        ($cell:expr, $x:expr, $y:expr, $w:expr, $h:expr, $c:expr) => {{
            let (x, y, w, h, c): (i32, i32, i32, i32, usize) = ($x, $y, $w, $h, $c);
            assert!(0 <= x && x <= 32 - w && 0 <= y && y <= 32 - h);
            for yy in y..y + h {
                let i = ((yy as usize * 256 + $cell * 32 + x as usize) * 4) as usize;
                for k in 0..w as usize {
                    px[i + k * 4..i + k * 4 + 4].copy_from_slice(&palette[c]);
                }
            }
        }};
    }
    macro_rules! bx {
        ($cell:expr, $x:expr, $y:expr, $w:expr, $h:expr, $c:expr) => {{
            rect!($cell, $x + 1, $y, $w - 2, $h, 0);
            rect!($cell, $x, $y + 1, $w, $h - 2, 0);
            rect!($cell, $x + 1, $y + 1, $w - 2, $h - 2, $c);
        }};
    }

    // Cells 0..2: character poses (reposo / paso / salto).
    let heads: [[(i32, i32); 2]; 3] = [
        [(10, 25), (18, 25)],
        [(6, 25), (21, 25)],
        [(8, 24), (20, 21)],
    ];
    for cell in 0..3usize {
        let dy = [0, 1, -2][cell];
        for (x, y) in heads[cell] {
            bx!(cell, x, y - 3, 6, 6, 2);
            bx!(cell, x, y, 8, 5, 3);
            rect!(cell, x + 2, y + 1, 4, 1, 4);
        }
        let y = dy + 3;
        rect!(cell, 14, y + 3, 2, 4, 0);
        bx!(cell, 12, y, 6, 5, 9);
        rect!(cell, 14, y + 1, 2, 1, 11);
        bx!(cell, 9, y + 13, 15, 10, 2);
        rect!(cell, 11, y + 15, 11, 5, 3);
        bx!(cell, 14, y + 16, 6, 5, 7);
        rect!(cell, 16, y + 17, 2, 2, 10);
        for (x, offset) in [(5, [0, 1, -4][cell]), (22, [1, -1, -5][cell])] {
            bx!(cell, x, y + 15 + offset, 6, 7, 3);
            rect!(cell, x + 1, y + 16 + offset, 3, 2, 4);
        }
        bx!(cell, 6, y + 5, 21, 12, 2);
        rect!(cell, 8, y + 5, 17, 1, 0);
        rect!(cell, 9, y + 6, 15, 1, 4);
        rect!(cell, 8, y + 7, 17, 7, 3);
        bx!(cell, 10, y + 8, 16, 7, 6);
        for x in [14, 21] {
            rect!(cell, x, y + 10, 2, 3, 15);
            rect!(cell, x, y + 10, 2, 1, 11);
        }
        rect!(cell, 7, y + 10, 2, 4, 4);
        rect!(cell, 9, y + 7, 3, 1, 5);
    }

    // Cell 3: semilla.
    {
        let cell = 3usize;
        for (i, w) in [2, 4, 6, 8, 10, 12, 14, 14, 14, 12, 10, 6]
            .iter()
            .enumerate()
        {
            let w: i32 = *w;
            rect!(cell, 16 - w / 2, 13 + i as i32, w, 1, 0);
            if w > 2 {
                rect!(
                    cell,
                    17 - w / 2,
                    13 + i as i32,
                    w - 2,
                    1,
                    if i > 8 { 8 } else { 9 }
                );
            }
        }
        rect!(cell, 13, 17, 3, 5, 10);
        rect!(cell, 13, 17, 2, 2, 11);
        rect!(cell, 15, 9, 2, 6, 7);
        for i in 0..4 {
            rect!(cell, 8 + i * 2, 7 + i, 4, 2, 8);
            rect!(cell, 19 - i, 6 + i, 5, 2, 9);
        }
        for (x, y) in [(5, 16), (24, 10), (21, 25)] {
            rect!(cell, x, y + 1, 3, 1, 10);
            rect!(cell, x + 1, y, 1, 3, 11);
        }
    }

    // Cell 4: enemigo.
    {
        let cell = 4usize;
        for x in [4, 12, 21] {
            bx!(cell, x, 22, 6, 6, 12);
            rect!(cell, x + 1, 26, 3, 1, 14);
        }
        for x in [5, 22] {
            bx!(cell, x, 7, 5, 11, 13);
            rect!(cell, x + 1, 8, 3, 3, 14);
        }
        bx!(cell, 3, 13, 26, 12, 12);
        bx!(cell, 7, 10, 18, 8, 13);
        rect!(cell, 9, 11, 14, 2, 14);
        bx!(cell, 5, 15, 22, 8, 0);
        for x in [9, 19] {
            rect!(cell, x, 17, 4, 3, 14);
            rect!(cell, x + 1, 18, 2, 2, 5);
        }
        rect!(cell, 12, 16, 2, 2, 0);
        rect!(cell, 18, 16, 2, 2, 0);
    }

    // Cell 5: tierra — the ONLY consumer of the seeded noise.
    {
        let cell = 5usize;
        rect!(cell, 0, 0, 32, 32, 1);
        for _ in 0..45 {
            let x = noise(29) as i32;
            let y = 8 + noise(22) as i32;
            let w = 2 + noise(3) as i32;
            let h = 1 + noise(2) as i32;
            let c = [0usize, 2, 3][noise(3) as usize];
            rect!(cell, x, y, w, h, c);
        }
        for x in (0..32).step_by(2) {
            let h = 6 + noise(6) as i32;
            rect!(cell, x, 0, 2, h + 2, 0);
            rect!(cell, x, 0, 2, h, 7);
            rect!(cell, x, 0, 2, h - 3, 8);
            rect!(cell, x, 0, 2, 2 + noise(2) as i32, 9);
            if noise(2) == 1 {
                rect!(cell, x, 0, 2, 1, 10);
            }
        }
    }

    // Cell 6: puerta.
    {
        let cell = 6usize;
        bx!(cell, 4, 8, 24, 22, 2);
        bx!(cell, 7, 4, 18, 12, 3);
        rect!(cell, 6, 10, 20, 18, 3);
        bx!(cell, 9, 8, 14, 21, 7);
        rect!(cell, 11, 10, 10, 18, 6);
        for x in [6, 24] {
            for y in [12, 18, 24] {
                rect!(cell, x, y, 2, 4, 4);
            }
        }
        bx!(cell, 13, 2, 6, 7, 4);
        rect!(cell, 15, 4, 2, 3, 10);
        for x in [11, 15, 19] {
            rect!(cell, x, 15, 2, 3, 9);
        }
        bx!(cell, 2, 27, 28, 4, 2);
        rect!(cell, 4, 28, 24, 1, 4);
    }

    // Cell 7: plataforma.
    {
        let cell = 7usize;
        bx!(cell, 4, 14, 24, 9, 2);
        bx!(cell, 0, 9, 32, 9, 3);
        rect!(cell, 2, 10, 28, 2, 5);
        rect!(cell, 2, 12, 28, 2, 4);
        for x in (3..30).step_by(6) {
            rect!(cell, x, 14, 2, 2, 1);
        }
        for x in [7, 14, 21] {
            rect!(cell, x, 19, 4, 2, 9);
        }
    }

    px
}

/// CRC-32 (IEEE) for PNG chunks, table-free bitwise version
/// (32 chunks total per atlas; clarity over speed).
fn crc32(data: &[u8]) -> u32 {
    let mut crc: u32 = 0xffff_ffff;
    for &byte in data {
        crc ^= byte as u32;
        for _ in 0..8 {
            crc = (crc >> 1) ^ (0xedb8_8320 & (0u32.wrapping_sub(crc & 1)));
        }
    }
    crc ^ 0xffff_ffff
}

fn png_chunk(out: &mut Vec<u8>, tag: &[u8; 4], data: &[u8]) {
    out.extend_from_slice(&(data.len() as u32).to_be_bytes());
    out.extend_from_slice(tag);
    out.extend_from_slice(data);
    let mut crc_data = Vec::with_capacity(4 + data.len());
    crc_data.extend_from_slice(tag);
    crc_data.extend_from_slice(data);
    out.extend_from_slice(&crc32(&crc_data).to_be_bytes());
}

/// Encode RGBA pixels as a PNG (filter 0 per scanline, zlib at
/// best compression — same container shape as generar.py's
/// `png()`; exact IDAT bytes depend on the zlib build and are
/// NOT part of the canonical identity).
pub fn encode_png(rgba: &[u8]) -> Result<Vec<u8>, String> {
    assert_eq!(
        rgba.len(),
        (ATLAS_WIDTH * ATLAS_HEIGHT * 4) as usize,
        "atlas RGBA size mismatch"
    );
    let row_bytes = (ATLAS_WIDTH * 4) as usize;
    let mut scan = Vec::with_capacity((row_bytes + 1) * ATLAS_HEIGHT as usize);
    for row in rgba.chunks(row_bytes) {
        scan.push(0);
        scan.extend_from_slice(row);
    }
    let mut encoder = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::best());
    encoder
        .write_all(&scan)
        .map_err(|e| format!("png zlib encode: {e}"))?;
    let idat = encoder
        .finish()
        .map_err(|e| format!("png zlib finish: {e}"))?;

    let mut out = Vec::new();
    out.extend_from_slice(b"\x89PNG\r\n\x1a\n");
    let mut ihdr = Vec::with_capacity(13);
    ihdr.extend_from_slice(&ATLAS_WIDTH.to_be_bytes());
    ihdr.extend_from_slice(&ATLAS_HEIGHT.to_be_bytes());
    ihdr.extend_from_slice(&[8, 6, 0, 0, 0]);
    png_chunk(&mut out, b"IHDR", &ihdr);
    png_chunk(&mut out, b"IDAT", &idat);
    png_chunk(&mut out, b"IEND", &[]);
    Ok(out)
}

/// Convenience: generated atlas PNG bytes for `seed`.
pub fn atlas_png(seed: u32) -> Result<Vec<u8>, String> {
    encode_png(&atlas_rgba(seed))
}
