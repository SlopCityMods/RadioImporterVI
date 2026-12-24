//! GTA IV and its episodes: encrypted RPF archives of ADPCM songs, titles in the game's text, logos in its textures.
use crate::{audio::Ima, audio::Writer, hash, Dice, Options, Progress, Song};
use aes::cipher::{generic_array::GenericArray, BlockDecrypt, KeyInit};
use anyhow::{bail, Context, Result};
use image::RgbaImage;
use sha1::{Digest, Sha1};
use std::{collections::HashMap, fs::File, io::Read, os::windows::fs::FileExt, path::Path};

const KEY_SHA1: [u8; 20] = [0xde, 0xa3, 0x75, 0xef, 0x1e, 0x6e, 0xf2, 0x22, 0x3a, 0x12, 0x21, 0xc2, 0xc5, 0x75, 0xc4, 0x7b, 0xf1, 0x7e, 0xfa, 0x5e];
const TITLE_STATE: u32 = 0x59e593b2; // hash state of the text key every song title starts with; the song's number follows
const MARK: u32 = 0xA6D93246; // "a song starts here" inside a sound file

/// Archive, name on the dial, logo texture.
pub const STATIONS: &[(&str, &str, &str)] = &[
    ("radio_afro_beat", "IF99", "if99_col"), ("radio_babylon", "Tuff Gong Radio", "tuffgong_col"), ("radio_beat_95", "The Beat 102.7", "beat_col"), ("radio_bobby_konders", "Massive B", "massiveb_col"),
    ("radio_classical_ambient", "The Journey", "thejourney_col"), ("radio_dance_mix", "Electro-Choc", "electrochoc_col"), ("radio_dance_rock", "Radio Broker", "radiobroker_col"), ("radio_fusion_fm", "Fusion FM", "fusion_col"),
    ("radio_hardcore", "LCHC", "lchc_col"), ("radio_jazz_nation", "Jazz Nation Radio", "jnr_col"), ("radio_k109_the_studio", "K109 The Studio", "k109_col"), ("radio_lazlow", "Integrity 2.0", "integrity_col"),
    ("radio_liberty_rock", "Liberty Rock Radio", "lrr_col"), ("radio_meditation", "Self-Actualization FM", "selfactualizationfm_col"), ("radio_ny_classics", "The Classics 104.1", "theclassics_col"), ("radio_plr", "Public Liberty Radio", "plr_col"),
    ("radio_ramjamfm", "RamJam FM", "ramjamfm_col"), ("radio_san_juan_sounds", "San Juan Sounds", "sanjuan_col"), ("radio_the_vibe", "The Vibe 98.8", "thevibe_col"), ("radio_vcfm", "Vice City FM", "vicecityfm_col"),
    ("radio_vladivostok", "Vladivostok FM", "vladivostok_col"), ("radio_wktt", "WKTT Radio", "wktt_col"),
    // the "Vice City Nextgen" conversion
    ("radio_emotion", "Emotion 98.3", "emotion_col"), ("radio_espant", "Radio Espantoso", "espant_col"), ("radio_fever", "Fever 105", "fever_col"), ("radio_flash", "Flash FM", "flash_col"), ("radio_kchat", "K-Chat", "kchat_col"),
    ("radio_vcpr", "VCPR", "vcpr_col"), ("radio_vrock", "V-Rock", "vrock_col"), ("radio_wave103", "Wave 103", "wave103_col"), ("radio_wildstyle", "Wildstyle", "wildstyle_col"),
];

fn u32_at(b: &[u8], o: usize) -> u32 {
    b.get(o..o + 4).map_or(0, |v| u32::from_le_bytes(v.try_into().unwrap()))
}

fn find_key(root: &Path) -> Result<[u8; 32]> {
    let exe = std::fs::read(root.join("GTAIV.exe")).context("GTAIV.exe is not in the game's folder")?;
    for k in exe.chunks_exact(4).enumerate().filter_map(|(i, _)| exe.get(i * 4..i * 4 + 32)) {
        if k[0] == k[1] && k[1] == k[2] {
            continue;
        }
        if Sha1::digest(k)[..] == KEY_SHA1 {
            return Ok(k.try_into().unwrap());
        }
    }
    bail!("this version of GTAIV.exe is not one it can read archives with")
}

