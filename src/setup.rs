//! Getting a GTA VI port ready: finding the folder its game program is in, and installing VISE there.
use anyhow::{bail, ensure, Context, Result};
use sha2::{Digest, Sha256};
use std::{io::Read, os::windows::process::CommandExt, path::{Path, PathBuf}, process::{Command, Stdio}, time::Duration};

/// The ports' game programs, the same ones VISE knows. A star stands for any ending ("larp-znver5.exe").
const RUNNERS: &[&str] = &[
    "vodka*", "larp*", "cnf-larp*", "victory*", "revictory*", "nvictory*", "darner*", "bandaid", "aura*", "scarlett*", "thanos*", "kittygasm*", "dilih*", "jaxe*", "sousa*", "gimzzy*", "gimmzy*", "minixs*", "minivi*", "oceandrive*", "clancy",
    "ctavi", "darlinglucia", "fatality", "flint-vi*", "justcity", "kestrel-next", "kovak", "leila", "leonida", "palmline", "pengvin*", "port", "ravana", "revive-runtime", "sixmoon", "vivid", "xcl", "whiskey", "vice-tay", "vesper*", "foxhound",
    "ditto", "xmem", "xmem-win", "vice",
];
const NOT: &[&str] = &["launcher", "setup", "install", "unins", "updat", "crash", "helper"];
const VISE: &str = "https://github.com/letilav0/VISE/releases/";

fn is_runner(file: &str) -> bool {
    let n = file.to_lowercase();
    n.strip_suffix(".exe").map_or(false, |n| RUNNERS.iter().any(|r| r.strip_suffix('*').map_or(n == *r, |r| n.starts_with(r))) && !NOT.iter().any(|x| n.contains(x)))
}
/// The game programs in a folder.
pub fn programs(dir: &Path) -> Vec<PathBuf> {
    std::fs::read_dir(dir).into_iter().flatten().flatten().filter(|e| is_runner(&e.file_name().to_string_lossy())).map(|e| e.path()).filter(|p| p.is_file()).collect()
}
/// The folder with the game program, when someone picks the port's folder or one around it (LARP keeps it in Larp\bin).
pub fn runner(picked: &Path) -> Option<PathBuf> {
    let mut level = vec![picked.to_path_buf()];
    for deep in 0..4 {
        let mut found: Vec<PathBuf> = level.iter().filter(|d| !programs(d).is_empty() || d.join("vise_core.dll").exists()).cloned().collect();
        found.sort();
        // several ports side by side: which one is meant is for the person to say
        if !found.is_empty() { return if found.len() == 1 { found.pop() } else { None } }
        if deep == 3 { break }
        level = level.iter().flat_map(|d| std::fs::read_dir(d).into_iter().flatten().flatten()).filter(|e| e.file_type().map_or(false, |t| t.is_dir())).map(|e| e.path()).take(300).collect();
    }
    None
}
pub fn has_vise(dir: &Path) -> bool {
    ["vise_core.dll", "ViceHook.dll", "plugins/vise-luau.asi"].iter().all(|f| dir.join(f).exists())
}

