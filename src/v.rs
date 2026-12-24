//! GTA V. Its archives are locked, and this program does not open them: a CodeWalker the person already has does that, through a small helper (helper\gtav.cs).
use crate::{audio, audio::Writer, hash::joaat, setup::{self, Temp}, Dice, Options, Progress, Song};
use anyhow::{bail, Context, Result};
use std::{collections::HashMap, fs::File, os::windows::process::CommandExt, path::{Path, PathBuf}, process::{Command, Stdio}, sync::{atomic::{AtomicBool, Ordering::Relaxed}, Mutex}, time::Duration};

const HELPER: &[u8] = include_bytes!("../helper/gtav.exe");
pub const NEEDS: &str = "Its files are locked. CodeWalker, a free GTA V tool, can open them. Press “Get CodeWalker”, download it from the page that opens, and leave the rest to this program.";
/// CodeWalker's own page. Its GitHub has no downloads.
pub const PAGE: &str = "https://www.gta5-mods.com/tools/codewalker-gtav-interactive-3d-map";

/// Archive, name on the dial.
pub const STATIONS: &[(&str, &str)] = &[
    ("RADIO_01_CLASS_ROCK", "Los Santos Rock Radio"), ("RADIO_02_POP", "Non-Stop-Pop FM"), ("RADIO_03_HIPHOP_NEW", "Radio Los Santos"), ("RADIO_04_PUNK", "Channel X"), ("RADIO_05_TALK_01", "West Coast Talk Radio"),
    ("RADIO_06_COUNTRY", "Rebel Radio"), ("RADIO_07_DANCE_01", "Soulwax FM"), ("RADIO_08_MEXICAN", "East Los FM"), ("RADIO_09_HIPHOP_OLD", "West Coast Classics"), ("RADIO_11_TALK_02", "Blaine County Radio"),
    ("RADIO_12_REGGAE", "The Blue Ark"), ("RADIO_13_JAZZ", "Worldwide FM"), ("RADIO_14_DANCE_02", "FlyLo FM"), ("RADIO_15_MOTOWN", "The Lowdown 91.1"), ("RADIO_16_SILVERLAKE", "Radio Mirror Park"),
    ("RADIO_17_FUNK", "Space 103.2"), ("RADIO_18_90S_ROCK", "Vinewood Boulevard Radio"),
];

/// Where a station's logo is: sheet, column, row, columns on the sheet.
fn place(rpf: &str) -> Option<(&'static str, u32, u32, u32)> {
    const BIG: [&str; 15] = ["06", "08", "04", "01", "02", "07", "11", "16", "09", "18", "03", "12", "13", "14", "15"];
    match rpf.get(6..8)? {
        "17" => Some(("gta_radio_stations_texture02_512", 0, 0, 2)),
        "05" => Some(("gta_radio_stations_texture02_512", 1, 0, 2)),
        n => BIG.iter().position(|b| *b == n).map(|i| ("gtav_radio_stations_texture_512", i as u32 % 4, i as u32 / 4, 4)),
    }
}
fn picture(text: &Path, rpf: &str, seed: u32) -> Option<image::RgbaImage> {
    let (sheet, x, y, across) = place(rpf)?;
    let mut f = text.as_os_str().to_owned();
    f.push(format!(".{sheet}"));
    crate::logo::from_sheet(&std::fs::read(f).ok()?, x, y, across, seed)
}
/// The game's own logos of some stations: archive and seed in, pictures out.
pub fn logos(root: &Path, list: &[(&str, u32)]) -> Result<Vec<Option<image::RgbaImage>>> {
    let (tool, t) = (codewalker().context(NEEDS)?, Temp::new()?);
    let text = t.0.join("titles.txt");
    helper(&t, &tool, root, &[text.as_ref()], &mut || true)?;
    Ok(list.iter().map(|(r, s)| picture(&text, r, *s)).collect())
}

