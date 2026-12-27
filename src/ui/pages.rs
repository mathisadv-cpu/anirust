use super::{Msg, Page, Remote, Shared, Upd, theme::{icon, *}, toast, widgets::*};
use crate::{
    api::{Filters, Home, Res, SORTS, current_season},
    model::*,
    store::{Entry, Status},
    transfer, update,
};
use chrono::{Datelike, Local, TimeZone};
use eframe::egui::{self, Color32, Frame, Margin, Rect, RichText, Sense, Ui, pos2, vec2};
use std::{
    collections::BTreeMap,
    time::{Duration, Instant},
};

fn plain(list: &[Media]) -> Vec<(&Media, Option<String>)> {
    list.iter().map(|m| (m, None)).collect()
}

pub fn home(ui: &mut Ui, sh: &mut Shared, state: &mut Remote<Home>) {
    if matches!(state, Remote::Idle) {
        *state = Remote::Loading;
        sh.job(|api, tx| tx.send(Msg::Home(api.home(false))));
    }
    let now = sh.now;
    let mut current: Vec<Entry> = sh.store.entries.values().filter(|e| e.status == Status::Watching).cloned().collect();
    current.sort_by_key(|e| (e.behind(now) == 0, -e.updated));

    if let Remote::Done(h) = state
        && let Some(m) = h.trending.iter().find(|m| !m.banner.is_empty())
    {
        hero(ui, sh, m);
    }
    if !current.is_empty() {
        let items: Vec<_> = current
            .iter()
            .map(|e| {
                let line = match (e.behind(now), e.media.next) {
                    (0, Some((ep, at))) => format!("Ép. {ep} {}", until(at - now)),
                    (0, None) => format!("Épisode {} vu", e.progress),
                    (1, _) => "1 épisode à voir".into(),
                    (n, _) => format!("{n} épisodes à voir"),
                };
                (&e.media, Some(line))
            })
            .collect();
        rail(ui, sh, "Continuer", &items);
    }
    match state {
        Remote::Done(h) => {
            let (s, y) = current_season(0);
            rail(ui, sh, "Tendances", &plain(&h.trending));
            rail(ui, sh, &format!("Cette saison · {} {y}", season_name(s)), &plain(&h.season));
            rail(ui, sh, "Bientôt", &plain(&h.upcoming));
            rail(ui, sh, "Les mieux notés", &plain(&h.top));
            rail(ui, sh, "Films", &plain(&h.movies));
        }
        Remote::Failed(e) => {
            if failure(ui, &e.clone()) {
                *state = Remote::Loading;
                sh.job(|api, tx| tx.send(Msg::Home(api.home(true))));
            }
        }
        _ => loading(ui),
    }
}

fn hero(ui: &mut Ui, sh: &mut Shared, m: &Media) {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 280.0), Sense::hover());
    cover(ui, sh, &m.banner, r, 14, 1600);
    gradient(ui, Rect::from_min_max(r.min, pos2(r.left() + r.width() * 0.75, r.bottom())), BG.gamma_multiply(0.96), Color32::TRANSPARENT, true);
    let w = (r.width() * 0.55).min(620.0);
    let mut inner = ui.new_child(egui::UiBuilder::new().max_rect(Rect::from_min_size(r.min + vec2(26.0, 24.0), vec2(w, 225.0))));
    let u = &mut inner;
    u.label(RichText::new("Numéro 1 des tendances").font(bold(13.5)).color(ACCENT));
    let y = u.cursor().top();
    let h = clipped(u, pos2(u.min_rect().left(), y), w, 2, m.title(sh.store.settings.english_titles), bold(29.0), TEXT);
    u.add_space(h);
    let facts = [m.score.map(|s| format!("{s} %")), Some(m.genres.iter().take(3).map(|g| genre(g)).collect::<Vec<_>>().join(", ")), m.next.map(|(e, at)| format!("Ép. {e} {}", until(at - sh.now)))];
    muted(u, facts.into_iter().flatten().filter(|t| !t.is_empty()).collect::<Vec<_>>().join("  ·  "));
    let y = u.cursor().top();
    let h = clipped(u, pos2(u.min_rect().left(), y), w, if h > 45.0 { 2 } else { 3 }, &m.description.replace('\n', " "), regular(14.0), TEXT);
    u.add_space(h + 12.0);
    u.horizontal(|ui| {
        if primary(ui, "", "Voir la fiche").clicked() {
            sh.open(m.id);
        }
        if !sh.store.entries.contains_key(&m.id) && button(ui, icon::ADD, "À voir").clicked() {
            sh.add(m, Status::Planning);
        }
    });
    ui.add_space(20.0);
}