pub struct Archive {
    file: File,
    pub entries: Vec<(u64, u64)>, // where, how long
}
impl Archive {
    pub fn open(root: &Path, name: &str) -> Result<Self> {
        let file = File::open(root.join("pc/audio/sfx").join(format!("{name}.rpf")))?;
        let mut h = [0u8; 20];
        file.seek_read(&mut h, 0)?;
        if &h[..4] != b"RPF3" {
            bail!("{name}.rpf is not a GTA IV archive, or it is damaged");
        }
        let (size, count) = (u32_at(&h, 4) as usize, u32_at(&h, 8) as usize);
        if size > 1 << 24 || count * 16 > size {
            bail!("{name}.rpf is damaged");
        }
        let mut t = vec![0u8; size];
        read_at(&file, &mut t, 2048)?;
        if u32_at(&h, 16) != 0 {
            let aes = aes::Aes256::new(GenericArray::from_slice(&find_key(root)?));
            for b in t.chunks_exact_mut(16) {
                for _ in 0..16 {
                    aes.decrypt_block(GenericArray::from_mut_slice(b));
                }
            }
        }
        let len = file.metadata()?.len();
        let entries: Vec<_> = (0..count).map(|i| (u32_at(&t, i * 16 + 4), u32_at(&t, i * 16 + 8))).filter(|e| e.1 & 0x8000_0000 == 0).map(|e| ((e.1 & 0x7fff_ff00) as u64, e.0 as u64)).collect();
        if entries.iter().any(|e| e.0 + e.1 > len) {
            bail!("{name}.rpf is damaged");
        }
        Ok(Self { file, entries })
    }
}
fn read_at(f: &File, b: &mut [u8], mut at: u64) -> Result<()> {
    let mut n = 0;
    while n < b.len() {
        let k = f.seek_read(&mut b[n..], at)?;
        if k == 0 {
            bail!("the file ends too early");
        }
        n += k;
        at += k as u64;
    }
    Ok(())
}

/// One sound in an archive.
pub struct Clip {
    at: u64,
    blocks: u32,
    block: u32,
    header: u32,
    channels: usize,
    pub rate: u32,
    pub seconds: f64,
    pub marks: Vec<(f64, u32)>, // second, song number
}
impl Clip {
    /// None for the banks of loose words, which are not sounds of their own.
    pub fn read(a: &Archive, i: usize) -> Result<Option<Clip>> {
        let (at, size) = a.entries[i];
        let mut q = [0u8; 256];
        if size < 4096 {
            return Ok(None);
        }
        read_at(&a.file, &mut q, at)?;
        let (blocks, block, channels, header) = (u32_at(&q, 8), u32_at(&q, 12), u32_at(&q, 0x24) as usize, u32_at(&q, 0x2c));
        if u32_at(&q, 0x14) != 0x30 || blocks == 0 || !(1..=2).contains(&channels) || header as u64 > size || block < 0x1000 || header as u64 + (blocks as u64 - 1) * block as u64 >= size {
            return Ok(None);
        }
        let info = 0x30 + channels * 16;
        let (frames, rate) = (u32_at(&q, info + 0x10), u32_at(&q, info + 0x18) & 0xffff);
        if !(8000..=48000).contains(&rate) {
            return Ok(None);
        }
        let mut h = vec![0u8; header as usize];
        read_at(&a.file, &mut h, at)?;
        let mut marks: Vec<(f64, u32)> = (0..h.len().saturating_sub(16)).filter(|o| u32_at(&h, *o) == MARK).map(|o| (u32_at(&h, o + 12) as f64 / 1000.0, f32::from_bits(u32_at(&h, o + 4)) as u32)).collect();
        marks.sort_by(|a, b| a.0.total_cmp(&b.0));
        marks.dedup();
        Ok(Some(Clip { at, blocks, block, header, channels, rate, seconds: frames as f64 / rate as f64, marks }))
    }
    /// Hands over the sound block by block, as stereo.
    pub fn play(&self, a: &Archive, each: &mut dyn FnMut(&[i16]) -> Result<bool>) -> Result<()> {
        let mut state = [Ima::default(); 2];
        let end = a.entries.iter().find(|e| e.0 == self.at).map_or(0, |e| e.0 + e.1);
        for b in 0..self.blocks as u64 {
            let at = self.at + self.header as u64 + b * self.block as u64;
            let mut d = vec![0u8; (self.block as u64).min(end - at) as usize];
            read_at(&a.file, &mut d, at)?;
            let mut ch: Vec<Vec<i16>> = vec![];
            for c in 0..self.channels {
                let r = 0x18 + c * 16;
                let (start, count, frames) = (u32_at(&d, r) as usize, u32_at(&d, r + 4) as usize, u32_at(&d, r + 12) as usize);
                let s = d.get(0x800 + start * 0x800..(0x800 + (start + count) * 0x800).min(d.len())).context("a sound in it is damaged")?;
                let mut o = Vec::with_capacity(s.len() * 2);
                for x in s {
                    o.push(state[c].decode(x & 15));
                    o.push(state[c].decode(x >> 4));
                }
                o.truncate(frames);
                ch.push(o);
            }
            let n = ch.iter().map(|c| c.len()).min().unwrap_or(0);
            let (l, r) = (&ch[0], &ch[self.channels - 1]);
            let v: Vec<i16> = (0..n).flat_map(|i| [l[i], r[i]]).collect();
            if !each(&v)? {
                bail!("stopped");
            }
        }
        Ok(())
    }
}

