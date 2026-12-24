//! Finds GTA games on this PC and the stations in them.
use crate::{audio, audio::Writer, iv, logo, sa, txd, v, Options, Progress, Song};
use anyhow::{bail, Context, Result};
use std::{collections::BTreeSet, fs::File, io::Read, io::Seek, io::SeekFrom, path::{Path, PathBuf}};
use symphonia::core::io::MediaSource;

#[derive(Clone, Debug, PartialEq)]
pub enum Source {
    Iv(String),
    Sa(String),
    V(String),
    /// One file with the whole show; true = scrambled as in Vice City.
    Show(PathBuf, bool),
    Folder(PathBuf),
}
#[derive(Clone, Debug)]
pub struct Station {
    pub id: String,
    pub name: String,
    pub game: String,
    pub root: PathBuf,
    pub source: Source,
    texture: String,
}
#[derive(Clone, Debug)]
pub struct Game {
    pub name: String,
    pub root: PathBuf,
    pub stations: Vec<Station>,
    /// Why there is nothing to import, for games it knows but cannot read.
    pub note: Option<String>,
}

const VC: &[(&str, &str)] = &[
    ("WILD", "Wildstyle"), ("FLASH", "Flash FM"), ("KCHAT", "K-Chat"), ("FEVER", "Fever 105"), ("VROCK", "V-Rock"), ("VCPR", "VCPR"), ("ESPANT", "Radio Espantoso"), ("EMOTION", "Emotion 98.3"), ("WAVE", "Wave 103"),
];
const III: &[(&str, &str)] = &[
    ("HEAD", "Head Radio"), ("CLASS", "Double Clef FM"), ("KJAH", "K-JAH"), ("RISE", "Rise FM"), ("LIPS", "Lips 106"), ("GAME", "Game Radio"), ("MSX", "MSX FM"), ("FLASH", "Flashback FM"), ("CHAT", "Chatterbox"),
];
const SOUNDS: &[&str] = &["mp3", "ogg", "wav", "flac", "m4a"];

/// Letters, digits and dashes only: it becomes file names.
pub fn slug(s: &str) -> String {
    let t: String = s.chars().map(|c| if c.is_ascii_alphanumeric() { c.to_ascii_lowercase() } else { '-' }).collect();
    let t = t.split('-').filter(|p| !p.is_empty()).collect::<Vec<_>>().join("-");
    let t: String = t.chars().take(40).collect();
    if t.is_empty() { "station".into() } else { t }
}

/// What the folder is, if it is a GTA game.
pub fn look(root: &Path) -> Option<Game> {
    let has = |p: &str| root.join(p).exists();
    let game = |name: &str, tag: &str, list: Vec<(String, Source, String)>| {
        let stations = list.into_iter().map(|(n, source, texture)| Station { id: format!("{tag}-{}", slug(&n)), name: n, game: name.into(), root: root.into(), source, texture }).collect();
        Some(Game { name: name.into(), root: root.into(), stations, note: None })
    };
    if has("pc/audio/sfx") && has("GTAIV.exe") {
        let list = iv::STATIONS.iter().filter(|s| has(&format!("pc/audio/sfx/{}.rpf", s.0))).map(|s| (s.1.to_string(), Source::Iv(s.0.into()), s.2.to_string())).collect();
        return if has("pc/audio/sfx/radio_wildstyle.rpf") { game("Vice City Nextgen", "vcn", list) } else { game("GTA IV", "iv", list) };
    }
    if has("audio/CONFIG/TrakLkup.dat") && has("audio/streams") {
        return game("GTA San Andreas", "sa", sa::STATIONS.iter().filter(|s| has(&format!("audio/streams/{}", s.0))).map(|s| (s.1.to_string(), Source::Sa(s.0.into()), String::new())).collect());
    }
    if has("Audio") {
        let vc: Vec<_> = VC.iter().filter(|s| has(&format!("Audio/{}.adf", s.0))).map(|s| (s.1.to_string(), Source::Show(root.join(format!("Audio/{}.adf", s.0)), true), String::new())).collect();
        if vc.len() >= 3 {
            return game("GTA Vice City", "vc", vc);
        }
        let three: Vec<_> = III.iter().filter_map(|s| ["wav", "mp3"].iter().map(|e| root.join(format!("Audio/{}.{e}", s.0))).find(|p| p.metadata().map_or(false, |m| m.len() > 5 << 20)).map(|p| (s.1.to_string(), Source::Show(p, false), String::new()))).collect();
        if three.len() >= 3 {
            return game("GTA III", "iii", three);
        }
    }
    if has("x64/audio/sfx") && (has("GTA5.exe") || has("GTA5_Enhanced.exe")) {
        if v::codewalker().is_none() {
            return Some(Game { name: "GTA V".into(), root: root.into(), stations: vec![], note: Some(v::NEEDS.into()) });
        }
        return game("GTA V", "v", v::STATIONS.iter().filter(|s| has(&format!("x64/audio/sfx/{}.rpf", s.0))).map(|s| (s.1.to_string(), Source::V(s.0.into()), String::new())).collect());
    }
    None
}

