mod detail;
mod pages;
mod theme;
mod widgets;

use crate::{
    api::{Api, Home, Res},
    images::Images,
    model::*,
    store::{self, Entry, Status, Store},
    update::{self, Ready, Release},
};
use detail::DetailState;
use eframe::egui::{self, Align2, Frame, Key, Margin, RichText, ScrollArea, Sense, vec2};
use std::{
    collections::HashMap,
    path::PathBuf,
    sync::{
        Arc,
        mpsc::{Receiver, Sender, channel},
    },
    time::{Duration, Instant},
};
use theme::{icon, *};
use widgets::*;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Page {
    Home,
    Browse,
    Calendar,
    List,
    Stats,
    Settings,
    Detail(i64),
}

pub enum Remote<T> {
    Idle,
    Loading,
    Done(T),
    Failed(String),
}

impl<T> Remote<T> {
    fn from(r: Res<T>) -> Self {
        r.map_or_else(Remote::Failed, Remote::Done)
    }
    pub fn get(&self) -> Option<&T> {
        if let Remote::Done(v) = self { Some(v) } else { None }
    }
}

pub enum Msg {
    Home(Res<Home>),
    Browse(u64, u32, Res<(Vec<Media>, bool)>),
    Calendar(i64, Res<Vec<Airing>>),
    Detail(i64, Box<Res<Detail>>),
    MalInfo(i64, Box<Res<MalInfo>>),
    MalStats(i64, Res<MalStats>),
    Episodes(i64, u32, Res<(Vec<Episode>, bool)>),
    Reviews(i64, Res<Vec<Review>>),
    Random(Res<i64>),
    ImportStep(String),
    Imported(Res<(Vec<Entry>, usize)>),
    Refreshed(Vec<Media>),
    Update(Res<Option<Release>>),
    UpdateReady(Res<Ready>),
    Notice(String),
}

/// Envoie un message à l'interface et la réveille.
#[derive(Clone)]
pub struct Tx(Sender<Msg>, egui::Context);
impl Tx {
    pub fn send(&self, m: Msg) {
        let _ = self.0.send(m);
        self.1.request_repaint();
    }
}

pub enum Upd {
    Idle,
    Checking,
    UpToDate,
    Available(Release),
    Downloading(String),
    Ready(Ready),
    Failed(String),
}

/// Ce dont toutes les pages ont besoin.
pub struct Shared {
    pub api: Arc<Api>,
    pub tx: Tx,
    pub img: Images,
    pub store: Store,
    pub now: i64,
    pub goto: Option<Page>,
    pub notices: Vec<(String, Instant)>,
    pub upd: Upd,
    pub restart: bool,
    pub importing: Option<String>,
}

impl Shared {
    pub fn job(&self, f: impl FnOnce(&Api, &Tx) + Send + 'static) {
        let (api, tx) = (self.api.clone(), self.tx.clone());
        std::thread::spawn(move || f(&api, &tx));
    }
    pub fn open(&mut self, id: i64) {
        self.goto = Some(Page::Detail(id));
    }
    pub fn notice(&mut self, text: impl Into<String>) {
        self.notices.push((text.into(), Instant::now()));
    }
    pub fn edit(&mut self, id: i64, f: impl FnOnce(&mut Entry)) {
        if let Some(e) = self.store.entries.get_mut(&id) {
            f(e);
            self.store.dirty = true;
        }
    }
    pub fn add(&mut self, m: &Media, status: Status) {
        let e = self.store.entries.entry(m.id).or_insert_with(|| Entry::new(m.clone(), status));
        if e.status != status {
            e.set_status(status);
        }
        self.store.dirty = true;
    }
    pub fn check_update(&mut self) {
        if !matches!(self.upd, Upd::Checking | Upd::Downloading(_) | Upd::Ready(_)) {
            self.upd = Upd::Checking;
            self.job(|api, tx| tx.send(Msg::Update(update::check(api))));
        }
    }
    pub fn download_update(&mut self, rel: Release) {
        self.upd = Upd::Downloading(rel.version.clone());
        let dir = store::dirs().1.join("maj");
        self.job(move |api, tx| tx.send(Msg::UpdateReady(update::download(api, &rel, &dir))));
    }
}