#[derive(Default)]
pub struct Browse {
    pub filters: Filters,
    asked: Option<Filters>,
    changed: Option<Instant>,
    generation: u64,
    items: Vec<Media>,
    page: u32,
    more: bool,
    busy: bool,
    error: Option<String>,
    all_genres: bool,
}

impl Browse {
    pub fn receive(&mut self, generation: u64, page: u32, r: Res<(Vec<Media>, bool)>) {
        if generation != self.generation {
            return;
        }
        self.busy = false;
        match r {
            Ok((list, more)) => {
                if page == 1 {
                    self.items.clear();
                }
                for m in list {
                    if !self.items.iter().any(|x| x.id == m.id) {
                        self.items.push(m);
                    }
                }
                (self.page, self.more, self.error) = (page, more, None);
            }
            Err(e) => self.error = Some(e),
        }
    }

    fn load(&mut self, sh: &Shared, page: u32) {
        self.busy = true;
        self.error = None;
        let (f, g) = (self.asked.clone().unwrap_or_default(), self.generation);
        sh.job(move |api, tx| tx.send(Msg::Browse(g, page, api.browse(&f, page))));
    }

    pub fn show(&mut self, ui: &mut Ui, sh: &mut Shared) {
        page_title(ui, "Explorer");
        ui.horizontal_wrapped(|ui| {
            let f = &mut self.filters;
            let opts = |all: &'static str, t: &[(&'static str, &'static str)]| std::iter::once((String::new(), all)).chain(t.iter().map(|(k, v)| (k.to_string(), *v))).collect::<Vec<_>>();
            combo(ui, "tri", &mut f.sort, &SORTS.iter().enumerate().map(|(i, s)| (i, s.1)).collect::<Vec<_>>(), 140.0);
            combo(ui, "format", &mut f.format, &opts("Tous les formats", &FORMATS), 140.0);
            combo(ui, "etat", &mut f.status, &opts("Tous les états", &STATES), 130.0);
            combo(ui, "saison", &mut f.season, &opts("Toute saison", &SEASONS), 115.0);
            let last = Local::now().year() + 1;
            let names: Vec<(i32, String)> = (1960..=last).rev().map(|y| (y, y.to_string())).collect();
            let years: Vec<(Option<i32>, &str)> = std::iter::once((None, "Toute année")).chain(names.iter().map(|(y, t)| (Some(*y), t.as_str()))).collect();
            combo(ui, "annee", &mut f.year, &years, 110.0);
            combo(ui, "note", &mut f.min_score, &[(0, "Toute note"), (6, "60 % et plus"), (7, "70 % et plus"), (8, "80 % et plus"), (9, "90 % et plus")], 115.0);
        });
        ui.horizontal_wrapped(|ui| {
            let f = &mut self.filters;
            for (key, name) in GENRES.iter().take(if self.all_genres { GENRES.len() } else { 8 }) {
                let on = f.genres.iter().any(|g| g == key);
                if chip(ui, name, on).clicked() {
                    if on { f.genres.retain(|g| g != key) } else { f.genres.push(key.to_string()) }
                }
            }
            if ui.link(if self.all_genres { "Moins de genres" } else { "Plus de genres" }).clicked() {
                self.all_genres = !self.all_genres;
            }
            let search = f.search.clone();
            if *f != (Filters { search: search.clone(), ..Default::default() }) && ui.link("Effacer les filtres").clicked() {
                *f = Filters { search, ..Default::default() };
            }
        });
        ui.add_space(10.0);

        // On attend une courte pause dans la frappe avant d'interroger le service.
        if self.asked.as_ref() != Some(&self.filters) {
            let typing = self.asked.as_ref().is_some_and(|a| a.search != self.filters.search);
            let since = *self.changed.get_or_insert_with(Instant::now);
            if ui.input(|i| i.events.iter().any(|e| matches!(e, egui::Event::Text(_) | egui::Event::Key { .. }))) {
                self.changed = Some(Instant::now());
            }
            if !typing || since.elapsed() > Duration::from_millis(400) {
                self.changed = None;
                self.asked = Some(self.filters.clone());
                self.generation += 1;
                self.load(sh, 1);
            } else {
                ui.ctx().request_repaint_after(Duration::from_millis(120));
            }
        }

        let first = self.busy && self.page <= 1 && (self.items.is_empty() || self.error.is_some());
        grid(ui, sh, &plain(&self.items));
        if let Some(e) = self.error.clone() {
            if failure(ui, &e) {
                self.load(sh, if self.items.is_empty() { 1 } else { self.page + 1 });
            }
        } else if first {
            loading(ui);
        } else if self.items.is_empty() && !self.busy {
            ui.add_space(30.0);
            muted(ui, "Aucun animé ne correspond. Essayez un autre titre ou retirez un filtre.");
        } else if self.more {
            let near = ui.cursor().top() < ui.clip_rect().bottom() + 900.0;
            if near && !self.busy {
                self.load(sh, self.page + 1);
            }
            loading(ui);
        }
    }
}