/// Stations of games it cannot read, which people add as a folder of songs.
const KNOWN: &[(&str, &str)] = &[
    ("lossantosrockradio", "GTA V"), ("nonstoppopfm", "GTA V"), ("radiolossantos", "GTA V"), ("channelx", "GTA V"), ("westcoastclassics", "GTA V"), ("rebelradio", "GTA V"), ("soulwaxfm", "GTA V"), ("eastlosfm", "GTA V"),
    ("westcoasttalkradio", "GTA V"), ("theblueark", "GTA V"), ("worldwidefm", "GTA V"), ("flylofm", "GTA V"), ("thelowdown911", "GTA V"), ("radiomirrorpark", "GTA V"), ("space1032", "GTA V"), ("vinewoodboulevardradio", "GTA V"),
    ("blondedlossantos978fm", "GTA V"), ("lossantosundergroundradio", "GTA V"), ("ifruitradio", "GTA V"), ("motomamilossantos", "GTA V"), ("stillslippinglossantos", "GTA V"), ("themusiclocker", "GTA V"),
];
/// The name on the wheel, with the game it is from: "K-DST (GTA San Andreas)".
pub fn on_wheel(name: &str, game: &str) -> String {
    let plain: String = name.chars().filter(|c| c.is_ascii_alphanumeric()).map(|c| c.to_ascii_lowercase()).collect();
    let game = if game == MUSIC { KNOWN.iter().find(|k| k.0 == plain).map_or("", |k| k.1) } else { game };
    if game.is_empty() || name.contains(game) { name.into() } else { format!("{name} ({game})") }
}
const MUSIC: &str = "Your music";

/// A station made of someone's own music files.
pub fn folder(path: &Path) -> Result<Station> {
    if songs_in(path).is_empty() {
        bail!("There are no mp3, ogg, wav, flac or m4a files in that folder.");
    }
    let name = path.file_name().map_or("My station".into(), |n| n.to_string_lossy().to_string());
    Ok(Station { id: format!("my-{}", slug(&name)), name, game: MUSIC.into(), root: path.into(), source: Source::Folder(path.into()), texture: String::new() })
}
fn songs_in(p: &Path) -> Vec<PathBuf> {
    let mut v: Vec<_> = std::fs::read_dir(p).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| p.is_file() && p.extension().map_or(false, |e| SOUNDS.contains(&e.to_string_lossy().to_lowercase().as_str()))).collect();
    v.sort();
    v
}