/// Song number -> (title, artist), from the game's English text.
pub fn titles(root: &Path) -> HashMap<u32, (String, String)> {
    let mut out = HashMap::new();
    let Ok(g) = std::fs::read(root.join("common/text/american.gxt")) else { return out };
    let mut lines: HashMap<u32, usize> = HashMap::new();
    for t in 0..(u32_at(&g, 8) as usize / 12).min(1000) {
        let (name, off) = (g.get(12 + t * 12..20 + t * 12).unwrap_or(&[]), u32_at(&g, 20 + t * 12) as usize);
        let o = if name.starts_with(b"MAIN\0") { off } else { off + 8 };
        let size = u32_at(&g, o + 4) as usize;
        if size > g.len() {
            continue;
        }
        for k in 0..size / 8 {
            lines.insert(u32_at(&g, o + 12 + k * 8), o + 8 + size + 8 + u32_at(&g, o + 8 + k * 8) as usize);
        }
    }
    for n in 1..5000u32 {
        let h = hash::joaat_end(n.to_string().bytes().fold(TITLE_STATE, hash::joaat_step));
        let Some(at) = lines.get(&h) else { continue };
        let text = String::from_utf16_lossy(&g.get(*at..).unwrap_or(&[]).chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).take_while(|c| *c != 0).take(300).collect::<Vec<_>>());
        let Some((_, song)) = text.split_once("Spotted ") else { continue };
        let (artist, title) = song.split_once(": ").unwrap_or(("", song));
        out.insert(n, (title.trim().to_string(), artist.trim().to_string()));
    }
    out
}

pub fn build(root: &Path, rpf: &str, seed: u32, o: Options, path: &Path, progress: Progress) -> Result<(Vec<Song>, f64, f32)> {
    let a = Archive::open(root, rpf)?;
    let names = titles(root);
    let mut clips = vec![];
    for i in 0..a.entries.len() {
        clips.extend(Clip::read(&a, i)?);
    }
    let mut dice = Dice(seed as u64);
    // a station is one long show, or loose songs with clips of the DJ to go between them
    let list: Vec<Clip> = if let Some(i) = clips.iter().position(|c| c.marks.len() >= 3) {
        vec![clips.swap_remove(i)]
    } else {
        let marked = clips.iter().filter(|c| !c.marks.is_empty()).count() >= 3;
        let (mut songs, mut talk): (Vec<_>, Vec<_>) = clips.into_iter().partition(|c| if marked { !c.marks.is_empty() } else { c.seconds > 90.0 });
        talk.retain(|c| c.seconds > 1.0 && c.seconds < 90.0);
        dice.shuffle(&mut songs);
        dice.shuffle(&mut talk);
        if !o.dj {
            talk.clear();
        }
        let every = talk.len() as f32 / songs.len().max(1) as f32; // spreads all of them over the songs, at most three at once
        let (mut talk, mut due, mut list) = (talk.into_iter(), 0.0f32, vec![]);
        for s in songs {
            due += every.min(3.0);
            while due >= 1.0 {
                list.extend(talk.next());
                due -= 1.0;
            }
            list.push(s);
        }
        list
    };
    if list.is_empty() {
        bail!("no songs were found in {rpf}.rpf");
    }
    let ads = if o.adverts && list.len() > 1 { Archive::open(root, "radio_adverts").ok() } else { None };
    let mut spots = vec![];
    if let Some(r) = &ads {
        for i in 0..r.entries.len() {
            spots.extend(Clip::read(r, i)?.filter(|c| (8.0..90.0).contains(&c.seconds)));
        }
        dice.shuffle(&mut spots);
    }
    let rate = list.iter().max_by(|a, b| a.seconds.total_cmp(&b.seconds)).unwrap().rate;
    let total: f64 = list.iter().map(|c| c.seconds).sum();
    let (mut w, mut songs, mut done, mut since) = (Writer::new(path, rate)?, vec![], 0f64, 0);
    for c in &list {
        let long = !c.marks.is_empty() || c.seconds > 90.0;
        if long && since == 3 {
            since = 0;
            if let (Some(r), Some(s)) = (&ads, spots.pop()) {
                emit(&s, r, &mut w, &mut |_| true)?;
            }
        }
        since += long as i32;
        let begin = w.seconds();
        for (i, m) in c.marks.iter().filter(|m| names.contains_key(&m.1)).enumerate() {
            let (title, artist) = names[&m.1].clone();
            songs.push(Song { at: if i == 0 { begin } else { begin + m.0 }, title, artist });
        }
        emit(c, &a, &mut w, &mut |s| progress(((done + s) / total) as f32))?;
        done += c.seconds;
    }
    let (seconds, gain) = w.finish()?;
    songs.dedup_by(|b, a| a.title == b.title && a.artist == b.artist);
    Ok((songs, seconds, gain))
}
fn emit(c: &Clip, a: &Archive, w: &mut Writer, tell: &mut dyn FnMut(f64) -> bool) -> Result<()> {
    // sounds of another rate are converted whole, so that no seams are heard
    let (mut whole, mut n) = (vec![], 0usize);
    c.play(a, &mut |v| {
        n += v.len() / 2;
        if c.rate == w.rate { w.add(v, c.rate)? } else { whole.extend_from_slice(v) }
        Ok(tell(n as f64 / c.rate as f64))
    })?;
    if whole.is_empty() { Ok(()) } else { w.add(&whole, c.rate) }
}