pub struct App {
    sh: Shared,
    rx: Receiver<Msg>,
    nav: Vec<Page>,
    home: Remote<Home>,
    browse: pages::Browse,
    calendar: pages::Calendar,
    list: pages::ListState,
    settings: pages::SettingsState,
    details: HashMap<i64, DetailState>,
    focus_search: bool,
    saved: Instant,
    last_refresh: Option<Instant>,
    last_update: Option<Instant>,
    #[cfg(feature = "capture")]
    capture: Option<(PathBuf, Instant, bool)>,
}

impl App {
    pub fn new(cc: &eframe::CreationContext) -> App {
        let ctx = cc.egui_ctx.clone();
        theme::install(&ctx);
        let (data, cache): (PathBuf, PathBuf) = store::dirs();
        let api = Arc::new(Api::new(cache.clone()));
        let (tx, rx) = channel();
        let img = Images::new(&ctx, api.agent.clone(), cache.join("images"));
        #[allow(unused_mut)]
        let mut app = App {
            sh: Shared {
                api,
                tx: Tx(tx, ctx),
                img,
                store: Store::open(data),
                now: 0,
                goto: None,
                notices: vec![],
                upd: Upd::Idle,
                restart: false,
                importing: None,
            },
            rx,
            nav: vec![Page::Home],
            home: Remote::Idle,
            browse: Default::default(),
            calendar: Default::default(),
            list: Default::default(),
            settings: Default::default(),
            details: HashMap::new(),
            focus_search: false,
            saved: Instant::now(),
            last_refresh: None,
            last_update: None,
            #[cfg(feature = "capture")]
            capture: None,
        };
        #[cfg(feature = "capture")]
        app.capture_args();
        app
    }

    #[cfg(feature = "capture")]
    fn capture_args(&mut self) {
        let args: Vec<String> = std::env::args().collect();
        let Some(i) = args.iter().position(|a| a == "--capture") else { return };
        let page = match args[i + 1].as_str() {
            "explorer" => Page::Browse,
            "calendrier" => Page::Calendar,
            "liste" => Page::List,
            "stats" => Page::Stats,
            "reglages" => Page::Settings,
            "accueil" => Page::Home,
            other => {
                let (id, tab) = other.split_once(':').unwrap_or((other, "0"));
                let id = id.parse().expect("identifiant");
                self.details.entry(id).or_default().tab = tab.parse().expect("onglet");
                Page::Detail(id)
            }
        };
        self.nav = vec![page];
        self.capture = Some((args[i + 2].clone().into(), Instant::now(), false));
    }