/// Looks in the places games are usually installed.
pub fn search() -> Vec<Game> {
    let mut roots: BTreeSet<PathBuf> = BTreeSet::new();
    let hklm = winreg::RegKey::predef(winreg::enums::HKEY_LOCAL_MACHINE);
    let hkcu = winreg::RegKey::predef(winreg::enums::HKEY_CURRENT_USER);
    for k in ["SOFTWARE\\WOW6432Node\\Rockstar Games", "SOFTWARE\\Rockstar Games", "SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\Uninstall", "SOFTWARE\\WOW6432Node\\Microsoft\\Windows\\CurrentVersion\\Uninstall"] {
        let Ok(k) = hklm.open_subkey(k) else { continue };
        for s in k.enum_keys().flatten().filter_map(|n| k.open_subkey(n).ok()) {
            for v in ["InstallFolder", "InstallLocation"] {
                roots.extend(s.get_value::<String, _>(v).ok().filter(|p| p.len() > 3).map(PathBuf::from));
            }
        }
    }
    let mut shelves: Vec<PathBuf> = vec![]; // folders whose folders are games
    if let Ok(s) = hkcu.open_subkey("Software\\Valve\\Steam").and_then(|k| k.get_value::<String, _>("SteamPath")) {
        let s = PathBuf::from(s);
        for l in std::fs::read_to_string(s.join("steamapps/libraryfolders.vdf")).unwrap_or_default().lines() {
            let q: Vec<_> = l.split('"').collect();
            if q.len() > 3 && q[1] == "path" {
                shelves.push(PathBuf::from(q[3].replace("\\\\", "\\")).join("steamapps/common"));
            }
        }
        shelves.push(s.join("steamapps/common"));
    }
    for d in 'C'..='Z' {
        let r = PathBuf::from(format!("{d}:\\"));
        if r.exists() {
            shelves.extend(["", "Games", "Program Files", "Program Files (x86)", "Program Files\\Rockstar Games", "Program Files (x86)\\Rockstar Games", "Program Files\\Epic Games", "Epic Games", "GOG Games", "SteamLibrary\\steamapps\\common"].iter().map(|p| r.join(p)));
        }
    }
    for s in shelves {
        roots.extend(std::fs::read_dir(s).into_iter().flatten().flatten().filter(|e| e.file_type().map_or(false, |t| t.is_dir())).map(|e| e.path()));
    }
    let mut seen = BTreeSet::new();
    let mut out: Vec<Game> = vec![];
    for r in roots {
        for g in under(&r) {
            if seen.insert(std::fs::canonicalize(&g.root).unwrap_or(g.root.clone())) {
                out.push(g);
            }
        }
    }
    out.sort_by_key(|g| (g.note.is_none(), g.name.clone())); // the one that needs something done comes first
    out
}
/// The game in a folder, or in the folders right inside it.
pub fn under(r: &Path) -> Vec<Game> {
    if let Some(g) = look(r) {
        return vec![g];
    }
    std::fs::read_dir(r).into_iter().flatten().flatten().filter(|e| e.file_type().map_or(false, |t| t.is_dir())).filter_map(|e| look(&e.path())).collect()
}

/// Vice City's files are ordinary mp3 with every byte changed the same way.
struct Unscramble(File, u64);
impl Read for Unscramble {
    fn read(&mut self, b: &mut [u8]) -> std::io::Result<usize> {
        let n = self.0.read(b)?;
        b[..n].iter_mut().for_each(|x| *x ^= 0x22);
        Ok(n)
    }
}
impl Seek for Unscramble {
    fn seek(&mut self, p: SeekFrom) -> std::io::Result<u64> {
        self.0.seek(p)
    }
}
impl MediaSource for Unscramble {
    fn is_seekable(&self) -> bool { true }
    fn byte_len(&self) -> Option<u64> { Some(self.1) }
}