/// A station's own logo.
pub fn logo(root: &Path, texture: &str) -> Option<RgbaImage> {
    // the second file came with the episodes
    ["radio_hud_colored", "radio_hud_colored_eflc"].iter().filter(|_| !texture.is_empty()).find_map(|f| in_file(&root.join(format!("pc/textures/{f}.wtd")), texture))
}
fn in_file(file: &Path, texture: &str) -> Option<RgbaImage> {
    let d = std::fs::read(file).ok()?;
    let fl = u32_at(&d, 8) as usize;
    let virt = (fl & 0x7ff) << (((fl >> 11) & 0xf) + 8);
    let mut u = vec![];
    flate2::read::ZlibDecoder::new(d.get(12..)?).take(1 << 26).read_to_end(&mut u).ok()?;
    let p = |o: usize| (u32_at(&u, o) & 0x0fff_ffff) as usize;
    let list = p(0x18);
    for i in 0..u16::from_le_bytes(u.get(0x14..0x16)?.try_into().ok()?) as usize {
        let t = p(list + i * 4);
        let name: String = u.get(p(t + 0x14)..)?.iter().take_while(|c| **c != 0).take(80).map(|c| *c as char).collect();
        if name.trim_start_matches("pack:/").trim_end_matches(".dds") == texture && u.get(t + 0x20..t + 0x24)? == b"DXT1" {
            let wh = u32_at(&u, t + 0x1c);
            let (w, h) = (wh & 0xffff, wh >> 16);
            return dxt1(u.get(virt + p(t + 0x48)..)?, w, h);
        }
    }
    None
}
fn dxt1(d: &[u8], w: u32, h: u32) -> Option<RgbaImage> {
    if w == 0 || h == 0 || w > 4096 || h > 4096 || d.len() < (w * h / 2) as usize {
        return None;
    }
    let mut im = RgbaImage::new(w, h);
    let rgb = |c: u16| [(c >> 11) as u32 * 255 / 31, (c >> 5 & 63) as u32 * 255 / 63, (c & 31) as u32 * 255 / 31];
    for (n, b) in d.chunks_exact(8).take((w / 4 * (h / 4)) as usize).enumerate() {
        let (c0, c1) = (u16::from_le_bytes([b[0], b[1]]), u16::from_le_bytes([b[2], b[3]]));
        let (a, z) = (rgb(c0), rgb(c1));
        let blend = |x: u32, y: u32| [0, 1, 2].map(|i| (a[i] * x + z[i] * y) / (x + y));
        let pal = if c0 > c1 { [a, z, blend(2, 1), blend(1, 2)] } else { [a, z, blend(1, 1), [0; 3]] };
        let bits = u32_at(b, 4);
        for k in 0..16u32 {
            let c = pal[(bits >> (k * 2) & 3) as usize];
            im.put_pixel(n as u32 % (w / 4) * 4 + k % 4, n as u32 / (w / 4) * 4 + k / 4, image::Rgba([c[0] as u8, c[1] as u8, c[2] as u8, 255]));
        }
    }
    Some(im)
}
