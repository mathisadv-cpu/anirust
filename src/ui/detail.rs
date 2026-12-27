use super::{Msg, Remote, Shared, theme::{icon, *}, widgets::*};
use crate::{api::Res, model::*, store::Status};
use eframe::egui::{self, Color32, Frame, Margin, Rect, RichText, Sense, Ui, pos2, vec2};

pub struct DetailState {
    pub detail: Remote<Detail>,
    pub mal: Remote<MalInfo>,
    pub stats: Remote<MalStats>,
    pub reviews: Remote<Vec<Review>>,
    episodes: Vec<Episode>,
    ep_page: u32,
    ep_more: bool,
    ep_busy: bool,
    ep_error: Option<String>,
    pub tab: usize,
    shown: Vec<usize>,
}

impl Default for DetailState {
    fn default() -> Self {
        DetailState {
            detail: Remote::Idle,
            mal: Remote::Idle,
            stats: Remote::Idle,
            reviews: Remote::Idle,
            episodes: vec![],
            ep_page: 0,
            ep_more: false,
            ep_busy: false,
            ep_error: None,
            tab: 0,
            shown: vec![],
        }
    }
}

const TABS: [&str; 5] = ["Aperçu", "Épisodes", "Personnages", "Statistiques", "Avis"];

impl DetailState {
    pub fn receive_episodes(&mut self, page: u32, r: Res<(Vec<Episode>, bool)>) {
        self.ep_busy = false;
        match r {
            Ok((list, more)) => {
                self.episodes.extend(list);
                (self.ep_page, self.ep_more, self.ep_error) = (page, more, None);
            }
            Err(e) => self.ep_error = Some(e),
        }
    }

    fn load_episodes(&mut self, sh: &Shared, id: i64, mal: i64) {
        let page = self.ep_page + 1;
        (self.ep_busy, self.ep_error) = (true, None);
        sh.job(move |api, tx| tx.send(Msg::Episodes(id, page, api.mal_episodes(mal, page))));
    }

