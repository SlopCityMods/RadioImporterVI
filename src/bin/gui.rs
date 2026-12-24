#![windows_subsystem = "windows"]
use eframe::egui::{self, Align, Color32, Layout, RichText};
use radio_importer::{games::{self, Game, Station}, install::{Installed, Port, MOST}, setup, v, Options};
use std::{collections::{BTreeSet, HashMap}, path::{Path, PathBuf}, sync::{atomic::{AtomicBool, Ordering}, mpsc, Arc}};

enum News { Games(Vec<Game>), Part(String, f32), Added(Installed), Failed(String, String), Done, Step(String, f32), Ready(Result<String, String>), CodeWalker, Logos }
type Picked = (PathBuf, String); // game folder, station id

struct App {
    port_path: Option<PathBuf>,
    port: Result<Port, String>,
    lacks: Option<PathBuf>, // where VISE has to go
    installed: Vec<Installed>,
    games: Vec<Game>,
    searching: bool,
    mine: Vec<Station>,
    picked: BTreeSet<Picked>,
    options: Options,
    busy: Option<(String, f32)>,
    jobs: (usize, usize), // done, all
    stop: Arc<AtomicBool>,
    messages: Vec<(bool, String)>, // good?, words
    removing: Option<String>,
    waiting: Option<Arc<AtomicBool>>, // for CodeWalker to be downloaded; true = no longer
    pictures: HashMap<String, egui::TextureHandle>,
    tx: mpsc::Sender<News>,
    rx: mpsc::Receiver<News>,
}

fn memory() -> Option<PathBuf> {
    Some(setup::notes()?.join("port.txt"))
}
/// The port this program sits in, else the one used last time.
fn first_port() -> Option<PathBuf> {
    if let Some(p) = std::env::args_os().nth(1).map(PathBuf::from).filter(|p| p.is_dir()) { return Some(p) }
    let exe = std::env::current_exe().ok()?;
    if let Some(p) = exe.ancestors().skip(1).take(5).find(|p| !setup::programs(p).is_empty()) { return Some(p.into()) }
    Some(PathBuf::from(std::fs::read_to_string(memory()?).ok()?.trim())).filter(|p| p.is_dir())
}

