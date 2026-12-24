use radio_importer::{games, install::Port, setup, Options};
use std::path::Path;

fn main() -> anyhow::Result<()> {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let o = Options { dj: !a.iter().any(|x| x == "--no-dj"), adverts: a.iter().any(|x| x == "--adverts") };
    let a: Vec<&str> = a.iter().map(|s| s.as_str()).filter(|s| !s.starts_with("--")).collect();
    match a[..] {
        ["list"] => {
            for g in games::search() {
                println!("{} | {} | {}", g.name, g.root.display(), g.note.as_deref().unwrap_or(""));
                for s in g.stations { println!("    {} | {}", s.id, s.name) }
            }
        }
        ["add", port, from, ref ids @ ..] => {
            let p = Port::open(Path::new(port))?;
            let list = match games::look(Path::new(from)) { Some(g) => g.stations, None => vec![games::folder(Path::new(from))?] };
            for s in list.iter().filter(|s| ids.is_empty() || ids.contains(&s.id.as_str())) {
                let t = std::time::Instant::now();
                match p.add(s, o, &mut |_| true) {
                    Ok(i) => println!("{}: {:.1} minutes, {} songs, loudness x{:.2}, took {:.1} s", i.id, i.seconds / 60.0, i.songs.len(), i.gain, t.elapsed().as_secs_f32()),
                    Err(e) => println!("{}: FAILED {e:#}", s.id),
                }
            }
        }
        ["installed", port] => for s in Port::open(Path::new(port))?.stations() { println!("{} | {} | {} | {:.1} minutes | {} songs", s.id, s.name, s.game, s.seconds / 60.0, s.songs.len()) },
        ["update", port] => println!("updated: {}", Port::open(Path::new(port))?.update()?),
        ["logos", port] => println!("{} logos", Port::open(Path::new(port))?.logos(&games::search())?),
        ["pictures", out] => for g in games::search() {
            for s in &g.stations { let own = s.own_logo(); println!("{} {}", s.id, if own.is_some() { "own" } else { "drawn" }); own.unwrap_or_else(|| s.logo()).save(Path::new(out).join(format!("{}.png", s.id)))?; }
        },
        ["check", dir] => match setup::runner(Path::new(dir)) {
            Some(d) => println!("{} | VISE {}", d.display(), if setup::has_vise(&d) { "installed" } else { "missing" }),
            None => println!("no port, or more than one"),
        },
        ["setup", dir] => {
            let d = setup::runner(Path::new(dir)).ok_or_else(|| anyhow::anyhow!("no port there, or more than one"))?;
            println!("VISE {} is in {}", setup::install_vise(&d, &mut |_, _| {})?, d.display());
        }
        ["setup", dir, zip] => {
            let d = setup::runner(Path::new(dir)).ok_or_else(|| anyhow::anyhow!("no port there, or more than one"))?;
            setup::install_vise_from(Path::new(zip), &d)?;
            println!("VISE is in {}", d.display());
        }
        ["remove", port, id] => Port::open(Path::new(port))?.remove(id)?,
        _ => println!("list\nadd <port folder> <game or music folder> [station ids] [--no-dj] [--adverts]\ninstalled <port folder>\nremove <port folder> <station id>\nupdate <port folder>\ncheck <port folder>\nsetup <port folder> [VISE zip]"),
    }
    Ok(())
}
