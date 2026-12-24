//! Reading audio files, and writing the show as an IMA ADPCM wav (a quarter of the size of plain sound, playable anywhere).
use anyhow::{bail, Context, Result};
use std::fs::File;
use std::io::{BufWriter, Seek, SeekFrom, Write};
use std::path::Path;
use symphonia::core::{
    audio::SampleBuffer, codecs::DecoderOptions, errors::Error, formats::FormatOptions, io::MediaSource, io::MediaSourceStream, meta::MetadataOptions, meta::StandardTagKey, probe::Hint,
};

pub const STEP: [i32; 89] = [
    7, 8, 9, 10, 11, 12, 13, 14, 16, 17, 19, 21, 23, 25, 28, 31, 34, 37, 41, 45, 50, 55, 60, 66, 73, 80, 88, 97, 107, 118, 130, 143, 157, 173, 190, 209, 230, 253, 279, 307, 337, 371, 408, 449, 494,
    544, 598, 658, 724, 796, 876, 963, 1060, 1166, 1282, 1411, 1552, 1707, 1878, 2066, 2272, 2499, 2749, 3024, 3327, 3660, 4026, 4428, 4871, 5358, 5894, 6484, 7132, 7845, 8630, 9493, 10442, 11487,
    12635, 13899, 15289, 16818, 18500, 20350, 22385, 24623, 27086, 29794, 32767,
];
const MOVE: [i32; 8] = [-1, -1, -1, -1, 2, 4, 6, 8];

/// One channel's ADPCM state.
#[derive(Clone, Copy, Default)]
pub struct Ima {
    pub value: i32,
    pub index: i32,
}
impl Ima {
    pub fn decode(&mut self, n: u8) -> i16 {
        let step = STEP[self.index as usize];
        let mut d = step >> 3;
        if n & 1 != 0 { d += step >> 2 }
        if n & 2 != 0 { d += step >> 1 }
        if n & 4 != 0 { d += step }
        self.value = (if n & 8 != 0 { self.value - d } else { self.value + d }).clamp(-32768, 32767);
        self.index = (self.index + MOVE[(n & 7) as usize]).clamp(0, 88);
        self.value as i16
    }
    fn encode(&mut self, s: i16) -> u8 {
        let step = STEP[self.index as usize];
        let d = s as i32 - self.value;
        let n = (((d.abs() * 8 / step) >> 1).min(7) | if d < 0 { 8 } else { 0 }) as u8;
        self.decode(n);
        n
    }
}

const BLOCK: usize = 2048; // bytes, both channels
const PER_BLOCK: usize = (BLOCK / 8 - 1) * 8 + 1;