impl App {
    fn new(cc: &eframe::CreationContext) -> Self {
        let ctx = &cc.egui_ctx;
        ctx.set_theme(egui::Theme::Dark);
        ctx.style_mut(|s| {
            s.visuals.override_text_color = Some(Color32::from_gray(225));
            s.visuals.widgets.inactive.bg_stroke = egui::Stroke::new(1.0, Color32::from_gray(85));
            s.spacing.item_spacing = egui::vec2(8.0, 7.0);
            s.spacing.button_padding = egui::vec2(12.0, 6.0);
            for (t, z) in [(egui::TextStyle::Body, 14.5f32), (egui::TextStyle::Button, 14.5), (egui::TextStyle::Heading, 20.0), (egui::TextStyle::Small, 12.0)] {
                s.text_styles.insert(t, egui::FontId::proportional(z));
            }
        });
        let (tx, rx) = mpsc::channel();
        let mut a = Self { port_path: first_port(), port: Err(String::new()), lacks: None, installed: vec![], games: vec![], searching: false, mine: vec![], picked: Default::default(), options: Options { dj: true, adverts: false }, busy: None, jobs: (0, 0), stop: Default::default(), messages: vec![], removing: None, waiting: None, pictures: Default::default(), tx, rx };
        a.open_port();
        a.search(ctx);
        a
    }
    fn open_port(&mut self) {
        self.port = match &self.port_path { Some(p) => Port::open(p).map_err(|e| format!("{e:#}")), None => Err("Press “Change” and pick the folder of your GTA VI port (VODKA, LARP, VIctory or another one).".into()) };
        if let Ok(p) = &self.port {
            match p.update() {
                Ok(true) => self.messages.push((true, "Your imported stations were updated to this version.".into())),
                Err(e) => self.messages.push((false, format!("Your imported stations need an update. {e:#}"))),
                _ => {}
            }
        }
        self.lacks = self.lacks_vise();
        self.reload();
    }
    /// The port's folder, when all it lacks is VISE.
    fn lacks_vise(&self) -> Option<PathBuf> {
        if self.port.is_ok() { return None }
        setup::runner(self.port_path.as_ref()?).filter(|d| !setup::has_vise(d) && !setup::programs(d).is_empty())
    }
    fn install_vise(&mut self, dir: PathBuf, ctx: &egui::Context) {
        self.messages.clear();
        self.jobs = (0, 0); // no Stop: it is quick, and half a VISE is no use
        self.stop = Default::default();
        self.busy = Some(("Getting VISE".into(), 0.0));
        let (tx, ctx) = (self.tx.clone(), ctx.clone());
        std::thread::spawn(move || {
            let r = setup::install_vise(&dir, &mut |what, part| { let _ = tx.send(News::Step(what.into(), part)); ctx.request_repaint() });
            let _ = tx.send(News::Ready(r.map_err(|e| format!("{e:#}"))));
            ctx.request_repaint();
        });
    }
    /// Opens CodeWalker's page, then unpacks it by itself once it is in Downloads.
    fn get_codewalker(&mut self, ctx: &egui::Context) {
        if !cfg!(feature = "uitest") { ctx.open_url(egui::OpenUrl::new_tab(v::PAGE)) }
        if self.waiting.is_some() { return }
        let over = Arc::new(AtomicBool::new(false));
        self.waiting = Some(over.clone());
        let (tx, ctx, since) = (self.tx.clone(), ctx.clone(), std::time::SystemTime::now() - std::time::Duration::from_secs(2));
        std::thread::spawn(move || {
            while !over.load(Ordering::Relaxed) {
                if v::downloaded(since).is_some() || v::codewalker().is_some() {
                    let _ = tx.send(News::CodeWalker);
                    ctx.request_repaint();
                    return;
                }
                std::thread::sleep(std::time::Duration::from_secs(3));
            }
        });
    }
    fn reload(&mut self) {
        self.installed = self.port.as_ref().map_or(vec![], |p| p.stations());
    }
    fn search(&mut self, ctx: &egui::Context) {
        self.searching = true;
        let (tx, ctx, port) = (self.tx.clone(), ctx.clone(), self.port.clone().ok());
        std::thread::spawn(move || {
            let games = games::search();
            let _ = tx.send(News::Games(games.clone()));
            ctx.request_repaint();
            if port.map_or(false, |p| p.freshen(&games)) {
                let _ = tx.send(News::Logos);
                ctx.request_repaint();
            }
        });
    }
    fn add(&mut self, ctx: &egui::Context) {
        let Ok(port) = self.port.clone() else { return };
        let mut ids = BTreeSet::new();
        let list: Vec<Station> = self.games.iter().flat_map(|g| &g.stations).chain(&self.mine).filter(|s| self.picked.contains(&(s.root.clone(), s.id.clone())) && ids.insert(s.id.clone())).cloned().collect();
        if list.is_empty() { return }
        self.messages.clear();
        if port.running() {
            self.messages.push((false, "Close the game first, then try again.".into()));
            return;
        }
        self.jobs = (0, list.len());
        self.busy = Some((list[0].name.clone(), 0.0));
        self.stop = Default::default();
        let (tx, ctx, stop, o) = (self.tx.clone(), ctx.clone(), self.stop.clone(), self.options);
        std::thread::spawn(move || {
            for s in list {
                if stop.load(Ordering::Relaxed) { break }
                let mut last = -1.0f32;
                let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| port.add(&s, o, &mut |p| {
                    if (p - last).abs() > 0.005 {
                        last = p;
                        let _ = tx.send(News::Part(s.name.clone(), p));
                        ctx.request_repaint();
                    }
                    !stop.load(Ordering::Relaxed)
                })));
                let _ = tx.send(match r {
                    Ok(Ok(i)) => News::Added(i),
                    Ok(Err(e)) => News::Failed(s.name.clone(), format!("{e:#}")),
                    Err(_) => News::Failed(s.name.clone(), "one of its files is damaged".into()),
                });
                ctx.request_repaint();
            }
            let _ = tx.send(News::Done);
            ctx.request_repaint();
        });
    }
    fn news(&mut self, ctx: &egui::Context) {
        let mut again = false;
        while let Ok(n) = self.rx.try_recv() {
            match n {
                News::Games(g) => { self.games = g; self.searching = false }
                News::Part(n, p) => self.busy = Some((n, p)),
                News::Added(i) => { self.jobs.0 += 1; self.picked.retain(|p| p.1 != i.id); self.pictures.remove(&i.id); self.reload() }
                News::Failed(n, why) => { self.jobs.0 += 1; if !self.stop.load(Ordering::Relaxed) { self.messages.push((false, format!("{n}: {why}"))) } }
                News::Logos => { self.pictures.clear(); self.messages.push((true, "Your imported stations got their games' own logos.".into())) }
                News::Step(n, p) => self.busy = Some((n, p)),
                News::Ready(r) => {
                    self.busy = None;
                    self.open_port();
                    self.messages.push(match r { Ok(v) => (true, format!("VISE {v} is installed. Tick stations and press Add.")), Err(e) => (false, e) });
                }
                News::CodeWalker => { self.waiting = None; self.messages = vec![(true, "CodeWalker is ready. GTA V's stations are in the list now.".into())]; again = true }
                News::Done => {
                    self.busy = None;
                    if self.stop.load(Ordering::Relaxed) { self.messages.push((true, "Stopped. Stations that were finished are installed.".into())) }
                    else if self.messages.is_empty() { self.messages.push((true, "Done. Start the game and look at the end of the radio wheel.".into())) }
                }
            }
        }
        if again { self.search(ctx) }
    }
    fn picture(&mut self, ctx: &egui::Context, id: &str) -> Option<egui::TextureHandle> {
        if !self.pictures.contains_key(id) {
            let p = self.port.as_ref().ok()?.root.join(format!("scripts/ri-{id}.png"));
            let i = image::open(p).ok()?.thumbnail(80, 80).to_rgba8();
            let c = egui::ColorImage::from_rgba_unmultiplied([i.width() as usize, i.height() as usize], &i);
            self.pictures.insert(id.into(), ctx.load_texture(id, c, Default::default()));
        }
        self.pictures.get(id).cloned()
    }
    fn stations(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            ui.heading("Your GTA games");
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui.button("Add a folder of songs").on_hover_text("Makes a station from mp3, ogg, wav, flac or m4a files you have.\nA picture in the folder becomes its logo.").clicked() {
                    if let Some(p) = rfd::FileDialog::new().set_title("A folder with music files").pick_folder() {
                        match games::folder(&p) {
                            Ok(s) => { self.picked.insert((s.root.clone(), s.id.clone())); if !self.mine.iter().any(|m| m.root == s.root) { self.mine.push(s) } }
                            Err(e) => self.messages = vec![(false, e.to_string())],
                        }
                    }
                }
                if ui.button("Find a game").on_hover_text("Pick the folder of a GTA game that isn't in the list").clicked() {
                    if let Some(p) = rfd::FileDialog::new().set_title("The folder of a GTA game").pick_folder() {
                        let g = games::under(&p);
                        if g.is_empty() { self.messages = vec![(false, "No GTA III, Vice City, San Andreas, GTA IV or GTA V was found there. The remastered “Definitive Edition” games can't be read.".into())] }
                        for g in g { if !self.games.iter().any(|h| h.root == g.root) { self.games.insert(0, g) } }
                    }
                }
            });
        });
        ui.separator();
        egui::ScrollArea::vertical().id_salt("games").auto_shrink(false).show(ui, |ui| {
            if self.searching { ui.horizontal(|ui| { ui.spinner(); ui.label("Looking for your games...") }); }
            else if self.games.is_empty() { ui.label("No GTA games were found. Use “Find a game” to point at one."); }
            let mut all = self.games.clone();
            if !self.mine.is_empty() { all.insert(0, Game { name: "Your music".into(), root: PathBuf::new(), stations: self.mine.clone(), note: None }) }
            for g in &all {
                egui::CollapsingHeader::new(RichText::new(if g.stations.is_empty() { g.name.clone() } else { format!("{}  ({})", g.name, g.stations.len()) }).size(16.0).strong()).id_salt(&g.root).default_open(true).show(ui, |ui| {
                    if !g.root.as_os_str().is_empty() { ui.label(RichText::new(g.root.display().to_string().replace('/', "\\")).small().color(Color32::from_gray(160))); }
                    if let Some(n) = &g.note {
                        ui.label(n);
                        ui.horizontal(|ui| {
                            if ui.button("Get CodeWalker").on_hover_text(v::PAGE).clicked() { self.get_codewalker(ui.ctx()) }
                            let folder = ui.button("I have it: folder").clicked();
                            let zip = ui.button("I have it: zip").clicked();
                            let p = if folder { rfd::FileDialog::new().set_title("CodeWalker's folder").pick_folder() } else if zip { rfd::FileDialog::new().set_title("CodeWalker's zip").add_filter("zip", &["zip"]).pick_file() } else { None };
                            if let Some(p) = p {
                                if v::choose(&p) { if let Some(w) = self.waiting.take() { w.store(true, Ordering::Relaxed) } let _ = self.tx.send(News::CodeWalker); }
                                else { self.messages = vec![(false, "There is no CodeWalker in that. It has a file named CodeWalker.Core.dll.".into())] }
                            }
                            if self.waiting.is_some() { ui.spinner(); ui.label("Waiting for the download..."); }
                        });
                    }
                    if g.stations.is_empty() { return }
                    let keys: Vec<Picked> = g.stations.iter().map(|s| (s.root.clone(), s.id.clone())).collect();
                    let mut every = keys.iter().all(|k| self.picked.contains(k));
                    ui.add_enabled_ui(self.busy.is_none(), |ui| {
                        if ui.checkbox(&mut every, RichText::new("All").color(Color32::from_gray(160))).changed() { for k in &keys { if every { self.picked.insert(k.clone()); } else { self.picked.remove(k); } } }
                        ui.columns(2, |c| {
                            let half = g.stations.len().div_ceil(2);
                            for (i, s) in g.stations.iter().enumerate() {
                                let mut on = self.picked.contains(&keys[i]);
                                let have = self.installed.iter().any(|h| h.id == s.id);
                                let text = if have { RichText::new(format!("{}  ✔", s.name)) } else { RichText::new(&s.name) };
                                let r = c[i / half].checkbox(&mut on, text);
                                let r = if have { r.on_hover_text("Already in GTA VI. Tick it to make it again.") } else { r };
                                if r.changed() { if on { self.picked.insert(keys[i].clone()); } else { self.picked.remove(&keys[i]); } }
                            }
                        });
                    });
                });
                ui.add_space(6.0);
            }
        });
    }
    fn wheel(&mut self, ui: &mut egui::Ui) {
        ui.heading(if self.installed.is_empty() { "In GTA VI".to_string() } else { format!("In GTA VI  ({})", self.installed.len()) });
        ui.separator();
        if self.installed.is_empty() { ui.label(RichText::new("No imported stations yet.").color(Color32::from_gray(160))); }
        egui::ScrollArea::vertical().id_salt("wheel").auto_shrink(false).show(ui, |ui| {
            for s in self.installed.clone() {
                ui.horizontal(|ui| {
                    if let Some(t) = self.picture(ui.ctx(), &s.id) { ui.add(egui::Image::new(&t).fit_to_exact_size(egui::vec2(40.0, 40.0)).corner_radius(5.0)); }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if self.removing.as_deref() == Some(&s.id) {
                            if ui.button("Keep").clicked() { self.removing = None }
                            if ui.button(RichText::new("Remove").color(Color32::from_rgb(255, 120, 110))).clicked() {
                                self.removing = None;
                                self.messages = match self.port.as_ref().map(|p| p.remove(&s.id)) { Ok(Err(e)) => vec![(false, format!("{e:#}"))], _ => vec![] };
                                self.reload();
                            }
                        } else if ui.add_enabled(self.busy.is_none(), egui::Button::new("Remove").small()).clicked() { self.removing = Some(s.id.clone()) }
                        ui.with_layout(Layout::top_down(Align::Min), |ui| {
                            ui.spacing_mut().item_spacing.y = 1.0;
                            ui.add(egui::Label::new(&s.name).truncate());
                            ui.add(egui::Label::new(RichText::new(format!("{} · {:.0} min{}", s.game, s.seconds / 60.0, if s.songs.len() > 1 { format!(" · {} songs", s.songs.len()) } else { String::new() })).small().color(Color32::from_gray(160))).truncate());
                        });
                    });
                });
            }
        });
    }
}

