//! Puts stations into a GTA VI port's folder and takes them out again. Only files this program made are ever changed or removed.
use crate::{games::Station, hash, setup, Options, Progress, Song};
use anyhow::{bail, Context, Result};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

const PLUGIN: &[u8] = include_bytes!("../engine/RadioImporter.asi");
const SCRIPT: &str = include_str!("radio-importer.luau");
const INI: &str = "; Radio Importer. Volume changes work while the game runs; \"enabled\" needs a restart.\r\n[radio]\r\n; 0 = leave the imported stations out\r\nenabled=1\r\n; 0-100, on top of the game's own radio and master volume\r\nvolume=80\r\n; when you stand outside your car with the radio on: loudness (0-100) and how far it carries in metres\r\noutside_volume=70\r\noutside_range=35\r\n";
/// The game has about 100 unused stations.
pub const MOST: usize = 100;
/// Goes up when more logos can be read.
const LOGOS: &str = "1";

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Installed {
    pub id: String,
    pub name: String,
    pub game: String,
    pub seconds: f64,
    pub gain: f32,
    pub songs: Vec<Song>,
}

#[derive(Clone, Debug)]
pub struct Port {
    pub root: PathBuf,
}
impl Port {
    pub fn open(root: &Path) -> Result<Port> {
        let Some(root) = setup::runner(root) else { bail!("That folder has no GTA VI port in it, or more than one. Pick the folder of the port you play with.") };
        if !setup::has_vise(&root) {
            bail!("VISE isn't installed in that folder. Stations need it.");
        }
        Ok(Port { root })
    }
    fn dir(&self) -> PathBuf { self.root.join("radio-importer") }
    fn picture(&self, id: &str) -> PathBuf { self.root.join(format!("scripts/ri-{id}.png")) }