pub struct Calendar {
    pub from: i64,
    week: i64,
    day: usize,
    mine: bool,
    pub data: Remote<Vec<Airing>>,
}
impl Default for Calendar {
    fn default() -> Self {
        Calendar { from: 0, week: 0, day: Local::now().weekday().num_days_from_monday() as usize, mine: false, data: Remote::Idle }
    }
}

const DAYS: [&str; 7] = ["Lun.", "Mar.", "Mer.", "Jeu.", "Ven.", "Sam.", "Dim."];

fn midnight(d: chrono::NaiveDate) -> i64 {
    let t = d.and_hms_opt(0, 0, 0).expect("minuit");
    Local.from_local_datetime(&t).earliest().map_or_else(|| t.and_utc().timestamp(), |t| t.timestamp())
}

impl Calendar {
    pub fn show(&mut self, ui: &mut Ui, sh: &mut Shared) {
        let today = Local::now().date_naive();
        let monday = today - chrono::Days::new(today.weekday().num_days_from_monday() as u64) + chrono::Duration::days(self.week * 7);
        let from = midnight(monday);
        if self.from != from {
            (self.from, self.data) = (from, Remote::Idle);
        }
        if matches!(self.data, Remote::Idle) {
            self.data = Remote::Loading;
            sh.job(move |api, tx| tx.send(Msg::Calendar(from, api.calendar(from))));
        }
        ui.horizontal(|ui| {
            page_title(ui, "Calendrier");
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if icon_button(ui, icon::RIGHT, "Semaine suivante", self.week < 4).clicked() {
                    self.week += 1;
                }
                if icon_button(ui, icon::LEFT, "Semaine précédente", self.week > -4).clicked() {
                    self.week -= 1;
                }
                if self.week != 0 && button(ui, "", "Cette semaine").clicked() {
                    self.week = 0;
                }
                ui.checkbox(&mut self.mine, "Ma liste seulement");
            });
        });
        ui.horizontal_wrapped(|ui| {
            for (i, name) in DAYS.iter().enumerate() {
                let d = monday + chrono::Days::new(i as u64);
                let label = if d == today { "Aujourd'hui".into() } else { format!("{name} {:02}/{:02}", d.day(), d.month()) };
                if chip(ui, &label, i == self.day).clicked() {
                    self.day = i;
                }
            }
        });
        ui.add_space(12.0);
        let day = monday + chrono::Days::new(self.day as u64);
        let (a, b) = (midnight(day), midnight(day + chrono::Days::new(1)));
        match &self.data {
            Remote::Done(list) => {
                let list: Vec<&Airing> = list.iter().filter(|x| (a..b).contains(&x.at) && (!self.mine || sh.store.entries.contains_key(&x.media.id))).collect();
                if list.is_empty() {
                    muted(ui, if self.mine { "Aucun animé de votre liste ce jour-là." } else { "Aucune diffusion connue ce jour-là." });
                }
                let cols = (ui.available_width() / 340.0).floor().max(1.0);
                let w = (ui.available_width() - 14.0 * (cols - 1.0)) / cols;
                for row in list.chunks(cols as usize) {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 14.0;
                        for x in row {
                            airing(ui, sh, x, w);
                        }
                    });
                    ui.add_space(5.0);
                }
            }
            Remote::Failed(e) => {
                if failure(ui, &e.clone()) {
                    self.data = Remote::Idle;
                }
            }
            _ => loading(ui),
        }
    }
}

