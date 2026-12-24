//! Whole imports from made-up files, so no game is needed.
use radio_importer::{audio, games, install::Port, sa, Options};
use std::{fs, path::Path};

const O: Options = Options { dj: true, adverts: false };

fn wav(path: &Path, secs: f32, hz: f32) {
    let n = (44100.0 * secs) as u32;
    let mut b = vec![];
    b.extend(b"RIFF"); b.extend((36 + n * 4).to_le_bytes()); b.extend(b"WAVEfmt "); b.extend(16u32.to_le_bytes()); b.extend(1u16.to_le_bytes()); b.extend(2u16.to_le_bytes());
    b.extend(44100u32.to_le_bytes()); b.extend(176400u32.to_le_bytes()); b.extend(4u16.to_le_bytes()); b.extend(16u16.to_le_bytes()); b.extend(b"data"); b.extend((n * 4).to_le_bytes());
    for i in 0..n { let s = ((i as f32 * hz * std::f32::consts::TAU / 44100.0).sin() * 9000.0) as i16; b.extend(s.to_le_bytes()); b.extend((s / 2).to_le_bytes()); }
    fs::write(path, b).unwrap();
}
fn port(d: &Path) -> Port {
    for x in ["plugins", "scripts"] { fs::create_dir_all(d.join(x)).unwrap() }
    for f in ["vodka.exe", "ViceHook.dll", "vise_core.dll", "plugins/vise-luau.asi", "plugins/other.asi", "scripts/other.luau"] { fs::write(d.join(f), "x").unwrap() }
    Port::open(d).unwrap()
}
fn files(d: &Path) -> Vec<String> {
    let mut v = vec![];
    for e in fs::read_dir(d).unwrap().flatten() { if e.path().is_dir() { v.extend(files(&e.path())) } else { v.push(e.path().display().to_string()) } }
    v.sort();
    v
}

#[test]
fn add_and_remove_a_folder() {
    let t = tempfile::tempdir().unwrap();
    let (m, d) = (t.path().join("Míne \"FM\"".replace('"', "'")), t.path().join("port"));
    fs::create_dir_all(&m).unwrap();
    wav(&m.join("01 - Some \u{201c}Band\u{201d} - First.wav"), 3.0, 440.0);
    wav(&m.join("02. Second.wav"), 2.0, 220.0);
    fs::write(m.join("broken.mp3"), "not music").unwrap();
    let p = port(&d);
    let before = files(&d);
    let s = games::folder(&m).unwrap();
    let i = p.add(&s, O, &mut |_| true).unwrap();
    assert!((i.seconds - 5.0).abs() < 0.01 && i.songs.len() == 2);
    assert_eq!((i.songs[0].title.as_str(), i.songs[1].title.as_str()), ("First", "Second"));
    assert!((i.songs[1].at - 3.0).abs() < 0.01);
    let script = fs::read_to_string(d.join("scripts/radio-importer.luau")).unwrap();
    assert!(!script.contains("--STATIONS--") && script.contains("\"First\""));
    assert_eq!(fs::read_to_string(d.join("radio-importer/stations.txt")).unwrap().lines().count(), 1);
    // the sound comes back as it went in
    let (mut v, mut rate) = (vec![], 0);
    audio::decode(Box::new(fs::File::open(d.join(format!("radio-importer/{}.wav", i.id))).unwrap()), Some("wav"), &mut |s, r, _| { rate = r; v.extend_from_slice(s); Ok(true) }).unwrap();
    assert_eq!(rate, 44100);
    let worst = (2000..100000usize).map(|k| (v[k * 2] as f32 - (k as f32 * 440.0 * std::f32::consts::TAU / 44100.0).sin() * 9000.0).abs()).fold(0.0, f32::max);
    assert!(worst < 500.0, "off by {worst}");
    p.remove(&i.id).unwrap();
    let mut after = files(&d);
    after.retain(|f| !f.ends_with("radio-importer.ini"));
    assert_eq!(before, after);
}
#[test]
fn stopping_leaves_nothing() {
    let t = tempfile::tempdir().unwrap();
    let (m, d) = (t.path().join("m"), t.path().join("port"));
    fs::create_dir_all(&m).unwrap();
    wav(&m.join("a.wav"), 3.0, 440.0);
    let p = port(&d);
    let before = files(&d);
    let mut n = 0;
    assert!(p.add(&games::folder(&m).unwrap(), O, &mut |_| { n += 1; n < 5 }).is_err());
    assert_eq!(before, files(&d));
    assert!(p.stations().is_empty());
}
#[test]
fn a_running_game_is_left_alone() {
    use std::os::windows::fs::OpenOptionsExt;
    let t = tempfile::tempdir().unwrap();
    let (m, d) = (t.path().join("m"), t.path().join("port"));
    fs::create_dir_all(&m).unwrap();
    wav(&m.join("a.wav"), 1.0, 440.0);
    let p = port(&d);
    let _held = fs::OpenOptions::new().read(true).share_mode(1).open(d.join("vodka.exe")).unwrap();
    assert!(p.running());
    assert!(p.add(&games::folder(&m).unwrap(), O, &mut |_| true).unwrap_err().to_string().contains("Close the game"));
}
#[test]
fn needs_vise() {
    let t = tempfile::tempdir().unwrap();
    assert!(Port::open(t.path()).unwrap_err().to_string().contains("no GTA VI"));
    fs::write(t.path().join("vodka.exe"), "x").unwrap();
    assert!(Port::open(t.path()).unwrap_err().to_string().contains("VISE"));
}
#[test]
fn san_andreas_pieces() {
    let (talk, songs) = sa::arrange(&[9.0, 13.0, 31.0, 233.0, 13.0, 13.1, 13.0, 12.0, 12.0, 12.0, 158.0, 14.0, 14.0, 22.0, 90.0, 10.0, 17.0]);
    assert_eq!(talk, [0, 1, 2]);
    assert_eq!(songs.len(), 3);
    assert_eq!((songs[0].starts.clone(), songs[0].ends.clone()), (vec![4, 5, 6], vec![7, 8, 9]));
    assert_eq!((songs[1].starts.clone(), songs[1].ends.clone()), (vec![11, 12], vec![13]));
    assert_eq!((songs[2].starts.clone(), songs[2].ends.clone()), (vec![15], vec![16]));
}
#[test]
fn file_names() {
    assert_eq!(games::named("03 - N.W.A - Gangsta Gangsta"), ("N.W.A".into(), "Gangsta Gangsta".into()));
    assert_eq!(games::named("2Pac - Ambitionz"), ("2Pac".into(), "Ambitionz".into()));
    assert_eq!(games::named("Hello"), ("".into(), "Hello".into()));
}