    #[cfg(feature = "capture")]
    fn capture_step(&mut self, ctx: &egui::Context) {
        let Some((path, start, sent)) = &mut self.capture else { return };
        ctx.request_repaint_after(Duration::from_millis(100));
        if !*sent && start.elapsed() > Duration::from_secs(12) {
            *sent = true;
            let path = path.clone();
            ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::ScreenshotCallback::new(move |img| {
                let raw: Vec<u8> = img.pixels().iter().flat_map(|p| p.to_array()).collect();
                image::save_buffer(&path, &raw, img.width() as u32, img.height() as u32, image::ColorType::Rgba8).expect("capture");
                std::process::exit(0);
            })));
        }
    }

    fn receive(&mut self) {
        while let Ok(msg) = self.rx.try_recv() {
            let sh = &mut self.sh;
            match msg {
                Msg::Home(r) => self.home = Remote::from(r),
                Msg::Browse(generation, page, r) => self.browse.receive(generation, page, r),
                Msg::Calendar(from, r) => {
                    if from == self.calendar.from {
                        self.calendar.data = Remote::from(r);
                    }
                }
                Msg::Detail(id, r) => {
                    if let Ok(d) = &*r {
                        let m = d.media.clone();
                        sh.edit(id, |e| e.media = m);
                    }
                    self.details.entry(id).or_default().detail = Remote::from(*r);
                }
                Msg::MalInfo(id, r) => self.details.entry(id).or_default().mal = Remote::from(*r),
                Msg::MalStats(id, r) => self.details.entry(id).or_default().stats = Remote::from(r),
                Msg::Episodes(id, page, r) => self.details.entry(id).or_default().receive_episodes(page, r),
                Msg::Reviews(id, r) => self.details.entry(id).or_default().reviews = Remote::from(r),
                Msg::Random(Ok(id)) => sh.open(id),
                Msg::Random(Err(e)) => sh.notice(e),
                Msg::ImportStep(t) => sh.importing = Some(t),
                Msg::Imported(r) => {
                    sh.importing = None;
                    match r {
                        Err(e) => sh.notice(e),
                        Ok((list, missing)) => {
                            if let Err(e) = sh.store.backup() {
                                sh.notice(format!("Import annulé, sauvegarde impossible : {e}"));
                                continue;
                            }
                            let n = list.len();
                            for mut e in list {
                                if let Some(old) = sh.store.entries.get(&e.media.id) {
                                    e.favorite = old.favorite;
                                    if e.notes.is_empty() {
                                        e.notes = old.notes.clone();
                                    }
                                }
                                sh.store.entries.insert(e.media.id, e);
                            }
                            sh.store.dirty = true;
                            let extra = if missing > 0 { format!(" {missing} introuvables sur AniList ont été ignorés.") } else { String::new() };
                            sh.notice(format!("{n} animés importés.{extra}"));
                        }
                    }
                }
                Msg::Refreshed(list) => {
                    for m in list {
                        sh.edit(m.id, |e| e.media = m.clone());
                    }
                }
                Msg::Update(r) => match r {
                    Ok(Some(rel)) if sh.store.settings.auto_update && update::installed() => sh.download_update(rel),
                    Ok(Some(rel)) => sh.upd = Upd::Available(rel),
                    Ok(None) => sh.upd = Upd::UpToDate,
                    Err(e) => sh.upd = Upd::Failed(e),
                },
                Msg::UpdateReady(r) => sh.upd = r.map_or_else(Upd::Failed, Upd::Ready),
                Msg::Notice(t) => sh.notice(t),
            }
        }
    }

    /// Travail périodique : fiches des animés suivis, nouveaux épisodes, mises à jour, enregistrement.
    fn background(&mut self, ctx: &egui::Context) {
        let sh = &mut self.sh;
        let older = |t: Option<Instant>, h: u64| t.is_none_or(|t| t.elapsed() > Duration::from_secs(h * 3600));
        if older(self.last_refresh, 3) {
            self.last_refresh = Some(Instant::now());
            let ids: Vec<i64> = sh.store.entries.values().filter(|e| matches!(e.media.status.as_str(), "RELEASING" | "NOT_YET_RELEASED" | "HIATUS")).map(|e| e.media.id).collect();
            if !ids.is_empty() {
                sh.job(move |api, tx| {
                    if let Ok(list) = api.media_batch("id_in", &ids, |_| {}) {
                        tx.send(Msg::Refreshed(list));
                    }
                });
            }
        }
        if sh.store.settings.auto_update && older(self.last_update, 6) {
            self.last_update = Some(Instant::now());
            sh.check_update();
        }
        let now = sh.now;
        let fresh: Vec<(i64, u32, String)> = sh
            .store
            .entries
            .values()
            .filter(|e| e.status == Status::Watching)
            .filter_map(|e| {
                let (ep, at) = e.media.next?;
                let seen = sh.store.settings.notified.get(&e.media.id).is_some_and(|n| *n >= ep) || e.progress >= ep;
                (at <= now && now - at < 2 * 86400 && !seen).then(|| (e.media.id, ep, e.media.title(sh.store.settings.english_titles).to_owned()))
            })
            .collect();
        for (id, ep, title) in fresh {
            sh.store.settings.notified.insert(id, ep);
            sh.store.dirty = true;
            if sh.store.settings.notifications {
                toast(&title, &format!("L'épisode {ep} est sorti."));
            }
        }
        if sh.store.dirty && self.saved.elapsed() > Duration::from_secs(1) {
            self.saved = Instant::now();
            if let Err(e) = sh.store.save() {
                sh.notice(format!("Liste non enregistrée : {e}"));
                self.saved += Duration::from_secs(30);
            }
        }
        ctx.request_repaint_after(if sh.store.dirty { Duration::from_secs(1) } else { Duration::from_secs(30) });
    }

    fn sidebar(&mut self, ui: &mut egui::Ui) {
        let current = *self.nav.last().unwrap_or(&Page::Home);
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            ui.add_space(8.0);
            ui.label(RichText::new("Ani").font(bold(23.0)));
            ui.spacing_mut().item_spacing.x = 0.0;
            ui.add_space(-8.0);
            ui.label(RichText::new("Rust").font(bold(23.0)).color(ACCENT));
        });
        ui.add_space(16.0);
        for (page, ic, label) in [
            (Page::Home, icon::HOME, "Accueil"),
            (Page::Browse, icon::SEARCH, "Explorer"),
            (Page::Calendar, icon::CALENDAR, "Calendrier"),
            (Page::List, icon::LIST, "Ma liste"),
            (Page::Stats, icon::STATS, "Statistiques"),
            (Page::Settings, icon::SETTINGS, "Réglages"),
        ] {
            let on = current == page;
            let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 40.0), Sense::click());
            resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, on, label));
            if on || resp.hovered() || resp.has_focus() {
                ui.painter().rect_filled(r, 8, if on { HOVER } else { CARD });
            }
            let color = if on { TEXT } else { MUTED };
            ui.painter().text(r.left_center() + vec2(22.0, 0.0), Align2::CENTER_CENTER, ic, icons(16.0), if on { ACCENT } else { color });
            ui.painter().text(r.left_center() + vec2(42.0, 0.0), Align2::LEFT_CENTER, label, if on { bold(14.5) } else { regular(14.5) }, color);
            if resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                self.nav = vec![page];
            }
            ui.add_space(-4.0);
        }
        ui.with_layout(egui::Layout::bottom_up(egui::Align::Min), |ui| {
            ui.add_space(4.0);
            match &self.sh.upd {
                Upd::Ready(r) => {
                    let v = r.version.clone();
                    if primary(ui, icon::REFRESH, "Redémarrer").clicked() {
                        self.sh.restart = true;
                    }
                    ui.label(RichText::new(format!("Version {v} prête")).size(13.0));
                }
                Upd::Downloading(v) => {
                    ui.label(RichText::new(format!("Téléchargement de la {v}…")).size(13.0).color(MUTED));
                }
                Upd::Available(_)
                    if button(ui, icon::DOWNLOAD, "Mise à jour").clicked() => {
                        self.nav = vec![Page::Settings];
                    }
                _ => {}
            }
        });
    }

    fn topbar(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            if self.nav.len() > 1 && icon_button(ui, icon::BACK, "Retour (Échap)", true).clicked() {
                self.nav.pop();
            }
            let field = egui::TextEdit::singleline(&mut self.browse.filters.search)
                .hint_text("Rechercher un animé (Ctrl+F)")
                .desired_width((ui.available_width() - 180.0).clamp(200.0, 460.0))
                .margin(Margin::symmetric(12, 8));
            let r = ui.add(field);
            if std::mem::take(&mut self.focus_search) {
                r.request_focus();
            }
            if r.changed() && !self.browse.filters.search.trim().is_empty() && self.nav.last() != Some(&Page::Browse) {
                self.sh.goto = Some(Page::Browse);
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if button(ui, icon::SHUFFLE, "Au hasard").on_hover_text("Ouvrir un animé bien noté choisi au hasard").clicked() {
                    self.sh.job(|api, tx| tx.send(Msg::Random(api.random())));
                }
            });
        });
    }

    fn notices(&mut self, ctx: &egui::Context) {
        self.sh.notices.retain(|n| n.1.elapsed() < Duration::from_secs(7));
        if self.sh.notices.is_empty() {
            return;
        }
        ctx.request_repaint_after(Duration::from_millis(500));
        egui::Area::new(egui::Id::unique("messages")).anchor(Align2::RIGHT_BOTTOM, vec2(-20.0, -20.0)).order(egui::Order::Foreground).show(ctx, |ui| {
            for (text, _) in &self.sh.notices {
                Frame::new().fill(HOVER).stroke(egui::Stroke::new(1.0, LINE)).corner_radius(10).inner_margin(Margin::symmetric(16, 12)).show(ui, |ui| {
                    ui.set_max_width(380.0);
                    ui.label(text);
                });
            }
        });
    }
}