fn airing(ui: &mut Ui, sh: &mut Shared, x: &Airing, w: f32) {
    let (r, resp) = ui.allocate_exact_size(vec2(w, 92.0), Sense::click());
    if !ui.is_rect_visible(r) {
        return;
    }
    let title = x.media.title(sh.store.settings.english_titles).to_owned();
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &title));
    ui.painter().rect_filled(r, 10, if resp.hovered() || resp.has_focus() { HOVER } else { PANEL });
    cover(ui, sh, &x.media.cover, Rect::from_min_size(r.min + vec2(8.0, 8.0), vec2(54.0, 76.0)), 6, 330);
    let time = Local.timestamp_opt(x.at, 0).single().map(|t| t.format("%H:%M").to_string()).unwrap_or_default();
    let left = r.left() + 76.0;
    ui.painter().text(pos2(left, r.top() + 11.0), egui::Align2::LEFT_TOP, time, bold(15.0), if x.at <= sh.now { GREEN } else { TEXT });
    let state = if x.at <= sh.now { "sorti".into() } else { until(x.at - sh.now) };
    ui.painter().text(pos2(left + 48.0, r.top() + 13.0), egui::Align2::LEFT_TOP, format!("Ép. {}  ·  {state}", x.episode), regular(13.0), MUTED);
    let mark = sh.store.entries.get(&x.media.id).map(|e| e.status);
    clipped(ui, pos2(left, r.top() + 36.0), r.right() - left - 26.0, 2, &title, bold(14.0), TEXT);
    if let Some(s) = mark {
        ui.painter().circle_filled(r.right_top() + vec2(-16.0, 16.0), 5.0, status_color(s));
    }
    if resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
        sh.open(x.media.id);
    }
}

#[derive(Default)]
pub struct ListState {
    status: Option<Status>,
    favorites: bool,
    filter: String,
    sort: usize,
}

impl ListState {
    pub fn show(&mut self, ui: &mut Ui, sh: &mut Shared) {
        page_title(ui, "Ma liste");
        if sh.store.entries.is_empty() {
            ui.add_space(30.0);
            ui.label("Votre liste est vide.");
            muted(ui, "Ajoutez un animé depuis sa fiche, ou importez votre liste MyAnimeList ou AniList.");
            ui.horizontal(|ui| {
                if primary(ui, icon::DOWNLOAD, "Importer une liste").clicked() {
                    sh.goto = Some(Page::Settings);
                }
                if button(ui, icon::SEARCH, "Explorer").clicked() {
                    sh.goto = Some(Page::Browse);
                }
            });
            return;
        }
        ui.horizontal_wrapped(|ui| {
            let count = |s: Status| sh.store.entries.values().filter(|e| e.status == s).count();
            if chip(ui, &format!("Tout  {}", sh.store.entries.len()), self.status.is_none() && !self.favorites).clicked() {
                (self.status, self.favorites) = (None, false);
            }
            for s in Status::ALL {
                if chip(ui, &format!("{}  {}", s.label(), count(s)), self.status == Some(s)).clicked() {
                    (self.status, self.favorites) = (Some(s), false);
                }
            }
            let favs = sh.store.entries.values().filter(|e| e.favorite).count();
            if chip(ui, &format!("Favoris  {favs}"), self.favorites).clicked() {
                (self.status, self.favorites) = (None, true);
            }
        });
        ui.horizontal(|ui| {
            ui.add(egui::TextEdit::singleline(&mut self.filter).hint_text("Filtrer ma liste").desired_width(240.0).margin(Margin::symmetric(12, 7)));
            combo(ui, "tri-liste", &mut self.sort, &[(0, "Modifiés récemment"), (1, "Titre"), (2, "Ma note"), (3, "Note du public"), (4, "Épisodes à voir")], 170.0);
        });
        ui.add_space(8.0);
        let (now, en) = (sh.now, sh.store.settings.english_titles);
        let q = self.filter.trim().to_lowercase();
        let mut list: Vec<Entry> = sh
            .store
            .entries
            .values()
            .filter(|e| self.status.is_none_or(|s| s == e.status) && (!self.favorites || e.favorite))
            .filter(|e| q.is_empty() || [&e.media.romaji, &e.media.english, &e.media.native].iter().any(|t| t.to_lowercase().contains(&q)))
            .cloned()
            .collect();
        match self.sort {
            1 => list.sort_by_cached_key(|e| e.media.title(en).to_lowercase()),
            2 => list.sort_by(|a, b| b.score.total_cmp(&a.score)),
            3 => list.sort_by_key(|e| std::cmp::Reverse(e.media.score)),
            4 => list.sort_by_key(|e| std::cmp::Reverse(e.behind(now))),
            _ => list.sort_by_key(|e| std::cmp::Reverse(e.updated)),
        }
        if list.is_empty() {
            muted(ui, "Aucun animé ici.");
        }
        const H: f32 = 78.0;
        let (area, _) = ui.allocate_exact_size(vec2(ui.available_width(), H * list.len() as f32), Sense::hover());
        let clip = ui.clip_rect();
        let first = ((clip.top() - area.top()) / H).floor().max(0.0) as usize;
        let last = ((clip.bottom() - area.top()) / H).ceil().max(0.0) as usize;
        for (i, e) in list.iter().enumerate().take(last).skip(first) {
            let r = Rect::from_min_size(area.min + vec2(0.0, i as f32 * H), vec2(area.width(), H - 8.0));
            row(ui, sh, e, r);
        }
    }
}