#[test]
fn names_say_the_game() {
    let n = games::on_wheel;
    assert_eq!(n("K-DST", "GTA San Andreas"), "K-DST (GTA San Andreas)");
    assert_eq!(n("West Coast Classics", "Your music"), "West Coast Classics (GTA V)");
    assert_eq!(n("Non-Stop-Pop FM", "Your music"), "Non-Stop-Pop FM (GTA V)");
    assert_eq!(n("My mix", "Your music"), "My mix");
}

#[test]
fn gta_v_mix() {
    let t = tempfile::tempdir().unwrap();
    let d = t.path();
    for (n, s, f) in [("a.L", 2.0, 300.0), ("a.R", 2.0, 900.0), ("b.M", 3.0, 500.0), ("id_01.M", 1.5, 700.0), ("intro.0", 1.5, 700.0)] { wav(&d.join(format!("{n}.wav")), s, f) }
    let line = |n: &str, side: &str, file: &str, s: f64| format!("sound\t{n}\t{side}\t{file}.wav\t1000\t{}\n", (s * 1000.0) as u32);
    fs::write(d.join("index.txt"), line("a", "R", "a.R", 2.0) + &line("a", "L", "a.L", 2.0) + "song\ta\t1208\t47\n" + &line("b", "M", "b.M", 3.0) + "song\tb\t7\t0\n" + &line("id_01", "M", "id_01.M", 1.5) + &line("intro.0", "M", "intro.0", 1.5)).unwrap();
    let text = format!("{:08X}\tTitle A\n{:08X}\tARTIST A\n", radio_importer::hash::joaat("1208S"), radio_importer::hash::joaat("1208A"));
    let (songs, seconds, _) = radio_importer::v::mix(d, None, &text, 1, O, &d.join("out.wav"), &mut |_| true).unwrap();
    assert_eq!(songs.len(), 1); // b's number has no title
    assert_eq!((songs[0].title.as_str(), songs[0].artist.as_str()), ("Title A", "ARTIST A"));
    assert!((seconds - 6.5).abs() < 0.1, "{seconds}"); // both songs and the jingle, without the line for over a song
}

