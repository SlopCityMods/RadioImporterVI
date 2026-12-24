//! The two hashes GTA VI uses: joaat for text labels, MurmurHash3 for picture names.

pub fn joaat_step(mut h: u32, c: u8) -> u32 {
    h = h.wrapping_add(c as u32);
    h = h.wrapping_add(h << 10);
    h ^ (h >> 6)
}
pub fn joaat_end(mut h: u32) -> u32 {
    h = h.wrapping_add(h << 3);
    h ^= h >> 11;
    h.wrapping_add(h << 15)
}
pub fn joaat(s: &str) -> u32 {
    joaat_end(s.bytes().fold(0, |h, c| joaat_step(h, c.to_ascii_lowercase())))
}

fn mix(mut k: u64) -> u64 {
    k ^= k >> 33;
    k = k.wrapping_mul(0xff51afd7ed558ccd);
    k ^= k >> 33;
    k = k.wrapping_mul(0xc4ceb9fe1a85ec53);
    k ^ (k >> 33)
}
pub fn picture(name: &str) -> u64 {
    let b = name.to_ascii_lowercase().into_bytes();
    let (c1, c2) = (0x87c37b91114253d5u64, 0x4cf5ad432745937fu64);
    let (mut h1, mut h2) = (0u64, 0u64);
    let a = |k: u64| k.wrapping_mul(c1).rotate_left(31).wrapping_mul(c2);
    let z = |k: u64| k.wrapping_mul(c2).rotate_left(33).wrapping_mul(c1);
    let word = |s: &[u8]| s.iter().take(8).enumerate().fold(0u64, |v, (i, c)| v | (*c as u64) << (8 * i));
    let mut blocks = b.chunks_exact(16);
    for p in &mut blocks {
        h1 ^= a(word(p));
        h1 = h1.rotate_left(27).wrapping_add(h2).wrapping_mul(5).wrapping_add(0x52dce729);
        h2 ^= z(word(&p[8..]));
        h2 = h2.rotate_left(31).wrapping_add(h1).wrapping_mul(5).wrapping_add(0x38495ab5);
    }
    let r = blocks.remainder();
    h2 ^= z(word(r.get(8..).unwrap_or(&[])));
    h1 ^= a(word(r));
    h1 ^= b.len() as u64;
    h2 ^= b.len() as u64;
    h1 = h1.wrapping_add(h2);
    h2 = h2.wrapping_add(h1);
    h1 = mix(h1);
    h2 = mix(h2);
    h1.wrapping_add(h2)
}

#[cfg(test)]
mod tests {
    #[test]
    fn known_names() {
        assert_eq!(super::joaat("WEST_COAST_CLASSICS_NAME"), 0x4CCD2013);
        assert_eq!(super::joaat("THE_BEAT_1027_NAME"), 0xF0D8CABC);
        assert_eq!(super::picture("west_coast_classics_tile"), 0x5883FD1ACEBDABFE);
        assert_eq!(super::picture("the_beat_1027_tile"), 0x449BCC561478BFBD);
    }
}