fn note() -> Option<PathBuf> {
    Some(setup::notes()?.join("codewalker.txt"))
}
/// Remembers a CodeWalker someone pointed at: its folder, or its zip. Gives false if it is neither.
pub fn choose(p: &Path) -> bool {
    let dir = if p.is_file() { unzip(p) } else { look(p, 2) };
    if let (Some(d), Some(n)) = (&dir, note()) {
        let _ = std::fs::create_dir_all(n.parent().unwrap());
        let _ = std::fs::write(n, d.to_string_lossy().as_bytes());
    }
    dir.is_some()
}
/// Unpacks a CodeWalker zip beside itself, if it is one.
fn unzip(zip: &Path) -> Option<PathBuf> {
    let to = zip.with_extension("");
    if let Some(d) = look(&to, 2) {
        return Some(d);
    }
    if to.exists() {
        return None;
    }
    let ok = setup::unpack(zip, &to).is_ok();
    let d = look(&to, 2).filter(|_| ok);
    if d.is_none() {
        let _ = std::fs::remove_dir_all(&to); // it was not there before
    }
    d
}
/// A CodeWalker zip that was just downloaded gets unpacked. For while someone is getting it. Download managers sort files into folders of their own.
pub fn downloaded(since: std::time::SystemTime) -> Option<PathBuf> {
    downloaded_in(&PathBuf::from(std::env::var_os("USERPROFILE")?).join("Downloads"), since).filter(|d| choose(d))
}
pub fn downloaded_in(dir: &Path, since: std::time::SystemTime) -> Option<PathBuf> {
    let mut level = vec![dir.to_path_buf()];
    for _ in 0..3 {
        let all: Vec<_> = level.iter().flat_map(|d| std::fs::read_dir(d).into_iter().flatten().flatten()).collect();
        // some give the file the date it has on the site, so when it was made here counts too
        let new = |e: &std::fs::DirEntry| e.metadata().map_or(false, |m| m.modified().map_or(false, |t| t >= since) || m.created().map_or(false, |t| t >= since));
        let zips = all.iter().filter(|e| { let n = e.file_name().to_string_lossy().to_lowercase(); n.contains("codewalker") && n.ends_with(".zip") });
        if let Some(d) = zips.filter(|e| new(e)).map(|e| e.path()).find_map(|z| { if setup::locked(&z) { None } else { unzip(&z) } }) {
            return Some(d);
        }
        level = all.iter().filter(|e| e.file_type().map_or(false, |t| t.is_dir())).map(|e| e.path()).take(200).collect();
    }
    None
}
fn look(p: &Path, deep: u32) -> Option<PathBuf> {
    let dll = p.join("CodeWalker.Core.dll");
    if dll.is_file() && setup::first_time().map_or(true, |t| dll.metadata().and_then(|m| m.created()).map_or(false, |c| c >= t)) {
        return Some(p.into());
    }
    if deep == 0 {
        return None;
    }
    std::fs::read_dir(p).ok()?.flatten().filter(|e| e.file_type().map_or(false, |t| t.is_dir())).take(400).find_map(|e| look(&e.path(), deep - 1))
}
/// The folder of a CodeWalker on this PC.
pub fn codewalker() -> Option<PathBuf> {
    if let Some(p) = note().and_then(|n| std::fs::read_to_string(n).ok()).and_then(|p| look(Path::new(p.trim()), 0)) {
        return Some(p);
    }
    let mut at: Vec<(PathBuf, u32)> = vec![];
    if let Some(h) = std::env::var_os("USERPROFILE").map(PathBuf::from) {
        at.extend(["Desktop", "OneDrive\\Desktop", "Downloads", "Documents"].map(|d| (h.join(d), 2)));
    }
    for d in 'C'..='Z' {
        at.extend(["", "Games", "Tools", "Program Files", "Program Files (x86)"].map(|p| (PathBuf::from(format!("{d}:\\{p}")), 1)));
    }
    at.iter().find_map(|(p, deep)| look(p, *deep))
}

fn helper(t: &Temp, tool: &Path, game: &Path, what: &[&std::ffi::OsStr], go: &mut dyn FnMut() -> bool) -> Result<()> {
    let exe = t.0.join("gtav.exe");
    if !exe.exists() {
        std::fs::write(&exe, HELPER)?;
    }
    let mut c = Command::new(&exe).arg(tool).arg(game).args(what).stdin(Stdio::null()).stdout(Stdio::null()).stderr(File::create(t.0.join("error.txt"))?).creation_flags(0x0800_0000).spawn().context("could not start the part that reads GTA V")?;
    let done = loop {
        if let Some(s) = c.try_wait()? {
            break s;
        }
        if !go() {
            let _ = c.kill();
            let _ = c.wait();
            bail!("stopped");
        }
        std::thread::sleep(Duration::from_millis(50));
    };
    if !done.success() {
        let e = std::fs::read_to_string(t.0.join("error.txt")).unwrap_or_default();
        bail!("CodeWalker could not read this copy of GTA V ({})", e.lines().next().unwrap_or("no reason given").trim());
    }
    Ok(())
}