/// Writes a stereo show. Clips of another rate are converted to the show's.
pub struct Writer {
    out: BufWriter<File>,
    pub rate: u32,
    pending: Vec<i16>,
    state: [Ima; 2],
    blocks: u32,
    given: u64, // frames handed in so far
    energy: f64,
}
impl Writer {
    pub fn new(path: &Path, rate: u32) -> Result<Self> {
        let mut out = BufWriter::with_capacity(1 << 20, File::create(path).with_context(|| format!("cannot write {}", path.display()))?);
        out.write_all(&[0; 60])?;
        Ok(Self { out, rate, pending: vec![], state: Default::default(), blocks: 0, given: 0, energy: 0.0 })
    }
    pub fn seconds(&self) -> f64 {
        self.given as f64 / self.rate as f64
    }
    /// `pcm` is interleaved stereo.
    pub fn add(&mut self, pcm: &[i16], rate: u32) -> Result<()> {
        if rate == self.rate {
            return self.push(pcm);
        }
        let v = resample(pcm, rate, self.rate);
        self.push(&v)
    }
    fn push(&mut self, pcm: &[i16]) -> Result<()> {
        self.given += pcm.len() as u64 / 2;
        self.energy += pcm.iter().map(|s| (*s as f64).powi(2)).sum::<f64>();
        self.pending.extend_from_slice(pcm);
        let whole = self.pending.len() / (PER_BLOCK * 2);
        let used = whole * PER_BLOCK * 2;
        let v = std::mem::take(&mut self.pending);
        for b in v[..used].chunks_exact(PER_BLOCK * 2) {
            self.block(b)?;
        }
        self.pending = v[used..].to_vec();
        Ok(())
    }
    fn block(&mut self, b: &[i16]) -> Result<()> {
        let mut o = [0u8; BLOCK];
        for c in 0..2 {
            let st = &mut self.state[c];
            st.value = b[c] as i32;
            o[c * 4..c * 4 + 2].copy_from_slice(&b[c].to_le_bytes());
            o[c * 4 + 2] = st.index as u8;
            for i in 0..PER_BLOCK - 1 {
                let n = st.encode(b[(i + 1) * 2 + c]);
                o[8 + i / 8 * 8 + c * 4 + (i % 8) / 2] |= n << ((i & 1) * 4);
            }
        }
        self.out.write_all(&o)?;
        self.blocks += 1;
        Ok(())
    }
    /// Finishes the file. Gives its length in seconds and how much to turn it down to match other stations.
    pub fn finish(mut self) -> Result<(f64, f32)> {
        if !self.pending.is_empty() {
            let mut b = std::mem::take(&mut self.pending);
            b.resize(PER_BLOCK * 2, 0);
            self.block(&b)?;
        }
        if self.blocks == 0 {
            bail!("there was no sound in it");
        }
        let data = self.blocks as u64 * BLOCK as u64;
        if data > u32::MAX as u64 - 100 {
            bail!("the station is too long");
        }
        let mut h = Vec::with_capacity(60);
        let u32s = |h: &mut Vec<u8>, v: u32| h.extend(v.to_le_bytes());
        let u16s = |h: &mut Vec<u8>, v: u16| h.extend(v.to_le_bytes());
        h.extend(b"RIFF");
        u32s(&mut h, data as u32 + 52);
        h.extend(b"WAVEfmt ");
        u32s(&mut h, 20);
        u16s(&mut h, 0x11);
        u16s(&mut h, 2);
        u32s(&mut h, self.rate);
        u32s(&mut h, (self.rate as u64 * BLOCK as u64 / PER_BLOCK as u64) as u32);
        u16s(&mut h, BLOCK as u16);
        u16s(&mut h, 4);
        u16s(&mut h, 2);
        u16s(&mut h, PER_BLOCK as u16);
        h.extend(b"fact");
        u32s(&mut h, 4);
        u32s(&mut h, self.given as u32);
        h.extend(b"data");
        u32s(&mut h, data as u32);
        debug_assert_eq!(h.len(), 60);
        self.out.seek(SeekFrom::Start(0))?;
        self.out.write_all(&h)?;
        self.out.flush()?;
        let rms = (self.energy / (self.given * 2).max(1) as f64).sqrt() / 32768.0;
        Ok((self.seconds(), (0.14 / rms.max(1e-4)).clamp(0.05, 1.0) as f32))
    }
}

/// Windowed-sinc rate conversion of interleaved stereo.
pub fn resample(pcm: &[i16], from: u32, to: u32) -> Vec<i16> {
    const HALF: i64 = 16;
    const FINE: usize = 512;
    let cut = (to as f64 / from as f64).min(1.0) * 0.95;
    let table: Vec<f32> = (0..=HALF as usize * FINE + FINE)
        .map(|i| {
            let x = i as f64 / FINE as f64;
            let w = if x >= HALF as f64 { 0.0 } else { 0.5 + 0.5 * (std::f64::consts::PI * x / HALF as f64).cos() };
            let y = std::f64::consts::PI * x * cut;
            (w * cut * if y == 0.0 { 1.0 } else { y.sin() / y }) as f32
        })
        .collect();
    let n = pcm.len() as i64 / 2;
    let count = n as u64 * to as u64 / from as u64;
    let mut out = Vec::with_capacity(count as usize * 2);
    for i in 0..count {
        let p = i as f64 * from as f64 / to as f64;
        let (mut l, mut r, mid) = (0f32, 0f32, p as i64);
        for k in (mid - HALF + 1).max(0)..=(mid + HALF).min(n - 1) {
            let w = table[((k as f64 - p).abs() * FINE as f64 + 0.5) as usize];
            l += w * pcm[k as usize * 2] as f32;
            r += w * pcm[k as usize * 2 + 1] as f32;
        }
        out.push(l.round().clamp(-32768.0, 32767.0) as i16);
        out.push(r.round().clamp(-32768.0, 32767.0) as i16);
    }
    out
}

