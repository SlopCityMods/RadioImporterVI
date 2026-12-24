//! Square pictures for the radio wheel.
use ab_glyph::{Font, FontVec, PxScale, ScaleFont};
use image::{imageops, Rgba, RgbaImage};

const SIZE: u32 = 256;

/// Fits a logo of any shape on a square of its own background colour. Empty borders are cut off first.
pub fn square(i: &RgbaImage) -> RgbaImage {
    let corner = *i.get_pixel(0, 0);
    let plain = |p: &Rgba<u8>| if corner[3] < 128 { p[3] < 128 } else { (0..4).all(|k| p[k].abs_diff(corner[k]) < 24) };
    let (mut l, mut t, mut r, mut b) = (i.width(), i.height(), 0, 0);
    for (x, y, _) in i.enumerate_pixels().filter(|p| !plain(p.2)) {
        (l, t, r, b) = (l.min(x), t.min(y), r.max(x + 1), b.max(y + 1));
    }
    if r <= l { (l, t, r, b) = (0, 0, i.width(), i.height()) }
    let bordered = l > 0 && t > 0 && r < i.width() && b < i.height();
    let i = imageops::crop_imm(i, l, t, r - l, b - t).to_image();
    let (w, h) = i.dimensions();
    let k = (if bordered { SIZE - 24 } else { SIZE }) as f32 / w.max(h) as f32;
    let s = imageops::resize(&i, ((w as f32 * k) as u32).max(1), ((h as f32 * k) as u32).max(1), imageops::FilterType::Lanczos3);
    let back = if corner[3] < 128 { Rgba([18, 18, 22, 255]) } else { Rgba([corner[0], corner[1], corner[2], 255]) };
    let mut o = RgbaImage::from_pixel(SIZE, SIZE, back);
    imageops::overlay(&mut o, &s, ((SIZE - s.width()) / 2) as i64, ((SIZE - s.height()) / 2) as i64);
    o
}

const COLOURS: [[u8; 3]; 10] = [[196, 40, 52], [22, 92, 125], [226, 116, 30], [70, 48, 130], [24, 116, 84], [200, 44, 120], [32, 60, 140], [128, 40, 60], [36, 36, 42], [150, 104, 24]];

/// One square of a sheet of white logos on black, on a colour. The sheet is as GTA V stores it: width, height, 1 or 3 (kind of BC compression), blocks of 4 by 4.
pub fn from_sheet(sheet: &[u8], column: u32, row: u32, columns: u32, seed: u32) -> Option<RgbaImage> {
    let n = |i: usize| Some(u32::from_le_bytes(sheet.get(i * 4..i * 4 + 4)?.try_into().ok()?));
    let (w, h, kind) = (n(0)?, n(1)?, n(2)?);
    let (cell, size, skip) = (w / columns, if kind == 1 { 8 } else { 16 }, if kind == 1 { 0 } else { 8 });
    if w > 8192 || h > 8192 || cell < 16 || (column + 1) * cell > w || (row + 1) * cell > h { return None }
    let mut one = image::GrayImage::new(cell, cell);
    for y in 0..cell {
        for x in 0..cell {
            let (sx, sy) = (column * cell + x, row * cell + y);
            let at = 12 + ((sy / 4) * (w / 4) + sx / 4) as usize * size + skip;
            let b = sheet.get(at..at + 8)?;
            let (a, c) = (u16::from_le_bytes([b[0], b[1]]), u16::from_le_bytes([b[2], b[3]]));
            let light = |v: u16| (v >> 5 & 63) as u32 * 255 / 63; // the logos are white: green alone says how light
            let v = match (b[4 + (sy % 4) as usize] >> (sx % 4 * 2) & 3, a > c || kind != 1) {
                (0, _) => light(a), (1, _) => light(c),
                (2, true) => (2 * light(a) + light(c)) / 3, (3, true) => (light(a) + 2 * light(c)) / 3,
                (2, _) => (light(a) + light(c)) / 2, _ => 0,
            };
            one.put_pixel(x, y, image::Luma([v as u8]));
        }
    }
    if one.pixels().all(|p| p[0] < 128) { return None }
    let big = imageops::resize(&one, SIZE - 24, SIZE - 24, imageops::FilterType::CatmullRom);
    let c = COLOURS[seed as usize % COLOURS.len()];
    let mut im = RgbaImage::from_pixel(SIZE, SIZE, Rgba([c[0], c[1], c[2], 255]));
    for (x, y, p) in big.enumerate_pixels() {
        // a little steeper, so the edges stay sharp at twice the size
        let a = ((p[0] as f32 / 255.0 - 0.5) * 1.6 + 0.5).clamp(0.0, 1.0);
        let to = im.get_pixel_mut(x + 12, y + 12);
        for k in 0..3 { to[k] = (to[k] as f32 + (255.0 - to[k] as f32) * a) as u8 }
    }
    Some(im)
}