#[test]
fn old_settings_are_kept() {
    let t = tempfile::tempdir().unwrap();
    let (m, d) = (t.path().join("m"), t.path().join("port"));
    fs::create_dir_all(&m).unwrap();
    wav(&m.join("a.wav"), 1.0, 440.0);
    let p = port(&d);
    fs::create_dir_all(d.join("radio-importer")).unwrap();
    let ini = d.join("radio-importer/radio-importer.ini");
    fs::write(&ini, "[radio]\r\nvolume=33\r\n").unwrap();
    p.add(&games::folder(&m).unwrap(), O, &mut |_| true).unwrap();
    let a = fs::read_to_string(&ini).unwrap();
    assert!(a == "[radio]\r\nvolume=33\r\n");
    p.refresh().unwrap();
    assert_eq!(a, fs::read_to_string(&ini).unwrap());
}

#[test]
fn finds_the_port() {
    use radio_importer::setup::*;
    let t = tempfile::tempdir().unwrap();
    let d = t.path().join("pack");
    fs::create_dir_all(d.join("Larp/bin")).unwrap();
    fs::write(d.join("Larp/larp-launcher.exe"), "x").unwrap();
    assert_eq!(runner(&d), None); // only the launcher
    fs::write(d.join("Larp/bin/larp-znver5.exe"), "x").unwrap();
    for p in [d.clone(), d.join("Larp"), d.join("Larp/bin")] { assert_eq!(runner(&p), Some(d.join("Larp/bin"))) }
    assert!(Port::open(&d).unwrap_err().to_string().contains("VISE isn't installed"));
    for f in ["plugins/vise-luau.asi", "vise_core.dll", "ViceHook.dll"] { let f = d.join("Larp/bin").join(f); fs::create_dir_all(f.parent().unwrap()).unwrap(); fs::write(f, "x").unwrap() }
    assert_eq!(Port::open(&d).unwrap().root, d.join("Larp/bin"));
    fs::create_dir_all(d.join("Other/bin")).unwrap();
    fs::write(d.join("Other/bin/victory.exe"), "x").unwrap();
    assert_eq!(runner(&d), None); // two ports: it does not guess
}