fn row(ui: &mut Ui, sh: &mut Shared, e: &Entry, r: Rect) {
    let id = e.media.id;
    let resp = ui.interact(r, ui.scope_id().with(("ligne", id)), Sense::click());
    let title = e.media.title(sh.store.settings.english_titles).to_owned();
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &title));
    ui.painter().rect_filled(r, 10, if resp.hovered() || resp.has_focus() { HOVER } else { PANEL });
    cover(ui, sh, &e.media.cover, Rect::from_min_size(r.min + vec2(7.0, 7.0), vec2(40.0, 56.0)), 5, 330);
    let left = r.left() + 62.0;
    let right = 330.0;
    clipped(ui, pos2(left, r.top() + 13.0), r.width() - 62.0 - right, 1, &title, bold(14.5), TEXT);
    let behind = e.behind(sh.now);
    let extra = match behind {
        0 => String::new(),
        1 if e.status == Status::Watching => "  ·  1 épisode à voir".into(),
        n if e.status == Status::Watching => format!("  ·  {n} épisodes à voir"),
        _ => String::new(),
    };
    ui.painter().circle_filled(pos2(left + 4.0, r.top() + 47.0), 4.0, status_color(e.status));
    clipped(ui, pos2(left + 15.0, r.top() + 37.0), r.width() - 77.0 - right, 1, &format!("{}{extra}", e.status.label()), regular(13.0), MUTED);
    let mut inner = ui.new_child(egui::UiBuilder::new().max_rect(Rect::from_min_max(pos2(r.right() - right, r.top()), r.max - vec2(14.0, 0.0))).layout(egui::Layout::right_to_left(egui::Align::Center)));
    let u = &mut inner;
    let done = e.media.episodes.is_some_and(|n| e.progress >= n);
    if icon_button(u, icon::ADD, "Un épisode de plus", !done).clicked() {
        sh.edit(id, |e| e.set_progress(e.progress + 1));
    }
    let total = e.media.episodes.map_or("?".into(), |n| n.to_string());
    let bar = u.allocate_exact_size(vec2(120.0, 40.0), Sense::hover()).0;
    let p = u.painter();
    p.text(bar.left_top() + vec2(0.0, 4.0), egui::Align2::LEFT_TOP, format!("{} / {total}", e.progress), regular(13.0), TEXT);
    let track = Rect::from_min_size(bar.left_top() + vec2(0.0, 28.0), vec2(bar.width(), 4.0));
    p.rect_filled(track, 2, LINE);
    if let Some(n) = e.media.episodes.filter(|n| *n > 0) {
        p.rect_filled(Rect::from_min_size(track.min, vec2(track.width() * (e.progress as f32 / n as f32).min(1.0), 4.0)), 2, ACCENT);
    }
    u.add_space(12.0);
    let score = u.allocate_exact_size(vec2(56.0, 40.0), Sense::hover()).0;
    if e.score > 0.0 {
        u.painter().text(score.left_center(), egui::Align2::LEFT_CENTER, icon::STAR, icons(13.0), GOLD);
        u.painter().text(score.left_center() + vec2(20.0, 0.0), egui::Align2::LEFT_CENTER, e.score.to_string().replace('.', ","), bold(15.0), TEXT);
    }
    if e.favorite {
        u.label(RichText::new(icon::HEART_FULL).font(icons(14.0)).color(ACCENT));
    }
    if resp.clicked() {
        sh.open(id);
    }
}