    pub fn show(&mut self, ui: &mut Ui, sh: &mut Shared, id: i64) {
        if matches!(self.detail, Remote::Idle) {
            self.detail = Remote::Loading;
            sh.job(move |api, tx| tx.send(Msg::Detail(id, Box::new(api.detail(id)))));
        }
        let d = match &self.detail {
            Remote::Done(d) => d.clone(),
            Remote::Failed(e) => {
                if failure(ui, &e.clone()) {
                    self.detail = Remote::Idle;
                }
                return;
            }
            _ => return loading(ui),
        };
        let mal = d.media.mal;
        if let (Some(mal), Remote::Idle) = (mal, &self.mal) {
            self.mal = Remote::Loading;
            sh.job(move |api, tx| tx.send(Msg::MalInfo(id, Box::new(api.mal_info(mal)))));
        }

        let full = ui.max_rect().x_range().expand(28.0);
        let top = ui.cursor().top() - 6.0;
        let banner = Rect::from_x_y_ranges(full, top..=top + 250.0);
        cover(ui, sh, if d.media.banner.is_empty() { &d.media.cover } else { &d.media.banner }, banner, 0, 1600);
        gradient(ui, banner, BG.gamma_multiply(0.35), BG, false);
        ui.add_space(90.0);

        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = 28.0;
            ui.vertical(|ui| {
                ui.set_width(220.0);
                ui.spacing_mut().item_spacing.x = 8.0;
                self.side(ui, sh, &d);
            });
            ui.vertical(|ui| {
                ui.set_width(ui.available_width());
                ui.spacing_mut().item_spacing.x = 8.0;
                self.body(ui, sh, &d, id, mal);
            });
        });
    }

    fn side(&mut self, ui: &mut Ui, sh: &mut Shared, d: &Detail) {
        let (m, id) = (&d.media, d.media.id);
        let (r, _) = ui.allocate_exact_size(vec2(220.0, 312.0), Sense::hover());
        cover(ui, sh, &m.cover, r, 12, 460);
        ui.add_space(6.0);
        if let Some(e) = sh.store.entries.get(&id).cloned() {
            Frame::new().fill(PANEL).corner_radius(12).inner_margin(12).show(ui, |ui| {
                ui.set_width(196.0);
                let mut status = e.status;
                if combo(ui, "statut", &mut status, &Status::ALL.map(|s| (s, s.label())), 172.0) {
                    sh.edit(id, |e| e.set_status(status));
                }
                ui.horizontal(|ui| {
                    if icon_button(ui, icon::REMOVE, "Un épisode de moins", e.progress > 0).clicked() {
                        sh.edit(id, |e| e.set_progress(e.progress - 1));
                    }
                    let mut n = e.progress;
                    let suffix = m.episodes.map_or(String::new(), |t| format!(" / {t}"));
                    let field = ui.add_sized([100.0, 32.0], egui::DragValue::new(&mut n).range(0..=m.episodes.unwrap_or(9999)).prefix("Ép. ").suffix(suffix).speed(0.1).update_while_editing(false));
                    if field.on_hover_text("Cliquez pour saisir un nombre").changed() {
                        sh.edit(id, |e| e.set_progress(n));
                    }
                    if icon_button(ui, icon::ADD, "Un épisode de plus", m.episodes.is_none_or(|t| e.progress < t)).clicked() {
                        sh.edit(id, |e| e.set_progress(e.progress + 1));
                    }
                });
                let names: Vec<(i32, String)> = (0..=20).rev().map(|n| (n, if n == 0 { "Pas de note".into() } else { format!("Ma note : {}", (n as f32 / 2.0).to_string().replace('.', ",")) })).collect();
                let mut half = (e.score * 2.0).round() as i32;
                if combo(ui, "ma-note", &mut half, &names.iter().map(|(n, t)| (*n, t.as_str())).collect::<Vec<_>>(), 172.0) {
                    sh.edit(id, |e| {
                        e.score = half as f32 / 2.0;
                        e.updated = chrono::Utc::now().timestamp();
                    });
                }
                let mut notes = e.notes.clone();
                if ui.add(egui::TextEdit::multiline(&mut notes).hint_text("Mes notes personnelles").desired_rows(2).desired_width(180.0)).changed() {
                    sh.edit(id, |e| e.notes = notes);
                }
                ui.horizontal(|ui| {
                    let (ic, hint) = if e.favorite { (icon::HEART_FULL, "Retirer des favoris") } else { (icon::HEART, "Ajouter aux favoris") };
                    if icon_button(ui, ic, hint, true).clicked() {
                        sh.edit(id, |e| e.favorite = !e.favorite);
                    }
                    let key = ui.scope_id().with(("retirer", id));
                    let armed = ui.data(|x| x.get_temp::<bool>(key)).unwrap_or(false);
                    let clicked = if armed { primary(ui, icon::DELETE, "Confirmer").clicked() } else { icon_button(ui, icon::DELETE, "Retirer de ma liste", true).clicked() };
                    if clicked {
                        if armed {
                            sh.store.entries.remove(&id);
                            sh.store.dirty = true;
                        }
                        ui.data_mut(|x| x.insert_temp(key, !armed));
                    }
                });
            });
        } else {
            ui.horizontal(|ui| {
                if primary(ui, icon::ADD, "À voir").clicked() {
                    sh.add(m, Status::Planning);
                }
                if button(ui, icon::PLAY, "En cours").clicked() {
                    sh.add(m, Status::Watching);
                }
            });
            if button(ui, "", "Déjà vu en entier").clicked() {
                sh.add(m, Status::Completed);
            }
        }
        ui.add_space(8.0);
        let season = [season_name(&m.season).to_owned(), m.year.map_or(String::new(), |y| y.to_string())].join(" ");
        let mal = self.mal.get();
        for (label, value) in [
            ("Format", format_name(&m.format).to_owned()),
            ("État", state_name(&m.status).to_owned()),
            ("Épisodes", m.episodes.map_or(String::new(), |n| n.to_string())),
            ("Durée", m.duration.map_or(String::new(), |n| format!("{n} min"))),
            ("Diffusion", d.dates.clone()),
            ("Saison", season.trim().to_owned()),
            ("Studio", m.studio.clone()),
            ("Origine", source_name(&d.source).to_owned()),
            ("Classification", mal.map_or(String::new(), |i| i.rating.clone())),
            ("Titre original", m.native.clone()),
            ("Autres titres", d.synonyms.iter().take(3).cloned().collect::<Vec<_>>().join("\n")),
        ] {
            if !value.is_empty() {
                ui.label(RichText::new(label).size(12.5).color(MUTED));
                ui.add_space(-7.0);
                ui.add(egui::Label::new(value).wrap());
            }
        }
    }

    fn body(&mut self, ui: &mut Ui, sh: &mut Shared, d: &Detail, id: i64, mal: Option<i64>) {
        let m = &d.media;
        let en = sh.store.settings.english_titles;
        ui.add(egui::Label::new(RichText::new(m.title(en)).font(bold(31.0))).wrap().selectable(true));
        let other = m.title(!en);
        if other != m.title(en) {
            muted(ui, other);
        }
        ui.add_space(4.0);
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 26.0;
            let mut score = |value: String, label: String| {
                ui.vertical(|ui| {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 7.0;
                        ui.label(RichText::new(icon::STAR).font(icons(16.0)).color(GOLD));
                        ui.label(RichText::new(value).font(bold(25.0)));
                    });
                    ui.add_space(-8.0);
                    muted(ui, label);
                });
            };
            match &self.mal {
                Remote::Done(i) => {
                    let rank = i.rank.map_or(String::new(), |r| format!(" · n° {}", thousands(r)));
                    score(i.score.map_or("–".into(), |s| format!("{s:.2}").replace('.', ",")), format!("MyAnimeList{rank}"));
                }
                Remote::Failed(_) => score("–".into(), "MyAnimeList indisponible".into()),
                Remote::Loading => score("…".into(), "MyAnimeList".into()),
                Remote::Idle => {}
            }
            score(m.score.map_or("–".into(), |s| format!("{s} %")), "AniList".into());
            if let Some(i) = self.mal.get() {
                ui.vertical(|ui| {
                    ui.label(RichText::new(thousands(i.members)).font(bold(25.0)));
                    ui.add_space(-8.0);
                    muted(ui, "membres MyAnimeList");
                });
            }
        });
        if let Some((ep, at)) = m.next {
            ui.label(RichText::new(format!("Épisode {ep} {}", until(at - sh.now))).font(bold(14.5)).color(GREEN));
        }
        ui.horizontal_wrapped(|ui| {
            if let Some(t) = &d.trailer
                && button(ui, icon::PLAY, "Bande-annonce").clicked()
            {
                ui.ctx().open_url(egui::OpenUrl::new_tab(t));
            }
            for (site, url, _) in d.links.iter().filter(|l| l.2) {
                if button(ui, icon::OPEN, site).on_hover_text(url).clicked() {
                    ui.ctx().open_url(egui::OpenUrl::new_tab(url));
                }
            }
        });
        ui.add_space(6.0);
        ui.horizontal_wrapped(|ui| {
            for (i, name) in TABS.iter().enumerate() {
                if chip(ui, name, self.tab == i).clicked() {
                    self.tab = i;
                }
            }
        });
        ui.add_space(8.0);
        match (self.tab, mal) {
            (0, _) => self.overview(ui, sh, d),
            (2, _) => people(ui, sh, d),
            (_, None) => drop(muted(ui, "Cet animé n'a pas de fiche MyAnimeList.")),
            (1, Some(mal)) => self.show_episodes(ui, sh, id, mal),
            (3, Some(mal)) => self.show_stats(ui, sh, d, id, mal),
            (_, Some(mal)) => self.show_reviews(ui, sh, id, mal),
        }
    }

    fn overview(&self, ui: &mut Ui, sh: &mut Shared, d: &Detail) {
        ui.scope(|ui| {
            ui.set_max_width(780.0);
            let text = if d.media.description.is_empty() { "Pas de résumé." } else { &d.media.description };
            ui.add(egui::Label::new(RichText::new(text).size(15.0).line_height(Some(22.0))).wrap().selectable(true));
        });
        ui.add_space(6.0);
        ui.horizontal_wrapped(|ui| {
            for g in &d.media.genres {
                tag(ui, genre(g), TEXT);
            }
            for (t, rank) in &d.tags {
                tag(ui, t, MUTED).on_hover_text(format!("Pertinence : {rank} %"));
            }
        });
        ui.add_space(14.0);
        let rel: Vec<_> = d.relations.iter().map(|(kind, m)| (m, Some(kind.clone()))).collect();
        rail(ui, sh, "Dans le même univers", &rel);
        rail(ui, sh, "Si vous aimez", &d.recommendations.iter().map(|m| (m, None)).collect::<Vec<_>>());
        if let Some(i) = self.mal.get() {
            for (title, songs) in [("Génériques de début", &i.openings), ("Génériques de fin", &i.endings)] {
                if !songs.is_empty() {
                    heading(ui, title);
                    for song in songs {
                        ui.horizontal(|ui| {
                            let query: String = song.split_once(": ").map_or(song.as_str(), |s| s.1).split(" (ep").next().unwrap_or(song).replace('"', "");
                            if icon_button(ui, icon::PLAY, "Chercher sur YouTube", true).clicked() {
                                let q: String = query.bytes().map(|b| if b.is_ascii_alphanumeric() { (b as char).to_string() } else { format!("%{b:02X}") }).collect();
                                ui.ctx().open_url(egui::OpenUrl::new_tab(format!("https://www.youtube.com/results?search_query={q}")));
                            }
                            ui.add(egui::Label::new(song).wrap());
                        });
                    }
                    ui.add_space(12.0);
                }
            }
            if !i.background.is_empty() {
                heading(ui, "Le saviez-vous ?");
                ui.scope(|ui| {
                    ui.set_max_width(780.0);
                    ui.label(&i.background);
                });
            }
        }
        if !d.staff.is_empty() {
            ui.add_space(12.0);
            heading(ui, "Équipe");
            for (name, role) in &d.staff {
                ui.horizontal_wrapped(|ui| {
                    ui.label(RichText::new(name).font(bold(14.0)));
                    muted(ui, role);
                });
            }
        }
        let others: Vec<_> = d.links.iter().filter(|l| !l.2).collect();
        if !others.is_empty() || d.media.mal.is_some() {
            ui.add_space(12.0);
            heading(ui, "Liens");
            ui.horizontal_wrapped(|ui| {
                if let Some(mal) = d.media.mal {
                    ui.hyperlink_to("MyAnimeList", format!("https://myanimelist.net/anime/{mal}"));
                }
                ui.hyperlink_to("AniList", format!("https://anilist.co/anime/{}", d.media.id));
                for (site, url, _) in others {
                    ui.hyperlink_to(site, url);
                }
            });
        }
    }

    fn show_episodes(&mut self, ui: &mut Ui, sh: &mut Shared, id: i64, mal: i64) {
        if self.ep_page == 0 && !self.ep_busy && self.ep_error.is_none() {
            self.load_episodes(sh, id, mal);
        }
        let entry = sh.store.entries.get(&id).map(|e| e.progress);
        const H: f32 = 58.0;
        let (area, _) = ui.allocate_exact_size(vec2(ui.available_width(), H * self.episodes.len() as f32), Sense::hover());
        for (i, e) in self.episodes.iter().enumerate() {
            let r = Rect::from_min_size(area.min + vec2(0.0, i as f32 * H), vec2(area.width(), H - 6.0));
            if !ui.is_rect_visible(r) {
                continue;
            }
            let seen = entry.is_some_and(|p| p >= e.number);
            ui.painter().rect_filled(r, 8, PANEL);
            ui.painter().text(pos2(r.left() + 28.0, r.center().y), egui::Align2::CENTER_CENTER, e.number, bold(15.0), if seen { GREEN } else { TEXT });
            let w = r.width() - 60.0 - 190.0;
            clipped(ui, pos2(r.left() + 58.0, r.top() + 7.0), w, 1, &e.title, bold(14.0), if seen { MUTED } else { TEXT });
            let kind = if e.filler { "  ·  Hors histoire (filler)" } else if e.recap { "  ·  Récapitulatif" } else { "" };
            clipped(ui, pos2(r.left() + 58.0, r.top() + 27.0), w, 1, &format!("{}{kind}", e.aired), regular(12.5), if e.filler { GOLD } else { MUTED });
            if let Some(s) = e.score {
                ui.painter().text(pos2(r.right() - 172.0, r.center().y), egui::Align2::LEFT_CENTER, icon::STAR, icons(13.0), GOLD);
                ui.painter().text(pos2(r.right() - 152.0, r.center().y), egui::Align2::LEFT_CENTER, format!("{s:.2} / 5").replace('.', ","), regular(14.0), TEXT);
            }
            if entry.is_some() {
                let b = Rect::from_center_size(pos2(r.right() - 48.0, r.center().y), vec2(74.0, 32.0));
                let text = if seen { "Vu" } else { "Marquer vu" };
                let resp = ui.put(b.expand2(vec2(8.0, 0.0)), egui::Button::new(RichText::new(text).size(12.5).color(if seen { GREEN } else { TEXT })));
                if resp.on_hover_text(if seen { "Revenir juste avant cet épisode" } else { "Marquer comme vu jusqu'à cet épisode" }).clicked() {
                    let n = if seen { e.number.saturating_sub(1) } else { e.number };
                    sh.edit(id, |x| x.set_progress(n));
                }
            }
        }
        if self.ep_busy {
            loading(ui);
        } else if let Some(e) = self.ep_error.clone() {
            if failure(ui, &e) {
                self.load_episodes(sh, id, mal);
            }
        } else if self.episodes.is_empty() {
            muted(ui, "La liste des épisodes n'est pas encore publiée.");
        } else if self.ep_more && button(ui, "", "Afficher les épisodes suivants").clicked() {
            self.load_episodes(sh, id, mal);
        }
    }

    fn show_stats(&mut self, ui: &mut Ui, sh: &mut Shared, d: &Detail, id: i64, mal: i64) {
        if matches!(self.stats, Remote::Idle) {
            self.stats = Remote::Loading;
            sh.job(move |api, tx| tx.send(Msg::MalStats(id, api.mal_stats(mal))));
        }
        match &self.stats {
            Remote::Done(s) => {
                let w = ((ui.available_width() - 24.0) / 3.0).floor();
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 12.0;
                    let i = self.mal.get();
                    tile(ui, w, &i.and_then(|i| i.popularity).map_or("–".into(), |p| format!("n° {}", thousands(p))), "en popularité");
                    tile(ui, w, &i.map_or("–".into(), |i| thousands(i.voters)), "votes MyAnimeList");
                    tile(ui, w, &thousands(d.favourites), "favoris AniList");
                });
                ui.add_space(12.0);
                heading(ui, "Répartition des notes MyAnimeList");
                let votes: Vec<_> = s.votes.iter().enumerate().map(|(i, n)| ((i + 1).to_string(), *n)).collect();
                columns_chart(ui, &votes, "votes");
                ui.add_space(12.0);
                heading(ui, "Où en sont les membres");
                let v: Vec<_> = ["En cours", "Terminé", "En pause", "Abandonné", "À voir"].iter().zip(s.viewers).map(|(l, n)| (l.to_string(), n)).collect();
                bars_chart(ui, &v);
            }
            Remote::Failed(e) => {
                if failure(ui, &e.clone()) {
                    self.stats = Remote::Idle;
                }
            }
            _ => loading(ui),
        }
    }

    fn show_reviews(&mut self, ui: &mut Ui, sh: &mut Shared, id: i64, mal: i64) {
        if matches!(self.reviews, Remote::Idle) {
            self.reviews = Remote::Loading;
            sh.job(move |api, tx| tx.send(Msg::Reviews(id, api.mal_reviews(mal))));
        }
        match &self.reviews {
            Remote::Done(list) => {
                if list.is_empty() {
                    muted(ui, "Pas encore d'avis.");
                }
                for (i, r) in list.iter().enumerate() {
                    Frame::new().fill(PANEL).corner_radius(12).inner_margin(Margin::same(16)).show(ui, |ui| {
                        ui.set_width(ui.available_width().min(780.0));
                        ui.horizontal(|ui| {
                            ui.label(RichText::new(&r.user).font(bold(14.5)));
                            ui.label(RichText::new(icon::STAR).font(icons(13.0)).color(GOLD));
                            ui.label(format!("{} / 10", r.score));
                            muted(ui, &r.date);
                        });
                        let open = self.shown.contains(&i);
                        if r.spoiler && sh.store.settings.hide_spoilers && !open {
                            muted(ui, "Cet avis dévoile l'histoire.");
                        } else {
                            let cut: String = if open { r.text.clone() } else { r.text.chars().take(420).collect() };
                            let dots = if cut.len() < r.text.len() { "…" } else { "" };
                            ui.add(egui::Label::new(cut + dots).wrap());
                        }
                        ui.horizontal(|ui| {
                            if (r.spoiler || r.text.chars().count() > 420) && ui.link(if open { "Réduire" } else { "Lire l'avis" }).clicked() {
                                if open { self.shown.retain(|x| *x != i) } else { self.shown.push(i) }
                            }
                            if r.url.starts_with("https://myanimelist.net/") {
                                ui.hyperlink_to("Voir sur MyAnimeList", &r.url);
                            }
                        });
                    });
                }
            }
            Remote::Failed(e) => {
                if failure(ui, &e.clone()) {
                    self.reviews = Remote::Idle;
                }
            }
            _ => loading(ui),
        }
    }
}