fn system(name: &str) -> Command {
    let mut c = Command::new(PathBuf::from(std::env::var_os("SystemRoot").unwrap_or("C:\\Windows".into())).join("System32").join(name));
    c.creation_flags(0x0800_0000).stdin(Stdio::null());
    c
}
/// For trying the program as someone who has nothing yet: with a file named first-time.txt beside it, a CodeWalker older than that file does not count.
pub fn first_time() -> Option<std::time::SystemTime> {
    static T: std::sync::OnceLock<Option<std::time::SystemTime>> = std::sync::OnceLock::new();
    *T.get_or_init(|| std::env::current_exe().ok()?.with_file_name("first-time.txt").metadata().ok()?.modified().ok())
}
/// Where the program keeps what it remembers.
pub fn notes() -> Option<PathBuf> {
    if first_time().is_some() { return Some(std::env::current_exe().ok()?.parent()?.join("first-time-notes")) }
    Some(PathBuf::from(std::env::var_os("APPDATA")?).join("RadioImporter"))
}
/// A folder of our own that goes away again.
pub struct Temp(pub PathBuf);
impl Temp {
    pub fn new() -> Result<Self> {
        static N: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
        let p = std::env::temp_dir().join(format!("radio-importer-{}-{}", std::process::id(), N.fetch_add(1, std::sync::atomic::Ordering::Relaxed)));
        std::fs::create_dir_all(&p)?;
        Ok(Self(p))
    }
}
impl Drop for Temp {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[derive(Debug, PartialEq)]
pub struct Release { pub version: String, pub name: String, pub url: String, pub size: u64, pub sha256: String }
/// Picks the Windows bundle out of GitHub's answer. Anything unexpected is refused.
pub fn release(json: &str) -> Result<Release> {
    let j: serde_json::Value = serde_json::from_str(json).context("GitHub's answer could not be read")?;
    let version = j["tag_name"].as_str().context("GitHub did not name a VISE release; try again in a while")?.to_string();
    for a in j["assets"].as_array().into_iter().flatten() {
        let (name, url) = (a["name"].as_str().unwrap_or(""), a["browser_download_url"].as_str().unwrap_or(""));
        if !name.starts_with("VISE-Runner-Bundle-") || !name.ends_with("-windows-x64.zip") { continue }
        ensure!(url.starts_with(&format!("{VISE}download/")), "the download is not on VISE's own page");
        let sha256 = a["digest"].as_str().and_then(|d| d.strip_prefix("sha256:")).filter(|d| d.len() == 64).context("GitHub gave no checksum for it")?.to_lowercase();
        return Ok(Release { version, name: name.into(), url: url.into(), size: a["size"].as_u64().unwrap_or(0), sha256 });
    }
    bail!("the newest VISE has no Windows bundle")
}
fn sha256(p: &Path) -> Result<String> {
    let (mut f, mut h, mut b) = (std::fs::File::open(p)?, Sha256::new(), vec![0u8; 1 << 16]);
    loop {
        let n = f.read(&mut b)?;
        if n == 0 { return Ok(h.finalize().iter().map(|x| format!("{x:02x}")).collect()) }
        h.update(&b[..n]);
    }
}
pub fn unpack(zip: &Path, to: &Path) -> Result<()> {
    std::fs::create_dir_all(to)?;
    ensure!(system("tar.exe").arg("-xf").arg(zip).arg("-C").arg(to).stdout(Stdio::null()).stderr(Stdio::null()).status().context("Windows' tar.exe is missing")?.success(), "{} could not be unpacked", zip.display());
    Ok(())
}

/// Downloads the newest VISE from its GitHub page, checks it and runs its own installer on `dir`. Gives the version.
pub fn install_vise(dir: &Path, tell: &mut dyn FnMut(&str, f32)) -> Result<String> {
    ensure!(!programs(dir).is_empty(), "there is no GTA VI port in {}", dir.display());
    ensure!(!programs(dir).iter().any(|p| locked(p)), "Close the game first, then try again.");
    tell("Looking for the newest VISE", 0.0);
    let o = system("curl.exe").args(["-sSfL", "--proto", "=https", "-m", "30", "-A", "RadioImporter", "https://api.github.com/repos/letilav0/VISE/releases/latest"]).output().context("Windows' curl.exe is missing")?;
    ensure!(o.status.success(), "GitHub could not be reached. Check your internet connection and try again.");
    let r = release(&String::from_utf8_lossy(&o.stdout))?;
    let t = Temp::new()?;
    let zip = t.0.join("vise.zip");
    let mut c = system("curl.exe").args(["-sSfL", "--proto", "=https", "-m", "900", "-A", "RadioImporter", "-o"]).arg(&zip).arg(&r.url).stdout(Stdio::null()).stderr(Stdio::null()).spawn()?;
    let ok = loop {
        if let Some(s) = c.try_wait()? { break s.success() }
        tell(&format!("Downloading VISE {}", r.version), zip.metadata().map_or(0.0, |m| m.len() as f32 / r.size.max(1) as f32).min(1.0) * 0.8);
        std::thread::sleep(Duration::from_millis(100));
    };
    ensure!(ok, "VISE could not be downloaded. Check your internet connection and try again.");
    ensure!(sha256(&zip)? == r.sha256, "The download is damaged or not the real VISE, so it was not used. Try again.");
    run_installer(&zip, &t, dir, tell)?;
    Ok(r.version)
}
fn run_installer(zip: &Path, t: &Temp, dir: &Path, tell: &mut dyn FnMut(&str, f32)) -> Result<()> {
    tell("Installing VISE", 0.85);
    let out = t.0.join("vise");
    unpack(zip, &out)?;
    let cmd = std::iter::once(out.clone()).chain(std::fs::read_dir(&out)?.flatten().map(|e| e.path())).map(|p| p.join("Install-VISE.cmd")).find(|p| p.is_file()).context("VISE's installer is not in the download")?;
    // cmd.exe has its own quoting: the whole line in quotes, each path in quotes, and no path may hold a percent sign
    let line = [&cmd, &dir.to_path_buf()].map(|p| p.display().to_string().trim_end_matches('\\').to_string());
    ensure!(!line.iter().any(|l| l.contains(['%', '"', '!'])), "VISE's installer can't handle the % or ! in the folder's name");
    let o = system("cmd.exe").raw_arg(format!("/d /s /c \"\"{}\" /install \"{}\" --no-trainer\"", line[0], line[1])).output()?;
    tell("Installing VISE", 1.0);
    if !o.status.success() || !has_vise(dir) {
        let say = String::from_utf8_lossy(&o.stdout).to_string() + &String::from_utf8_lossy(&o.stderr);
        let why = say.lines().map(|l| l.trim()).filter(|l| !l.is_empty()).filter(|l| l.contains("ERROR") || l.to_lowercase().contains("fail") || l.contains("[X]") || l.contains("Please")).last().or(say.lines().map(|l| l.trim()).filter(|l| !l.is_empty()).last()).unwrap_or("it gave no reason").to_string();
        bail!("VISE's installer stopped: {why}");
    }
    Ok(())
}
/// Installs from a VISE bundle that is already on the PC.
pub fn install_vise_from(zip: &Path, dir: &Path) -> Result<()> {
    run_installer(zip, &Temp::new()?, dir, &mut |_, _| {})
}
/// A program that is running cannot be opened for writing.
pub fn locked(p: &Path) -> bool {
    p.exists() && std::fs::OpenOptions::new().append(true).open(p).map_or_else(|e| matches!(e.raw_os_error(), Some(32 | 5)), |_| false)
}