#[derive(Default, Debug)]
pub struct Tags {
    pub title: Option<String>,
    pub artist: Option<String>,
}

/// Decodes any supported file piece by piece as interleaved stereo. `each` gets (sound, rate, part done) and answers false to stop.
pub fn decode(src: Box<dyn MediaSource>, ext: Option<&str>, each: &mut dyn FnMut(&[i16], u32, f32) -> Result<bool>) -> Result<Tags> {
    let mut hint = Hint::new();
    if let Some(e) = ext {
        hint.with_extension(e);
    }
    let opts = FormatOptions { enable_gapless: true, ..Default::default() };
    let mut p = symphonia::default::get_probe().format(&hint, MediaSourceStream::new(src, Default::default()), &opts, &MetadataOptions::default()).context("not a sound file it can read")?;
    let mut tags = Tags::default();
    let mut read = |rev: &symphonia::core::meta::MetadataRevision| {
        for t in rev.tags() {
            match t.std_key {
                Some(StandardTagKey::TrackTitle) => tags.title = Some(t.value.to_string()),
                Some(StandardTagKey::Artist) => tags.artist = Some(t.value.to_string()),
                _ => {}
            }
        }
    };
    if let Some(m) = p.metadata.get().as_ref().and_then(|m| m.current()) {
        read(m);
    }
    if let Some(m) = p.format.metadata().current() {
        read(m);
    }
    let track = p.format.default_track().context("no sound in it")?;
    let (id, total) = (track.id, track.codec_params.n_frames.unwrap_or(0));
    let mut dec = symphonia::default::get_codecs().make(&track.codec_params, &DecoderOptions::default()).context("a kind of sound it cannot read")?;
    let (mut stereo, mut done, mut bad) = (Vec::new(), 0u64, 0);
    let mut buf: Option<(SampleBuffer<i16>, u64)> = None;
    loop {
        let packet = match p.format.next_packet() {
            Ok(k) => k,
            Err(Error::IoError(_)) | Err(Error::ResetRequired) => break,
            Err(Error::DecodeError(_)) if bad < 200 => { bad += 1; continue }
            Err(e) => return Err(e.into()),
        };
        if packet.track_id() != id {
            continue;
        }
        let a = match dec.decode(&packet) {
            Ok(a) => a,
            Err(Error::DecodeError(_)) if bad < 200 => { bad += 1; continue }
            Err(Error::IoError(_)) => break,
            Err(e) => return Err(e.into()),
        };
        let (spec, cap) = (*a.spec(), a.capacity() as u64);
        if buf.as_ref().map_or(true, |b| b.1 < cap) {
            buf = Some((SampleBuffer::new(cap, spec), cap));
        }
        let b = &mut buf.as_mut().unwrap().0;
        b.copy_interleaved_ref(a);
        let ch = spec.channels.count().max(1);
        stereo.clear();
        for f in b.samples().chunks_exact(ch) {
            stereo.extend([f[0], f[if ch > 1 { 1 } else { 0 }]]);
        }
        done += stereo.len() as u64 / 2;
        if !each(&stereo, spec.rate, if total > 0 { (done as f32 / total as f32).min(1.0) } else { 0.0 })? {
            bail!("stopped");
        }
    }
    if done == 0 {
        bail!("no sound could be read from it");
    }
    Ok(tags)
}