impl eframe::App for App {
    #[cfg(feature = "uitest")]
    fn raw_input_hook(&mut self, _: &egui::Context, raw: &mut egui::RawInput) { Self::clicks(raw) }
    fn update(&mut self, ctx: &egui::Context, _: &mut eframe::Frame) {
        self.news(ctx);
        #[cfg(feature = "uitest")]
        self.uitest(ctx);
        egui::TopBottomPanel::top("port").frame(egui::Frame::side_top_panel(&ctx.style()).inner_margin(12.0)).show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.label(RichText::new("GTA VI folder").strong());
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui.add_enabled(self.busy.is_none(), egui::Button::new("Change")).clicked() {
                        if let Some(p) = rfd::FileDialog::new().set_title("The folder of your GTA VI port").pick_folder() {
                            if let Some(m) = memory() { let _ = std::fs::create_dir_all(m.parent().unwrap_or(Path::new("."))); let _ = std::fs::write(m, p.to_string_lossy().as_bytes()); }
                            self.port_path = Some(p);
                            self.pictures.clear();
                            self.messages.clear();
                            self.open_port();
                            self.search(ctx);
                        }
                    }
                    ui.with_layout(Layout::left_to_right(Align::Center), |ui| ui.add(egui::Label::new(self.port_path.as_ref().map_or("Not chosen".into(), |p| p.display().to_string())).truncate()));
                });
            });
            if let Err(e) = &self.port {
                let e = e.clone();
                ui.horizontal_wrapped(|ui| {
                    ui.colored_label(Color32::from_rgb(255, 170, 90), e);
                    if let Some(d) = self.lacks.clone() {
                        if ui.add_enabled(self.busy.is_none(), egui::Button::new("Install VISE")).on_hover_text("Free mod loader. Downloads the newest version (about 17 MB) from its own page,\ngithub.com/letilav0/VISE, and runs its installer on this folder.").clicked() { self.install_vise(d, ctx) }
                    }
                });
            }
        });
        egui::TopBottomPanel::bottom("go").frame(egui::Frame::side_top_panel(&ctx.style()).inner_margin(12.0)).show(ctx, |ui| {
            for (good, m) in &self.messages { ui.colored_label(if *good { Color32::from_rgb(120, 210, 130) } else { Color32::from_rgb(255, 140, 120) }, m); }
            if let Some((name, part)) = self.busy.clone() {
                ui.horizontal(|ui| {
                    if self.jobs.1 > 0 && ui.button("Stop").clicked() { self.stop.store(true, Ordering::Relaxed) }
                    ui.add(egui::ProgressBar::new((self.jobs.0 as f32 + part) / self.jobs.1.max(1) as f32).text(if self.jobs.1 == 0 { name } else { format!("{name}  ({} of {})", (self.jobs.0 + 1).min(self.jobs.1), self.jobs.1) }));
                });
            } else {
                ui.horizontal(|ui| {
                    ui.checkbox(&mut self.options.dj, "DJ talk and jingles").on_hover_text("For stations whose game keeps them apart from the songs: GTA IV, GTA V and San Andreas");
                    ui.checkbox(&mut self.options.adverts, "Adverts").on_hover_text("One every few songs, for GTA IV, GTA V and San Andreas");
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let n = self.picked.iter().map(|p| p.1.clone()).collect::<BTreeSet<_>>();
                        let total = n.iter().filter(|i| !self.installed.iter().any(|h| h.id == **i)).count() + self.installed.len();
                        let text = match n.len() { 0 => "Add to GTA VI".to_string(), 1 => "Add 1 station".into(), k => format!("Add {k} stations") };
                        let b = egui::Button::new(RichText::new(text).size(16.0).strong().color(Color32::WHITE)).fill(Color32::from_rgb(196, 60, 130)).min_size(egui::vec2(170.0, 34.0));
                        if ui.add_enabled(!n.is_empty() && self.port.is_ok() && total <= MOST, b).clicked() { self.add(ctx) }
                        if total > MOST { ui.label(format!("{MOST} stations is the most it can add.")); }
                        else if !n.is_empty() { ui.label(RichText::new("about 150 MB per hour of radio").small().color(Color32::from_gray(160))); }
                    });
                });
            }
        });
        egui::SidePanel::right("wheel").default_width(320.0).min_width(260.0).frame(egui::Frame::side_top_panel(&ctx.style()).inner_margin(12.0)).show(ctx, |ui| self.wheel(ui));
        egui::CentralPanel::default().frame(egui::Frame::central_panel(&ctx.style()).inner_margin(12.0)).show(ctx, |ui| self.stations(ui));
    }
}