pub fn toast(title: &str, body: &str) {
    let mut n = notify_rust::Notification::new();
    n.summary(title).body(body);
    // Cet identifiant n'existe qu'avec le raccourci créé par l'installateur.
    if update::installed() {
        n.app_id("mathisadv.AniRust");
    }
    std::thread::spawn(move || {
        let _ = n.show();
    });
}

impl eframe::App for App {
    fn logic(&mut self, ctx: &egui::Context, _: &mut eframe::Frame) {
        self.sh.now = chrono::Utc::now().timestamp();
        self.receive();
        self.background(ctx);
        if self.sh.restart {
            self.sh.restart = false;
            if let Upd::Ready(r) = &self.sh.upd {
                let result = self.sh.store.save().map_err(|e| format!("Liste non enregistrée : {e}")).and_then(|_| update::install(r, true));
                match result {
                    Ok(()) => {
                        self.sh.upd = Upd::Idle;
                        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                    }
                    Err(e) => self.sh.upd = Upd::Failed(e),
                }
            }
        }
        #[cfg(feature = "capture")]
        self.capture_step(ctx);
    }

    fn ui(&mut self, ui: &mut egui::Ui, _: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.sh.img.begin_frame(&ctx);
        let (find, back) = ctx.input(|i| (i.modifiers.command && i.key_pressed(Key::F), i.key_pressed(Key::Escape) || i.pointer.button_clicked(egui::PointerButton::Extra1) || (i.modifiers.alt && i.key_pressed(Key::ArrowLeft))));
        self.focus_search |= find;
        if back && self.nav.len() > 1 && !ctx.any_popup_open() {
            self.nav.pop();
        }

        egui::Panel::left("menu").exact_size(196.0).resizable(false).show_separator_line(false).frame(Frame::new().fill(PANEL).inner_margin(12)).show(ui, |ui| self.sidebar(ui));
        egui::Panel::top("barre").show_separator_line(false).frame(Frame::new().fill(BG).inner_margin(Margin { left: 28, right: 28, top: 14, bottom: 10 })).show(ui, |ui| self.topbar(ui));

        let page = *self.nav.last().unwrap_or(&Page::Home);
        egui::CentralPanel::default().frame(Frame::new().fill(BG)).show(ui, |ui| {
            ScrollArea::vertical().id_salt(("page", format!("{page:?}"))).auto_shrink(false).show(ui, |ui| {
                Frame::new().inner_margin(Margin { left: 28, right: 28, top: 6, bottom: 32 }).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    let sh = &mut self.sh;
                    match page {
                        Page::Home => pages::home(ui, sh, &mut self.home),
                        Page::Browse => self.browse.show(ui, sh),
                        Page::Calendar => self.calendar.show(ui, sh),
                        Page::List => self.list.show(ui, sh),
                        Page::Stats => pages::stats(ui, sh),
                        Page::Settings => self.settings.show(ui, sh),
                        Page::Detail(id) => self.details.entry(id).or_default().show(ui, sh, id),
                    }
                });
            });
        });
        if let Some(p) = self.sh.goto.take()
            && self.nav.last() != Some(&p)
        {
            self.nav.push(p);
            if self.nav.len() > 40 {
                self.nav.remove(1);
            }
        }
        self.notices(&ctx);
    }

    fn on_exit(&mut self, _: Option<&eframe::glow::Context>) {
        if self.sh.store.dirty {
            let _ = self.sh.store.save();
        }
        // Mise à jour déjà téléchargée : elle s'installe après la fermeture.
        if let Upd::Ready(r) = &self.sh.upd
            && self.sh.store.settings.auto_update
        {
            let _ = update::install(r, false);
        }
    }
}