fn tag(ui: &mut Ui, text: &str, color: Color32) -> egui::Response {
    let g = ui.painter().layout_no_wrap(text.to_owned(), regular(13.0), color);
    let (r, resp) = ui.allocate_exact_size(g.size() + vec2(18.0, 8.0), Sense::hover());
    ui.painter().rect_filled(r, 6, CARD);
    ui.painter().galley(r.min + vec2(9.0, 4.0), g, color);
    resp
}

fn people(ui: &mut Ui, sh: &mut Shared, d: &Detail) {
    if d.cast.is_empty() {
        muted(ui, "Aucun personnage répertorié.");
    }
    let cols = (ui.available_width() / 380.0).floor().max(1.0);
    let w = (ui.available_width() - 12.0 * (cols - 1.0)) / cols;
    for row in d.cast.chunks(cols as usize) {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 12.0;
            for p in row {
                let (r, _) = ui.allocate_exact_size(vec2(w, 84.0), Sense::hover());
                if !ui.is_rect_visible(r) {
                    continue;
                }
                ui.painter().rect_filled(r, 10, PANEL);
                cover(ui, sh, &p.image, Rect::from_min_size(r.min, vec2(60.0, 84.0)), 10, 230);
                let half = r.width() / 2.0 - if p.voice.is_empty() { 0.0 } else { 70.0 };
                clipped(ui, r.min + vec2(72.0, 14.0), half, 2, &p.name, bold(14.0), TEXT);
                clipped(ui, r.min + vec2(72.0, 56.0), half, 1, &p.role, regular(12.5), MUTED);
                if !p.voice.is_empty() {
                    cover(ui, sh, &p.voice_image, Rect::from_min_size(pos2(r.right() - 60.0, r.top()), vec2(60.0, 84.0)), 10, 230);
                    clipped(ui, pos2(r.center().x + 6.0, r.top() + 14.0), half, 2, &p.voice, regular(14.0), TEXT);
                    clipped(ui, pos2(r.center().x + 6.0, r.top() + 56.0), half, 1, "Voix japonaise", regular(12.5), MUTED);
                }
            }
        });
    }
}