/// Test builds only: RI_TEST="x,y x,y w<ms> s<file.png> ..." clicks, waits and saves pictures of the window, then closes it.
#[cfg(feature = "uitest")]
static STEPS: std::sync::Mutex<Option<(Vec<String>, std::time::Instant)>> = std::sync::Mutex::new(None);
#[cfg(feature = "uitest")]
impl App {
    fn uitest(&mut self, ctx: &egui::Context) {
        ctx.request_repaint();
        if let Some(i) = ctx.input(|i| i.events.iter().find_map(|e| if let egui::Event::Screenshot { image, user_data, .. } = e { Some((image.clone(), user_data.data.clone())) } else { None })) {
            let to = i.1.unwrap().downcast_ref::<String>().unwrap().clone();
            let b: Vec<u8> = i.0.pixels.iter().flat_map(|p| p.to_array()).collect();
            image::save_buffer(to, &b, i.0.size[0] as u32, i.0.size[1] as u32, image::ColorType::Rgba8).unwrap();
        }
        let mut g = STEPS.lock().unwrap();
        if self.searching { return }
        let (steps, at) = g.get_or_insert_with(|| (std::env::var("RI_TEST").unwrap().split(' ').rev().map(String::from).collect(), std::time::Instant::now()));
        if std::time::Instant::now() < *at { return }
        let ms = std::time::Duration::from_millis;
        *at = std::time::Instant::now() + ms(150);
        match steps.last().cloned() {
            None => ctx.send_viewport_cmd(egui::ViewportCommand::Close),
            Some(s) if s.starts_with('w') => { steps.pop(); *at += ms(s[1..].parse().unwrap()) }
            Some(s) if s.starts_with('s') => { steps.pop(); ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::UserData::new(s[1..].to_string()))) }
            _ => {}
        }
    }
    fn clicks(raw: &mut egui::RawInput) {
        static DOWN: std::sync::Mutex<u8> = std::sync::Mutex::new(0);
        let mut g = STEPS.lock().unwrap();
        let Some((steps, at)) = g.as_mut() else { return };
        let Some(s) = steps.last().filter(|s| s.contains(',')).cloned() else { return };
        if std::time::Instant::now() < *at { return }
        let (x, y) = s.split_once(',').unwrap();
        let pos = egui::pos2(x.parse().unwrap(), y.parse().unwrap());
        let mut d = DOWN.lock().unwrap();
        raw.events.push(egui::Event::PointerMoved(pos));
        if *d > 0 { raw.events.push(egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed: *d == 1, modifiers: Default::default() }) }
        *d += 1;
        if *d == 3 { *d = 0; steps.pop(); *at = std::time::Instant::now() + std::time::Duration::from_millis(200) }
    }
}

fn main() -> eframe::Result {
    let v = egui::ViewportBuilder::default().with_title("Radio Importer").with_inner_size([960.0, 680.0]).with_min_inner_size([720.0, 480.0]);
    eframe::run_native("Radio Importer", eframe::NativeOptions { viewport: v, ..Default::default() }, Box::new(|cc| Ok(Box::new(App::new(cc)))))
}
