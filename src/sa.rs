//! GTA San Andreas: scrambled archives of Ogg pieces. A song is its middle plus versions of its start and end, some with the DJ over them.
use crate::{audio, audio::Writer, Dice, Options, Progress};
use anyhow::{bail, Context, Result};
use std::{fs::File, io::Cursor, os::windows::fs::FileExt, path::Path};

const KEY: [u8; 16] = [0xEA, 0x3A, 0xC4, 0xA1, 0x9A, 0xA8, 0x14, 0xF3, 0x48, 0xB0, 0xD7, 0x23, 0x9D, 0xE8, 0xFF, 0xF1];
pub const STATIONS: &[(&str, &str)] = &[
    ("CH", "Playback FM"), ("CO", "K-Rose"), ("CR", "K-DST"), ("DS", "Bounce FM"), ("HC", "SF-UR"), ("MH", "Radio Los Santos"), ("MR", "Radio X"), ("NJ", "CSR 103.9"), ("RE", "K-JAH West"),
    ("RG", "Master Sounds 98.3"), ("TK", "WCTR"),
];

struct Pak {
    file: File,
    tracks: Vec<(u64, u32)>,
}
impl Pak {
    fn open(root: &Path, name: &str) -> Result<Self> {
        let c = root.join("audio/CONFIG");
        let names = std::fs::read(c.join("StrmPaks.dat")).context("audio\\CONFIG\\StrmPaks.dat is missing")?;
        let look = std::fs::read(c.join("TrakLkup.dat")).context("audio\\CONFIG\\TrakLkup.dat is missing")?;
        let i = names.chunks_exact(16).position(|n| n.split(|c| *c == 0).next().unwrap().eq_ignore_ascii_case(name.as_bytes())).context("the station is not in this copy of the game")?;
        let n = |b: &[u8]| u32::from_le_bytes(b.try_into().unwrap());
        let tracks = look.chunks_exact(12).filter(|t| t[0] as usize == i).map(|t| (n(&t[4..8]) as u64, n(&t[8..12]))).collect();
        Ok(Self { file: File::open(root.join("audio/streams").join(name))?, tracks })
    }
    fn ogg(&self, i: usize) -> Result<Vec<u8>> {
        let (at, size) = (self.tracks[i].0 + 8068, self.tracks[i].1 as usize);
        if size > 1 << 28 {
            bail!("a sound in it is damaged");
        }
        let (mut b, mut n) = (vec![0u8; size], 0);
        while n < size {
            let k = self.file.seek_read(&mut b[n..], at + n as u64)?;
            if k == 0 { break }
            n += k;
        }
        b.truncate(n);
        b.iter_mut().enumerate().for_each(|(i, x)| *x ^= KEY[(at as usize + i) & 15]);
        if !b.starts_with(b"OggS") {
            bail!("a sound in it is damaged or changed by a mod");
        }
        Ok(b)
    }
    fn seconds(&self, i: usize) -> Result<f64> {
        let b = self.ogg(i)?;
        let id = b.windows(7).take(300).position(|w| w == b"\x01vorbis").context("a sound in it is not Vorbis")?;
        let last = b.windows(4).rposition(|w| w == b"OggS").unwrap();
        let rate = u32::from_le_bytes(b.get(id + 12..id + 16).context("damaged")?.try_into()?);
        Ok(u64::from_le_bytes(b.get(last + 6..last + 14).context("damaged")?.try_into()?) as f64 / rate.max(1) as f64)
    }
}

#[derive(Debug, PartialEq)]
pub struct Piece {
    pub middle: usize,
    pub starts: Vec<usize>,
    pub ends: Vec<usize>,
}
/// Sorts a station's pieces: DJ lines first, then for each song its middle, the versions of its start, the versions of its end.
/// Versions of the same thing are equally long.
pub fn arrange(secs: &[f64]) -> (Vec<usize>, Vec<Piece>) {
    let long = |i: usize| secs[i] > 60.0;
    let first = (0..secs.len()).find(|i| secs[*i] > 75.0).unwrap_or(secs.len());
    let (mut songs, mut i) = (vec![], first);
    while i < secs.len() {
        let mut p = Piece { middle: i, starts: vec![], ends: vec![] };
        i += 1;
        for g in 0..2 {
            let from = i;
            while i < secs.len() && !long(i) && (secs[i] - secs[from]).abs() < 0.3 && i - from < 3 {
                if g == 0 { p.starts.push(i) } else { p.ends.push(i) }
                i += 1;
            }
        }
        while i < secs.len() && !long(i) { i += 1 }
        songs.push(p);
    }
    ((0..first).collect(), songs)
}

pub fn build(root: &Path, pak: &str, seed: u32, o: Options, path: &Path, progress: Progress) -> Result<(f64, f32)> {
    let p = Pak::open(root, pak)?;
    let mut dice = Dice(seed as u64);
    let secs = (0..p.tracks.len()).map(|i| if progress(0.0) { p.seconds(i) } else { bail!("stopped") }).collect::<Result<Vec<_>>>()?;
    let mut list: Vec<(bool, usize)> = vec![]; // (an advert?, piece)
    let ads = if o.adverts { Pak::open(root, "ADVERTS").ok() } else { None };
    let mut spots: Vec<usize> = (0..ads.as_ref().map_or(0, |a| a.tracks.len())).collect();
    dice.shuffle(&mut spots);
    if pak == "TK" {
        let mut shows = 0;
        for i in 0..secs.len() {
            if secs[i] > 40.0 {
                shows += 1;
                if shows % 2 == 0 { list.extend(spots.pop().map(|s| (true, s))) }
            }
            if o.dj || secs[i] > 40.0 { list.push((false, i)) }
        }
    } else {
        let (mut talk, mut songs) = arrange(&secs);
        dice.shuffle(&mut talk);
        dice.shuffle(&mut songs);
        for (n, s) in songs.iter().enumerate() {
            if n % 3 == 2 { list.extend(spots.pop().map(|s| (true, s))) }
            if o.dj { list.extend(talk.pop().map(|t| (false, t))) }
            if !s.starts.is_empty() { list.push((false, s.starts[dice.next(s.starts.len())])) }
            list.push((false, s.middle));
            if !s.ends.is_empty() { list.push((false, s.ends[dice.next(s.ends.len())])) }
        }
    }
    let mut w: Option<Writer> = None;
    let count = list.len() as f32;
    for (n, (ad, i)) in list.into_iter().enumerate() {
        let ogg = if ad { ads.as_ref().unwrap().ogg(i)? } else { p.ogg(i)? };
        let (mut v, mut rate) = (vec![], 0);
        audio::decode(Box::new(Cursor::new(ogg)), Some("ogg"), &mut |s, r, _| {
            rate = r;
            v.extend_from_slice(s);
            Ok(progress(n as f32 / count))
        })?;
        if w.is_none() { w = Some(Writer::new(path, rate)?) }
        w.as_mut().unwrap().add(&v, rate)?;
    }
    w.context("no sounds were found")?.finish()
}