/// For stations whose game has no picture of them: the name on a colour.
pub fn draw(name: &str, seed: u32) -> RgbaImage {
    let c = COLOURS[seed as usize % COLOURS.len()];
    let mut im = RgbaImage::from_pixel(SIZE, SIZE, Rgba([c[0], c[1], c[2], 255]));
    let windows = std::env::var("WINDIR").unwrap_or("C:\\Windows".into());
    let Some(font) = ["impact.ttf", "arialbd.ttf", "segoeuib.ttf", "arial.ttf"].iter().find_map(|f| FontVec::try_from_vec(std::fs::read(format!("{windows}\\Fonts\\{f}")).ok()?).ok()) else { return im };
    let up = name.to_uppercase();
    let words: Vec<&str> = up.split_whitespace().collect();
    let width = |t: &str, s: f32| { let f = font.as_scaled(PxScale::from(s)); t.chars().map(|c| f.h_advance(f.glyph_id(c))).sum::<f32>() };
    // the way of breaking the name into lines that allows the biggest letters
    let mut best: (f32, Vec<String>) = (0.0, vec![]);
    for cut in 0..1u32 << words.len().saturating_sub(1).min(5) {
        let mut lines = vec![String::new()];
        for (i, w) in words.iter().enumerate() {
            if i > 0 && cut >> (i - 1) & 1 == 1 { lines.push(String::new()) }
            let l = lines.last_mut().unwrap();
            if !l.is_empty() { l.push(' ') }
            l.push_str(w);
        }
        let wide = lines.iter().map(|l| width(l, 100.0)).fold(1.0, f32::max);
        let s = (100.0 * 216.0 / wide).min(200.0 / lines.len() as f32).min(110.0);
        if s > best.0 { best = (s, lines) }
    }
    let (s, lines) = best;
    let f = font.as_scaled(PxScale::from(s));
    let mut y = (SIZE as f32 - s * lines.len() as f32) / 2.0 + f.ascent() + (s - f.height()) / 2.0;
    for l in &lines {
        let mut x = (SIZE as f32 - width(l, s)) / 2.0;
        for ch in l.chars() {
            let id = f.glyph_id(ch);
            if let Some(o) = font.outline_glyph(id.with_scale_and_position(PxScale::from(s), ab_glyph::point(x, y))) {
                let b = o.px_bounds();
                o.draw(|gx, gy, a| {
                    let (px, py) = (gx as i32 + b.min.x as i32, gy as i32 + b.min.y as i32);
                    if (0..SIZE as i32).contains(&px) && (0..SIZE as i32).contains(&py) {
                        let p = im.get_pixel_mut(px as u32, py as u32);
                        for k in 0..3 { p[k] = (p[k] as f32 + (255.0 - p[k] as f32) * a.min(1.0)) as u8 }
                    }
                });
            }
            x += f.h_advance(id);
        }
        y += s;
    }
    im
}
