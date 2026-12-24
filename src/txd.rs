//! Station logos of GTA III, Vice City and San Andreas: in their menus' picture files (RenderWare .txd), and for GTA III on its billboards.
use crate::logo;
use image::{imageops, Rgba, RgbaImage};
use std::{io::{Read, Seek, SeekFrom}, path::Path};

/// Station (as in its id), picture in the menus.
const MENU: &[(&str, &str)] = &[
    ("vc-wildstyle", "wildstyle"), ("vc-flash-fm", "flash"), ("vc-k-chat", "kchat"), ("vc-fever-105", "fever"), ("vc-v-rock", "vrock"), ("vc-vcpr", "vcpr"), ("vc-radio-espantoso", "espantoso"), ("vc-emotion-98-3", "emotion"), ("vc-wave-103", "wave103"),
    ("sa-playback-fm", "radio_playback"), ("sa-k-rose", "radio_krose"), ("sa-k-dst", "radio_kdst"), ("sa-bounce-fm", "radio_bounce"), ("sa-sf-ur", "radio_sfur"), ("sa-radio-los-santos", "radio_rls"), ("sa-radio-x", "radio_radiox"),
    ("sa-csr-103-9", "radio_csr"), ("sa-k-jah-west", "radio_kjah"), ("sa-master-sounds-98-3", "radio_mastersounds"), ("sa-wctr", "radio_wctr"),
    ("iii-head-radio", "fe_radio1"), ("iii-double-clef-fm", "fe_radio2"), ("iii-k-jah", "fe_radio3"), ("iii-rise-fm", "fe_radio4"), ("iii-lips-106", "fe_radio5"), ("iii-game-radio", "fe_radio6"), ("iii-msx-fm", "fe_radio7"), ("iii-flashback-fm", "fe_radio8"), ("iii-chatterbox", "fe_radio9"),
];
/// GTA III: station, file inside gta3.img, picture in it.
const BILLBOARDS: &[(&str, &str, &str)] = &[
    ("iii-head-radio", "indradio.txd", "headsign_128"), ("iii-double-clef-fm", "postersub.txd", "doubleclef"), ("iii-rise-fm", "comseroadbits.txd", "rise"), ("iii-lips-106", "combroadwy2.txd", "lipslit"),
    ("iii-msx-fm", "combroadwy2.txd", "msxfm"), ("iii-flashback-fm", "combroadwy2.txd", "flashback"), ("iii-chatterbox", "postersub.txd", "chatterbox"),
];

pub fn logo(root: &Path, id: &str) -> Option<RgbaImage> {
    if let Some(name) = MENU.iter().find(|m| m.0 == id).map(|m| m.1) {
        for f in ["fronten1.txd", "fronten2.txd", "frontend.txd"] {
            let Ok(d) = std::fs::read(root.join("models").join(f)) else { continue };
            if let Some(i) = picture(&d, name) { return Some(logo::square(&i)) }
        }
    }
    let (_, file, name) = BILLBOARDS.iter().find(|b| b.0 == id)?;
    // a billboard fills its picture to the edge
    picture(&from_img(root, file)?, name).map(|i| imageops::resize(&i, 256, 256, imageops::FilterType::CatmullRom))
}

/// A file out of models\gta3.img, by the list in gta3.dir.
fn from_img(root: &Path, file: &str) -> Option<Vec<u8>> {
    let dir = std::fs::read(root.join("models/gta3.dir")).ok()?;
    let e = dir.chunks_exact(32).find(|e| text(&e[8..]).eq_ignore_ascii_case(file))?;
    let mut f = std::fs::File::open(root.join("models/gta3.img")).ok()?;
    f.seek(SeekFrom::Start(n32(e, 0)? as u64 * 2048)).ok()?;
    let mut d = vec![];
    f.take((n32(e, 4)? as u64 * 2048).min(64 << 20)).read_to_end(&mut d).ok()?;
    Some(d)
}
fn n32(b: &[u8], o: usize) -> Option<u32> { Some(u32::from_le_bytes(b.get(o..o + 4)?.try_into().ok()?)) }
fn n16(b: &[u8], o: usize) -> Option<u16> { Some(u16::from_le_bytes(b.get(o..o + 2)?.try_into().ok()?)) }
fn text(b: &[u8]) -> String { b.iter().take(24).take_while(|c| **c != 0).map(|c| *c as char).collect() }