pub struct Built {
    pub songs: Vec<Song>,
    pub seconds: f64,
    pub gain: f32,
    /// The game's own picture, when it came along with the sound.
    pub logo: Option<image::RgbaImage>,
}
impl Station {
    pub fn seed(&self) -> u32 {
        crate::hash::joaat(&self.id)
    }
    pub fn logo(&self) -> image::RgbaImage {
        self.own_logo().unwrap_or_else(|| logo::draw(&self.name, self.seed()))
    }
    /// The game's picture of it, or the one in a music folder. GTA V's come with the sound: `Built::logo`.
    pub fn own_logo(&self) -> Option<image::RgbaImage> {
        let own = match &self.source {
            Source::Iv(_) => iv::logo(&self.root, &self.texture),
            Source::Folder(p) => std::fs::read_dir(p).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| p.extension().map_or(false, |e| ["png", "jpg", "jpeg", "webp"].contains(&e.to_string_lossy().to_lowercase().as_str()))).find_map(|p| image::open(p).ok()).map(|i| i.to_rgba8()),
            Source::V(_) => None,
            Source::Sa(_) | Source::Show(..) => return txd::logo(&self.root, &self.id),
        };
        own.map(|i| logo::square(&i))
    }
    /// Writes the show to `path`.
    pub fn build(&self, o: Options, path: &Path, progress: Progress) -> Result<Built> {
        // what the wheel shows when the game does not say which song it is
        let plain = || vec![Song { at: 0.0, title: self.name.clone(), artist: self.game.clone() }];
        match &self.source {
            Source::Iv(rpf) => {
                let (songs, seconds, gain) = iv::build(&self.root, rpf, self.seed(), o, path, progress)?;
                Ok(Built { songs: if songs.is_empty() { plain() } else { songs }, seconds, gain, logo: None })
            }
            Source::V(rpf) => {
                let ((songs, seconds, gain), logo) = v::build(&self.root, rpf, self.seed(), o, path, progress)?;
                Ok(Built { songs: if songs.is_empty() { plain() } else { songs }, seconds, gain, logo })
            }
            Source::Sa(pak) => sa::build(&self.root, pak, self.seed(), o, path, progress).map(|(seconds, gain)| Built { songs: plain(), seconds, gain, logo: None }),
            Source::Show(file, scrambled) => {
                let f = File::open(file)?;
                let size = f.metadata()?.len();
                let (src, ext): (Box<dyn MediaSource>, _) = if *scrambled { (Box::new(Unscramble(f, size)), "mp3".to_string()) } else { (Box::new(f), file.extension().unwrap_or_default().to_string_lossy().to_lowercase()) };
                let mut w: Option<Writer> = None;
                audio::decode(src, Some(&ext), &mut |v, rate, part| {
                    if w.is_none() { w = Some(Writer::new(path, rate)?) }
                    w.as_mut().unwrap().add(v, rate)?;
                    Ok(progress(part))
                })?;
                let (seconds, gain) = w.context("no sound in it")?.finish()?;
                Ok(Built { songs: plain(), seconds, gain, logo: None })
            }
            Source::Folder(dir) => {
                let files = songs_in(dir);
                let (mut w, mut songs, mut bad) = (None::<Writer>, vec![], vec![]);
                for (n, f) in files.iter().enumerate() {
                    let ext = f.extension().unwrap_or_default().to_string_lossy().to_lowercase();
                    let (mut v, mut rate, mut stop) = (vec![], 0, false);
                    let r = audio::decode(Box::new(File::open(f)?), Some(&ext), &mut |s, r, part| {
                        rate = r;
                        v.extend_from_slice(s);
                        stop = !progress((n as f32 + part) / files.len() as f32);
                        Ok(!stop)
                    });
                    if stop { bail!("stopped") }
                    let Ok(tags) = r else { bad.push(f.clone()); continue };
                    if w.is_none() { w = Some(Writer::new(path, rate)?) }
                    let w = w.as_mut().unwrap();
                    let stem = f.file_stem().unwrap_or_default().to_string_lossy().to_string();
                    let (artist, title) = named(&stem);
                    songs.push(Song { at: w.seconds(), title: tags.title.unwrap_or(title), artist: tags.artist.unwrap_or(artist) });
                    w.add(&v, rate)?;
                }
                let (seconds, gain) = w.context("None of those files could be read.")?.finish()?;
                Ok(Built { songs, seconds, gain, logo: None })
            }
        }
    }
}
/// "03 - Artist - Title" -> artist, title
pub fn named(stem: &str) -> (String, String) {
    let s = stem.trim_start_matches(|c: char| c.is_ascii_digit());
    let s = if s.len() < stem.len() && s.starts_with(['.', ' ', '-', '_', ')']) { s.trim_start_matches(['.', ' ', '-', '_', ')']) } else { stem };
    s.split_once(" - ").map_or((String::new(), s.trim().to_string()), |(a, t)| (a.trim().to_string(), t.trim().to_string()))
}