struct Clip {
    name: String,
    files: Vec<(String, PathBuf)>, // side, file
    seconds: f64,
    songs: Vec<(f64, u32)>,
}
/// What the helper wrote into a folder.
fn clips(dir: &Path) -> Result<Vec<Clip>> {
    let mut out: Vec<Clip> = vec![];
    let mut rates: HashMap<String, f64> = HashMap::new();
    for l in std::fs::read_to_string(dir.join("index.txt"))?.lines() {
        let p: Vec<&str> = l.split('\t').collect();
        match p[..] {
            ["sound", name, side, file, rate, samples] => {
                let rate: f64 = rate.parse()?;
                rates.insert(name.into(), rate);
                let seconds = samples.parse::<f64>()? / rate.max(1.0);
                match out.iter_mut().find(|c| c.name == name) {
                    Some(c) => c.files.push((side.into(), dir.join(file))),
                    None => out.push(Clip { name: name.into(), files: vec![(side.into(), dir.join(file))], seconds, songs: vec![] }),
                }
            }
            ["song", name, number, at] => {
                let at = at.parse::<f64>()? / rates.get(name).copied().unwrap_or(48000.0);
                if let Some(c) = out.iter_mut().find(|c| c.name == name) {
                    c.songs.push((at, number.parse()?));
                }
            }
            _ => {}
        }
    }
    out.sort_by(|a, b| a.name.cmp(&b.name));
    for c in &mut out {
        c.songs.sort_by(|a, b| a.0.total_cmp(&b.0));
        c.songs.dedup();
        c.files.sort(); // left, (mono,) right
    }
    Ok(out)
}
/// Decodes the clips at the same time, as stereo. `heard` counts the seconds done, `stop` ends it early.
fn sounds(list: &[Clip], heard: &Mutex<f64>, stop: &AtomicBool) -> Vec<Result<(Vec<i16>, u32)>> {
    let one = |c: &Clip, f: &Path| -> Result<(Vec<i16>, u32)> {
        let (mut v, mut rate) = (Vec::with_capacity((c.seconds * 48000.0) as usize + 4096), 0);
        let (ext, share) = (f.extension().unwrap_or_default().to_string_lossy().to_string(), c.files.len().min(2) as f64);
        audio::decode(Box::new(File::open(f)?), Some(&ext), &mut |s, r, _| {
            rate = r;
            v.extend(s.iter().step_by(2));
            *heard.lock().unwrap() += s.len() as f64 / 2.0 / r as f64 / share;
            Ok(!stop.load(Relaxed))
        })?;
        Ok((v, rate))
    };
    std::thread::scope(|t| {
        let jobs: Vec<Vec<_>> = list.iter().map(|c| c.files.iter().take(2).map(|f| t.spawn(|| one(c, &f.1))).collect()).collect();
        jobs.into_iter().zip(list).map(|(j, c)| {
            let sides = j.into_iter().map(|h| h.join().expect("decoding stopped")).collect::<Result<Vec<_>>>().with_context(|| c.name.clone())?;
            let (l, r) = (sides.first().context("a sound is missing")?, sides.last().unwrap());
            Ok((l.0.iter().zip(&r.0).flat_map(|(a, b)| [*a, *b]).collect(), l.1))
        }).collect()
    })
}

pub fn build(root: &Path, rpf: &str, seed: u32, o: Options, path: &Path, progress: Progress) -> Result<((Vec<Song>, f64, f32), Option<image::RgbaImage>)> {
    let tool = codewalker().context(NEEDS)?;
    let t = Temp::new()?;
    let (dir, ads, text) = (t.0.join("station"), t.0.join("adverts"), t.0.join("titles.txt"));
    let mut what: Vec<&std::ffi::OsStr> = vec![text.as_ref(), rpf.as_ref(), dir.as_ref()];
    if o.adverts {
        what.extend::<[&std::ffi::OsStr; 2]>(["RADIO_ADVERTS".as_ref(), ads.as_ref()]);
    }
    helper(&t, &tool, root, &what, &mut || progress(0.0))?;
    let logo = picture(&text, rpf, seed);
    Ok((mix(&dir, o.adverts.then_some(ads.as_path()), &std::fs::read_to_string(&text)?, seed, o, path, progress)?, logo))
}