pub fn stats(ui: &mut Ui, sh: &mut Shared) {
    page_title(ui, "Statistiques");
    let list: Vec<&Entry> = sh.store.entries.values().collect();
    if list.is_empty() {
        muted(ui, "Vos statistiques apparaîtront ici dès que votre liste contiendra des animés.");
        return;
    }
    let episodes: u64 = list.iter().map(|e| e.progress as u64).sum();
    let minutes: u64 = list.iter().map(|e| e.progress as u64 * e.media.duration.unwrap_or(24) as u64).sum();
    let rated: Vec<f32> = list.iter().map(|e| e.score).filter(|s| *s > 0.0).collect();
    let mean = if rated.is_empty() { "–".into() } else { format!("{:.2}", rated.iter().sum::<f32>() / rated.len() as f32).replace('.', ",") };
    let started = list.iter().filter(|e| e.status != Status::Planning).count();
    let done = list.iter().filter(|e| e.status == Status::Completed).count();
    let left: u64 = list.iter().filter(|e| matches!(e.status, Status::Watching | Status::Planning)).map(|e| e.media.episodes.unwrap_or(0).saturating_sub(e.progress) as u64 * e.media.duration.unwrap_or(24) as u64).sum();
    let time = |m: u64| if m >= 1440 { format!("{:.1} jours", m as f64 / 1440.0).replace('.', ",") } else { format!("{} h", m / 60) };
    let tiles = [
        (time(minutes), "passés à regarder"),
        (thousands(episodes), "épisodes vus"),
        (done.to_string(), "animés terminés"),
        (mean, "note moyenne sur 10"),
        (format!("{} %", done * 100 / started.max(1)), "des animés commencés sont terminés"),
        (time(left), "pour finir ma liste"),
    ];
    let cols = if ui.available_width() > 900.0 { 3.0 } else { 2.0 };
    let w = (ui.available_width() - 12.0 * (cols - 1.0)) / cols;
    for row in tiles.chunks(cols as usize) {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 12.0;
            for (v, l) in row {
                tile(ui, w, v, l);
            }
        });
    }
    ui.add_space(14.0);
    let mut scores: Vec<(String, u64)> = (1..=10).map(|n| (n.to_string(), 0)).collect();
    for s in &rated {
        scores[(s.round() as usize).clamp(1, 10) - 1].1 += 1;
    }
    let mut genres: BTreeMap<&str, u64> = BTreeMap::new();
    let mut years: BTreeMap<i32, u64> = BTreeMap::new();
    let mut studios: BTreeMap<&str, u64> = BTreeMap::new();
    for e in list.iter().filter(|e| e.status != Status::Planning) {
        for g in &e.media.genres {
            *genres.entry(genre(g)).or_default() += 1;
        }
        if let Some(y) = e.media.year {
            *years.entry(y).or_default() += 1;
        }
        if !e.media.studio.is_empty() {
            *studios.entry(&e.media.studio).or_default() += 1;
        }
    }
    let top = |m: BTreeMap<&str, u64>| {
        let mut v: Vec<(String, u64)> = m.into_iter().map(|(k, n)| (k.to_owned(), n)).collect();
        v.sort_by_key(|x| std::cmp::Reverse(x.1));
        v.truncate(10);
        v
    };
    let status: Vec<(String, u64)> = Status::ALL.iter().map(|s| (s.label().to_owned(), list.iter().filter(|e| e.status == *s).count() as u64)).collect();
    let years: Vec<(String, u64)> = match (years.keys().next(), years.keys().last()) {
        // Les années sans animé restent visibles ; au-delà de 14, seules les plus récentes sont montrées.
        (Some(a), Some(b)) => (*a.max(&(b - 13))..=*b).map(|y| (y.to_string(), years.get(&y).copied().unwrap_or(0))).collect(),
        _ => vec![],
    };
    let (genres, studios) = (top(genres), top(studios));
    let half = (ui.available_width() - 20.0) / 2.0;
    type Block<'a> = (&'a str, Box<dyn FnMut(&mut Ui) + 'a>);
    let mut pair = |id: &str, a: Block, b: Block| {
        ui.push_id(id, |ui| {
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = 20.0;
                for (title, mut f) in [a, b] {
                    ui.vertical(|ui| {
                        ui.set_width(half);
                        ui.spacing_mut().item_spacing.x = 8.0;
                        ui.push_id(title, |ui| {
                            heading(ui, title);
                            f(ui);
                        });
                    });
                }
            });
        });
        ui.add_space(22.0);
    };
    pair("a", ("Mes notes", Box::new(|ui| columns_chart(ui, &scores, "animés"))), ("Par état", Box::new(|ui| bars_chart(ui, &status))));
    pair("b", ("Genres les plus vus", Box::new(|ui| bars_chart(ui, &genres))), ("Studios les plus vus", Box::new(|ui| bars_chart(ui, &studios))));
    if years.len() > 1 {
        heading(ui, "Années de sortie des animés vus");
        columns_chart(ui, &years, "animés sortis");
    }
}