    pub fn stations(&self) -> Vec<Installed> {
        let mut v: Vec<Installed> = std::fs::read_dir(self.dir()).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| p.extension().map_or(false, |e| e == "json"))
            .filter_map(|p| { let s: Installed = serde_json::from_str(&std::fs::read_to_string(&p).ok()?).ok()?; (p.file_stem()?.to_str()? == s.id && crate::games::slug(&s.id) == s.id).then_some(s) }).collect();
        v.sort_by_key(|s| (s.game.clone(), s.name.to_lowercase()));
        v
    }
    /// A program that is running cannot be opened for writing.
    pub fn running(&self) -> bool {
        setup::programs(&self.root).iter().chain([&self.root.join("plugins/RadioImporter.asi")]).any(|p| setup::locked(p))
    }
    fn check(&self) -> Result<()> {
        if self.running() { bail!("Close the game first, then try again.") }
        Ok(())
    }

    /// Converts a station and adds it. If anything fails, the port is left as it was.
    pub fn add(&self, s: &Station, o: Options, progress: Progress) -> Result<Installed> {
        self.check()?;
        let have = self.stations();
        if have.len() >= MOST && !have.iter().any(|h| h.id == s.id) { bail!("{MOST} imported stations is the most it can add.") }
        std::fs::create_dir_all(self.dir())?;
        std::fs::create_dir_all(self.root.join("scripts"))?;
        let (wav, part) = (self.dir().join(format!("{}.wav", s.id)), self.dir().join(format!("{}.part", s.id)));
        let r = s.build(o, &part, progress);
        let b = match r { Ok(b) => b, Err(e) => { let _ = std::fs::remove_file(&part); return Err(e) } };
        let logo = b.logo;
        let done = Installed { id: s.id.clone(), name: s.name.clone(), game: s.game.clone(), seconds: b.seconds, gain: b.gain, songs: b.songs };
        let r = (|| {
            self.check()?;
            logo.unwrap_or_else(|| s.logo()).save(self.picture(&s.id))?;
            std::fs::rename(&part, &wav)?;
            std::fs::write(self.dir().join(format!("{}.json", s.id)), serde_json::to_string_pretty(&done)?)?;
            self.refresh()
        })();
        if r.is_err() { let _ = std::fs::remove_file(&part); }
        r.map(|_| done)
    }
    /// Stations put in by an older version of this program get the new plugin and script.
    pub fn update(&self) -> Result<bool> {
        let old = !self.stations().is_empty() && (std::fs::read(self.root.join("plugins/RadioImporter.asi")).ok().as_deref() != Some(PLUGIN) || !std::fs::read_to_string(self.root.join("scripts/radio-importer.luau")).unwrap_or_default().starts_with(SCRIPT.split("--STATIONS--").next().unwrap()));
        if old { self.check()?; self.refresh()? }
        Ok(old)
    }
    /// Once for each port: stations from before this program knew a game's logos get them. True if any changed.
    pub fn freshen(&self, games: &[crate::games::Game]) -> bool {
        let mark = self.dir().join("logos.txt");
        if games.is_empty() || self.running() || self.stations().is_empty() || std::fs::read_to_string(&mark).map_or(false, |t| t == LOGOS) { return false }
        let n = self.logos(games).unwrap_or(0);
        n > 0 && std::fs::write(mark, LOGOS).is_ok()
    }
    /// Gives stations that are already in the port their game's own logos. Says how many got one.
    pub fn logos(&self, games: &[crate::games::Game]) -> Result<usize> {
        self.check()?;
        let have = self.stations();
        let mut n = 0;
        for g in games {
            for s in g.stations.iter().filter(|s| have.iter().any(|h| h.id == s.id)) {
                if let Some(i) = s.own_logo() { i.save(self.picture(&s.id))?; n += 1 }
            }
            let list: Vec<_> = g.stations.iter().filter(|s| have.iter().any(|h| h.id == s.id)).filter_map(|s| if let crate::games::Source::V(r) = &s.source { Some((s, r.as_str())) } else { None }).collect();
            if list.is_empty() { continue }
            let got = crate::v::logos(&list[0].0.root, &list.iter().map(|(s, r)| (*r, s.seed())).collect::<Vec<_>>())?;
            for ((s, _), i) in list.iter().zip(got) {
                if let Some(i) = i { i.save(self.picture(&s.id))?; n += 1 }
            }
        }
        Ok(n)
    }
    pub fn remove(&self, id: &str) -> Result<()> {
        self.check()?;
        if !self.stations().iter().any(|s| s.id == id) { bail!("That station isn't installed.") }
        for f in [self.dir().join(format!("{id}.json")), self.dir().join(format!("{id}.wav")), self.dir().join(format!("{id}.songs")), self.picture(id)] {
            match std::fs::remove_file(&f) { Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(e).with_context(|| format!("could not remove {}", f.display())), _ => {} }
        }
        self.refresh()
    }
    /// Writes what the plugin and the script read. With no stations left, takes those out too.
    pub fn refresh(&self) -> Result<()> {
        let list = self.stations();
        let (plugin, script, ini) = (self.root.join("plugins/RadioImporter.asi"), self.root.join("scripts/radio-importer.luau"), self.dir().join("radio-importer.ini"));
        if list.is_empty() {
            for f in [plugin, script, self.dir().join("stations.txt")] { if f.exists() { std::fs::remove_file(f)? } }
            return Ok(());
        }
        let mut txt = String::new();
        let mut lua = String::new();
        for s in &list {
            let pic = format!("ri_{}_tile", s.id.replace('-', "_"));
            let label = hash::joaat(&format!("RI_{}_NAME", s.id));
            txt += &format!("{} {label:08X} {:016X} {:08X} {:.3}\r\n", s.id, hash::picture(&pic), hash::joaat(&pic), s.gain);
            lua += &format!("    {{\n        key = 0x{:08X},\n        label = 0x{label:08X},\n        name = {},\n        file = \"ri-{}.png\",\n        picture = \"{pic}\",\n        songs = {{\n", hash::joaat(&s.id), quote(&crate::games::on_wheel(&s.name, &s.game)), s.id);
            let mut list = String::new();
            for (i, g) in s.songs.iter().enumerate() {
                // a show without song names: its name and game are in the line above already
                let g = &if s.songs.len() == 1 && g.title == s.name && g.artist == s.game { Song { at: g.at, title: String::new(), artist: String::new() } } else { g.clone() };
                let n = number(&s.id, i);
                list += &format!("{} {n}\r\n", (g.at * 1000.0) as u32);
                lua += &format!("            {{ {:.1}, {}, {}, 0x{:08X}, 0x{:08X} }},\n", g.at, quote(&g.title), quote(&g.artist), hash::joaat(&format!("{n}S")), hash::joaat(&format!("{n}A")));
            }
            std::fs::write(self.dir().join(format!("{}.songs", s.id)), list)?;
            lua += "        },\n    },\n";
        }
        std::fs::write(self.dir().join("stations.txt"), txt)?;
        if !ini.exists() { std::fs::write(ini, INI)? }
        std::fs::write(script, SCRIPT.replace("    --STATIONS--\n", &lua))?;
        if std::fs::read(&plugin).ok().as_deref() != Some(PLUGIN) { std::fs::write(plugin, PLUGIN).context("could not write plugins\\RadioImporter.asi")? }
        Ok(())
    }
}
/// Our own song numbers, far above the game's. The game shows the texts "<number>S" and "<number>A" for them.
fn number(id: &str, song: usize) -> u32 {
    1_000_000_000 + hash::joaat(&format!("{id}#{song}")) % 1_000_000_000
}
/// A Luau string. The wheel is short on space, so long names are cut.
fn quote(s: &str) -> String {
    let s: String = s.chars().filter(|c| !c.is_control() && *c != '~').collect();
    let cut: String = if s.chars().count() > 60 { s.chars().take(58).collect::<String>().trim_end().to_string() + "..." } else { s };
    format!("\"{}\"", cut.replace('\\', "\\\\").replace('"', "\\\""))
}