/// One picture out of a .txd.
pub fn picture(d: &[u8], name: &str) -> Option<RgbaImage> {
    let end = d.len().min(12 + n32(d, 4)? as usize);
    if n32(d, 0)? != 0x16 { return None }
    let mut o = 12;
    while o + 24 <= end {
        let (kind, long) = (n32(d, o)?, n32(d, o + 4)? as usize);
        // a texture holds one part with everything in it
        if kind == 0x15 && n32(d, o + 12)? == 1 {
            let t = d.get(o + 24..(o + 12 + long).min(end))?;
            if text(t.get(8..)?).eq_ignore_ascii_case(name) { return decode(t) }
        }
        o = o.checked_add(12 + long)?;
    }
    None
}
fn decode(t: &[u8]) -> Option<RgbaImage> {
    let (platform, raster, extra) = (n32(t, 0)?, n32(t, 72)?, t.get(76..80)?);
    let (w, h, depth, last) = (n16(t, 80)? as u32, n16(t, 82)? as u32, *t.get(84)?, *t.get(87)?);
    if !(8..=9).contains(&platform) || w == 0 || h == 0 || w > 4096 || h > 4096 { return None }
    let kind = if platform == 9 { match extra { b"DXT1" => 1, b"DXT3" => 3, b"DXT5" => 5, _ => 0 } } else { last };
    let palette = match raster & 0x6000 { 0 => None, 0x2000 => Some(t.get(88..88 + 1024)?), _ => return None };
    let d = t.get(88 + palette.map_or(0, |p| p.len()) + 4..)?;
    if kind != 0 { return blocks(d, w, h, kind) }
    let alpha = raster & 0xf00 == 0x500 || raster & 0xf00 == 0x100 || raster & 0xf00 == 0x300;
    let mut im = RgbaImage::new(w, h);
    for (i, p) in im.pixels_mut().enumerate() {
        *p = match (palette, depth) {
            (Some(c), _) => { let k = *d.get(i)? as usize * 4; Rgba([c[k], c[k + 1], c[k + 2], if alpha { c[k + 3] } else { 255 }]) }
            (None, 32) => { let c = d.get(i * 4..i * 4 + 4)?; Rgba([c[2], c[1], c[0], if alpha { c[3] } else { 255 }]) }
            (None, 16) => {
                let v = n16(d, i * 2)? as u32;
                let s = |shift: u32, bits: u32| ((v >> shift & ((1 << bits) - 1)) * 255 / ((1 << bits) - 1)) as u8;
                match raster & 0xf00 { 0x100 => Rgba([s(10, 5), s(5, 5), s(0, 5), s(15, 1)]), 0x300 => Rgba([s(8, 4), s(4, 4), s(0, 4), s(12, 4)]), 0x200 => Rgba([s(11, 5), s(5, 6), s(0, 5), 255]), _ => return None }
            }
            _ => return None,
        };
    }
    Some(im)
}
fn blocks(d: &[u8], w: u32, h: u32, kind: u8) -> Option<RgbaImage> {
    let size = match kind { 1 => 8, 3 | 5 => 16, _ => return None };
    let mut im = RgbaImage::new(w, h);
    let across = (w + 3) / 4;
    for (x, y, p) in im.enumerate_pixels_mut() {
        let b = d.get(((y / 4 * across + x / 4) as usize * size)..)?.get(..size)?;
        let (k, c) = ((y % 4 * 4 + x % 4) as usize, &b[size - 8..]);
        let (c0, c1) = (n16(c, 0)?, n16(c, 2)?);
        let rgb = |v: u16| [(v >> 11) as u32 * 255 / 31, (v >> 5 & 63) as u32 * 255 / 63, (v & 31) as u32 * 255 / 31];
        let (a, z) = (rgb(c0), rgb(c1));
        let mix = |m: u32, n: u32| [0, 1, 2].map(|i| (a[i] * m + z[i] * n) / (m + n));
        let which = n32(c, 4)? >> (k * 2) & 3;
        let four = kind != 1 || c0 > c1;
        let v = match which { 0 => a, 1 => z, 2 => if four { mix(2, 1) } else { mix(1, 1) }, _ => if four { mix(1, 2) } else { [0; 3] } };
        let alpha = match kind {
            1 => if !four && which == 3 { 0 } else { 255 },
            3 => (b[k / 2] >> (k % 2 * 4) & 15) as u32 * 17,
            _ => {
                let (p, q) = (b[0] as u32, b[1] as u32);
                let bits = (0..6).fold(0u64, |s, i| s | (b[2 + i] as u64) << (i * 8)) >> (k * 3) & 7;
                match (bits as u32, p > q) { (0, _) => p, (1, _) => q, (n, true) => (p * (8 - n) + q * (n - 1)) / 7, (6, _) => 0, (7, _) => 255, (n, _) => (p * (6 - n) + q * (n - 1)) / 5 }
            }
        };
        *p = Rgba([v[0] as u8, v[1] as u8, v[2] as u8, alpha as u8]);
    }
    Some(im)
}