#[derive(Default)]
pub struct SettingsState {
    mal: String,
    anilist: String,
}

fn field_label(ui: &mut Ui, text: &str) {
    let (r, _) = ui.allocate_exact_size(vec2(100.0, 32.0), Sense::hover());
    ui.painter().text(r.left_center(), egui::Align2::LEFT_CENTER, text, regular(14.5), TEXT);
}

fn section(ui: &mut Ui, title: &str, f: impl FnOnce(&mut Ui)) {
    ui.add_space(6.0);
    heading(ui, title);
    Frame::new().fill(PANEL).corner_radius(12).inner_margin(18).show(ui, |ui| {
        ui.set_width(ui.available_width().min(760.0));
        f(ui);
    });
    ui.add_space(8.0);
}

impl SettingsState {
    pub fn show(&mut self, ui: &mut Ui, sh: &mut Shared) {
        page_title(ui, "Réglages");
        section(ui, "Importer ma liste", |ui| {
            if let Some(step) = &sh.importing {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(step);
                });
                return;
            }
            muted(ui, "L'import remplace la progression des animés déjà présents et garde tous les autres.");
            let line = |ui: &mut Ui, label: &str, hint: &str, value: &mut String| {
                ui.horizontal(|ui| {
                    field_label(ui, label);
                    let r = ui.add(egui::TextEdit::singleline(value).hint_text(hint).desired_width(260.0).margin(Margin::symmetric(10, 7)));
                    let enter = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                    (button(ui, icon::DOWNLOAD, "Importer").clicked() || enter) && !value.trim().is_empty()
                })
                .inner
            };
            if line(ui, "MyAnimeList", "Pseudo (liste publique)", &mut self.mal) {
                let user = self.mal.trim().to_owned();
                sh.importing = Some("Lecture de la liste MyAnimeList…".into());
                sh.job(move |api, tx| tx.send(Msg::Imported(api.mal_list(&user).and_then(|l| resolve(api, tx, l)))));
            }
            if line(ui, "AniList", "Pseudo (liste publique)", &mut self.anilist) {
                let user = self.anilist.trim().to_owned();
                sh.importing = Some("Lecture de la liste AniList…".into());
                sh.job(move |api, tx| tx.send(Msg::Imported(api.import_anilist(&user).map(|l| (l, 0)))));
            }
            ui.horizontal(|ui| {
                field_label(ui, "Fichier");
                if button(ui, icon::OPEN, "Choisir un export MyAnimeList (.xml, .gz)").clicked() {
                    sh.job(|api, tx| {
                        let Some(path) = rfd::FileDialog::new().add_filter("Export MyAnimeList", &["xml", "gz"]).pick_file() else { return };
                        tx.send(Msg::ImportStep("Lecture du fichier…".into()));
                        let list = std::fs::read(path).map_err(|e| format!("Fichier illisible : {e}")).and_then(|b| transfer::read_xml(&b));
                        tx.send(Msg::Imported(list.and_then(|l| resolve(api, tx, l))));
                    });
                }
            });
        });
        section(ui, "Exporter ma liste", |ui| {
            muted(ui, "Le fichier XML peut être importé sur myanimelist.net. Le fichier JSON contient tout.");
            ui.horizontal(|ui| {
                let some = !sh.store.entries.is_empty();
                ui.add_enabled_ui(some, |ui| {
                    if button(ui, icon::OPEN, "XML MyAnimeList").clicked() {
                        let (xml, skipped) = transfer::write_xml(sh.store.entries.values());
                        save_as(sh, "anirust-liste.xml", xml.into_bytes(), skipped);
                    }
                    if button(ui, icon::OPEN, "JSON").clicked() {
                        save_as(sh, "anirust-liste.json", sh.store.json(), 0);
                    }
                });
            });
        });
        section(ui, "Affichage", |ui| {
            let s = &mut sh.store.settings;
            let a = ui.checkbox(&mut s.english_titles, "Afficher les titres anglais quand ils existent").changed();
            let b = ui.checkbox(&mut s.hide_spoilers, "Masquer les avis qui dévoilent l'histoire").changed();
            sh.store.dirty |= a || b;
        });
        section(ui, "Notifications", |ui| {
            let c = ui.checkbox(&mut sh.store.settings.notifications, "Me prévenir quand un épisode d'un animé « En cours » sort").changed();
            sh.store.dirty |= c;
            muted(ui, "Fonctionne tant qu'AniRust est ouvert, même réduit.");
            if button(ui, "", "Envoyer une notification d'essai").clicked() {
                toast("AniRust", "Les notifications fonctionnent.");
            }
        });
        section(ui, "Mises à jour", |ui| {
            ui.label(format!("Version {}", env!("CARGO_PKG_VERSION")));
            let c = ui.checkbox(&mut sh.store.settings.auto_update, "Télécharger et installer les mises à jour automatiquement").changed();
            sh.store.dirty |= c;
            let mut get = None;
            match &sh.upd {
                Upd::Checking => drop(muted(ui, "Recherche en cours…")),
                Upd::UpToDate => drop(muted(ui, "Vous avez la dernière version.")),
                Upd::Failed(e) => drop(ui.label(e)),
                Upd::Downloading(v) => drop(muted(ui, format!("Téléchargement de la version {v}…"))),
                Upd::Ready(r) => drop(ui.label(format!("La version {} s'installera à la fermeture.", r.version))),
                Upd::Available(rel) => {
                    ui.label(format!("La version {} est disponible.", rel.version));
                    if update::installed() {
                        if primary(ui, icon::DOWNLOAD, "Télécharger").clicked() {
                            get = Some(rel.clone());
                        }
                    } else {
                        ui.hyperlink_to("Télécharger l'installateur", update::RELEASES);
                    }
                }
                Upd::Idle => {}
            }
            if let Some(rel) = get {
                sh.download_update(rel);
            }
            ui.horizontal(|ui| {
                if matches!(sh.upd, Upd::Ready(_)) && primary(ui, icon::REFRESH, "Redémarrer maintenant").clicked() {
                    sh.restart = true;
                }
                if button(ui, icon::REFRESH, "Rechercher une mise à jour").clicked() {
                    sh.check_update();
                }
            });
        });
        section(ui, "À propos", |ui| {
            ui.label("AniRust est un projet personnel, sans lien avec MyAnimeList ni AniList.");
            muted(ui, "Catalogue : AniList. Notes, épisodes et avis MyAnimeList : Tenrai ou Jikan. Votre liste reste sur ce PC.");
            ui.hyperlink_to("Code source sur GitHub", "https://github.com/mathisadv-cpu/anirust");
        });
    }
}

fn resolve(api: &crate::api::Api, tx: &super::Tx, list: Vec<crate::api::MalEntry>) -> Res<(Vec<Entry>, usize)> {
    let total = list.len();
    api.resolve(list, |n| tx.send(Msg::ImportStep(format!("Recherche des fiches… {n} / {total}"))))
}

fn save_as(sh: &Shared, name: &'static str, bytes: Vec<u8>, skipped: usize) {
    sh.job(move |_, tx| {
        let Some(path) = rfd::FileDialog::new().set_file_name(name).save_file() else { return };
        let extra = if skipped > 0 { format!(" {skipped} animés absents de MyAnimeList n'y figurent pas.") } else { String::new() };
        tx.send(Msg::Notice(match std::fs::write(&path, bytes) {
            Ok(()) => format!("Liste exportée.{extra}"),
            Err(e) => format!("Export impossible : {e}"),
        }));
    });
}