#[test]
fn only_the_real_vise() {
    use radio_importer::setup::release;
    let j = |url: &str, digest: &str| format!(r#"{{"tag_name":"v1","assets":[{{"name":"SHA256SUMS.txt"}},{{"name":"VISE-Runner-Bundle-1-windows-x64.zip","size":5,"browser_download_url":"{url}","digest":{digest}}}]}}"#);
    let (good, sum) = ("https://github.com/letilav0/VISE/releases/download/v1/a.zip", format!("\"sha256:{}\"", "A".repeat(64)));
    assert_eq!(release(&j(good, &sum)).unwrap().sha256, "a".repeat(64));
    assert!(release(&j("https://github.com/someone/VISE/releases/download/v1/a.zip", &sum)).is_err());
    assert!(release(&j(good, "null")).is_err());
    assert!(release(r#"{"message":"API rate limit exceeded"}"#).is_err());
}

#[test]
fn a_download_is_noticed_wherever_it_lands() {
    use radio_importer::v::downloaded_in;
    let t = tempfile::tempdir().unwrap();
    let (from, at) = (t.path().join("a"), t.path().join("Downloads/ABDM/Compressed"));
    fs::create_dir_all(from.join("CodeWalker30")).unwrap();
    fs::create_dir_all(&at).unwrap();
    fs::write(from.join("CodeWalker30/CodeWalker.Core.dll"), "x").unwrap();
    let zip = at.join("1cfcd8-CodeWalker30.zip");
    assert!(std::process::Command::new("C:/Windows/System32/tar.exe").args(["-a", "-cf"]).arg(&zip).arg("-C").arg(&from).arg("CodeWalker30").status().unwrap().success());
    let now = std::time::SystemTime::now();
    let old = now - std::time::Duration::from_secs(900 * 86400);
    fs::File::options().write(true).open(&zip).unwrap().set_modified(old).unwrap(); // the date it has on the site
    let hour = std::time::Duration::from_secs(3600);
    assert_eq!(downloaded_in(&t.path().join("Downloads"), now + hour), None); // was there before
    assert_eq!(downloaded_in(&t.path().join("Downloads"), now - hour), Some(at.join("1cfcd8-CodeWalker30/CodeWalker30")));
}

#[test]
fn logos_of_the_older_games() {
    use radio_importer::txd::{logo, picture};
    // a .txd with one picture: 4x4, in the ways the games store them
    let txd = |platform: u32, raster: u32, extra: [u8; 4], depth: u8, last: u8, palette: &[u8], data: &[u8]| {
        let mut t = vec![];
        t.extend(platform.to_le_bytes()); t.extend([0; 4]);
        let mut n = b"Flash".to_vec(); n.resize(64, 0); t.extend(n);
        t.extend(raster.to_le_bytes()); t.extend(extra); t.extend(4u16.to_le_bytes()); t.extend(4u16.to_le_bytes()); t.extend([depth, 1, 4, last]);
        t.extend(palette); t.extend((data.len() as u32).to_le_bytes()); t.extend(data);
        let part = |k: u32, b: &[u8]| { let mut v = k.to_le_bytes().to_vec(); v.extend((b.len() as u32).to_le_bytes()); v.extend([0; 4]); v.extend(b); v };
        let mut inner = part(1, &[1, 0, 0, 0]); inner.extend(part(0x15, &part(1, &t)));
        part(0x16, &inner)
    };
    let red = [255, 0, 0, 255];
    let block = [0x00, 0xF8, 0, 0, 0, 0, 0, 0];
    let palette: Vec<u8> = (0..256).flat_map(|i| if i == 7 { red } else { [0, 0, 0, 0] }).collect();
    let all = [
        txd(9, 0x200, *b"DXT1", 16, 8, &[], &block),
        txd(8, 0x200, [0; 4], 16, 1, &[], &block),
        txd(8, 0x2500, [1, 0, 0, 0], 8, 0, &palette, &[7; 16]),
        txd(8, 0x500, [1, 0, 0, 0], 32, 0, &[], &[0, 0, 255, 255].repeat(16)),
        txd(8, 0x300, [1, 0, 0, 0], 16, 3, &[], &[vec![0xFF; 8], block.to_vec()].concat()),
        txd(9, 0x300, *b"DXT5", 16, 9, &[], &[vec![255, 255, 0, 0, 0, 0, 0, 0], block.to_vec()].concat()),
    ];
    for (i, d) in all.iter().enumerate() {
        let p = picture(d, "FLASH").unwrap_or_else(|| panic!("kind {i}"));
        assert!(p.dimensions() == (4, 4) && p.pixels().all(|p| p.0 == red), "kind {i}");
        assert!(picture(d, "wave103").is_none());
        for n in 0..d.len() { let _ = picture(&d[..n], "flash"); } // a damaged file is no reason to stop
    }
    let t = tempfile::tempdir().unwrap();
    assert!(logo(t.path(), "vc-flash-fm").is_none()); // no such file: the name is drawn instead
    fs::create_dir_all(t.path().join("models")).unwrap();
    fs::write(t.path().join("models/fronten2.txd"), &all[0]).unwrap();
    assert_eq!(logo(t.path(), "vc-flash-fm").unwrap().dimensions(), (256, 256));
    // a station added before there were logos gets its own, once
    fs::create_dir_all(t.path().join("Audio")).unwrap();
    for f in ["WILD", "FLASH", "KCHAT"] { fs::write(t.path().join(format!("Audio/{f}.adf")), "x").unwrap() }
    let game = [radio_importer::games::look(t.path()).unwrap()];
    let p = t.path().join("port");
    for f in ["vodka.exe", "vise_core.dll", "ViceHook.dll", "plugins/vise-luau.asi", "scripts/ri-vc-flash-fm.png"] { let f = p.join(f); fs::create_dir_all(f.parent().unwrap()).unwrap(); fs::write(f, "old").unwrap() }
    let port = Port::open(&p).unwrap();
    assert!(!port.freshen(&game)); // nothing added yet
    fs::create_dir_all(p.join("radio-importer")).unwrap();
    fs::write(p.join("radio-importer/vc-flash-fm.json"), r#"{"id":"vc-flash-fm","name":"Flash FM","game":"GTA Vice City","seconds":1,"gain":1,"songs":[]}"#).unwrap();
    assert!(port.freshen(&game));
    assert_eq!(image::open(p.join("scripts/ri-vc-flash-fm.png")).unwrap().to_rgba8().get_pixel(128, 128).0, red);
    assert!(!port.freshen(&game));
}