pub fn mix(dir: &Path, ads: Option<&Path>, text: &str, seed: u32, o: Options, path: &Path, progress: Progress) -> Result<(Vec<Song>, f64, f32)> {
    let texts: HashMap<u32, &str> = text.lines().filter_map(|l| l.split_once('\t')).filter_map(|(h, t)| Some((u32::from_str_radix(h, 16).ok()?, t))).collect();
    let title = |n: u32| texts.get(&joaat(&format!("{n}S"))).map(|t| (t.to_string(), texts.get(&joaat(&format!("{n}A"))).copied().unwrap_or("").to_string()));
    let mut dice = Dice(seed as u64);
    let (mut songs, mut talk): (Vec<_>, Vec<_>) = clips(dir)?.into_iter().partition(|c| !c.songs.is_empty() || c.seconds > 90.0);
    if songs.is_empty() {
        bail!("no songs were found in it");
    }
    // Lines meant to be spoken over a song's start, before the time, or before the news and adverts make no sense on their own.
    talk.retain(|c| o.dj && c.seconds > 1.0 && !["intro.", "time.", "to."].iter().any(|n| c.name.starts_with(n)));
    // long shows come in parts, which stay in order
    if !songs.iter().any(|c| c.songs.len() > 2 || c.seconds > 600.0) {
        dice.shuffle(&mut songs);
    }
    dice.shuffle(&mut talk);
    let mut spots: Vec<Clip> = match ads { Some(d) => clips(d)?.into_iter().filter(|c| (8.0..90.0).contains(&c.seconds)).collect(), None => vec![] };
    dice.shuffle(&mut spots);
    let every = (talk.len() as f32 / songs.len() as f32).min(3.0);
    let (mut talk, mut due, mut list) = (talk.into_iter(), 0f32, vec![]);
    let many = songs.len() > 1;
    for (n, s) in songs.into_iter().enumerate() {
        if many && n > 0 && n % 3 == 0 {
            list.extend(spots.pop());
        }
        due += every;
        while due >= 1.0 {
            list.extend(talk.next());
            due -= 1.0;
        }
        list.push(s);
    }
    let total: f64 = list.iter().map(|c| c.seconds).sum();
    let (mut w, mut out, mut done) = (None::<Writer>, vec![], 0f64);
    // a few at a time: quick, without filling the memory with long shows
    let mut rest = &list[..];
    while !rest.is_empty() {
        let (mut n, mut long) = (0, 0.0);
        while n < rest.len().min(8) && (n == 0 || long + rest[n].seconds < 2400.0) {
            long += rest[n].seconds;
            n += 1;
        }
        let (now, later) = rest.split_at(n);
        rest = later;
        let (heard, stop) = (Mutex::new(0f64), AtomicBool::new(false));
        let got = std::thread::scope(|t| {
            let job = t.spawn(|| sounds(now, &heard, &stop));
            while !job.is_finished() {
                let h = *heard.lock().unwrap();
                if !progress(((done + h) / total).min(1.0) as f32) { stop.store(true, Relaxed) }
                std::thread::sleep(Duration::from_millis(15));
            }
            job.join().expect("decoding stopped")
        });
        if stop.load(Relaxed) {
            bail!("stopped");
        }
        for (c, g) in now.iter().zip(got) {
            let (v, rate) = g?;
            if w.is_none() { w = Some(Writer::new(path, rate)?) }
            let w = w.as_mut().unwrap();
            let begin = w.seconds();
            for (i, m) in c.songs.iter().filter_map(|m| Some((m.0, title(m.1)?))).enumerate() {
                out.push(Song { at: if i == 0 { begin } else { begin + m.0 }, title: m.1 .0, artist: m.1 .1 });
            }
            w.add(&v, rate)?;
            done += c.seconds;
        }
    }
    let (seconds, gain) = w.context("no sound in it")?.finish()?;
    out.dedup_by(|b, a| a.title == b.title && a.artist == b.artist);
    Ok((out, seconds, gain))
}
