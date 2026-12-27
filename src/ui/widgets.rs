use super::{Shared, theme::*};
use crate::{
    model::{Media, format_name},
    store::Status,
};
use eframe::egui::{self, Align2, Button, Color32, CornerRadius, Mesh, Rect, Response, RichText, Sense, Stroke, StrokeKind, Ui, pos2, text::LayoutJob, vec2};

/// Texte coupé par « … » au-delà de `rows` lignes. Renvoie la hauteur occupée.
pub fn clipped(ui: &Ui, pos: egui::Pos2, width: f32, rows: usize, text: &str, font: egui::FontId, color: Color32) -> f32 {
    let mut job = LayoutJob::simple(text.to_owned(), font, color, width);
    job.wrap.max_rows = rows;
    let galley = ui.painter().layout_job(job);
    let h = galley.size().y;
    ui.painter().galley(pos, galley, color);
    h
}

/// Image recadrée pour remplir `rect`, avec un fond uni pendant le chargement.
pub fn cover(ui: &Ui, sh: &mut Shared, url: &str, rect: Rect, radius: u8, px: u32) {
    let r = CornerRadius::same(radius);
    ui.painter().rect_filled(rect, r, CARD);
    if let Some((tex, alpha)) = sh.img.get(ui.ctx(), url, px) {
        let (size, want) = (tex.resolution_vec2(), rect.aspect_ratio());
        let uv = if size.x / size.y > want {
            let w = want * size.y / size.x;
            Rect::from_min_max(pos2(0.5 - w / 2.0, 0.0), pos2(0.5 + w / 2.0, 1.0))
        } else {
            let h = size.x / size.y / want;
            Rect::from_min_max(pos2(0.0, 0.5 - h / 2.0), pos2(1.0, 0.5 + h / 2.0))
        };
        egui::Image::from_texture((tex.id(), rect.size())).uv(uv).corner_radius(r).tint(Color32::WHITE.gamma_multiply(alpha)).paint_at(ui, rect);
    }
}

/// Dégradé vertical ou horizontal entre deux couleurs.
pub fn gradient(ui: &Ui, rect: Rect, from: Color32, to: Color32, horizontal: bool) {
    let mut m = Mesh::default();
    m.colored_vertex(rect.left_top(), from);
    m.colored_vertex(rect.right_top(), if horizontal { to } else { from });
    m.colored_vertex(rect.right_bottom(), to);
    m.colored_vertex(rect.left_bottom(), if horizontal { from } else { to });
    m.add_triangle(0, 1, 2);
    m.add_triangle(0, 2, 3);
    ui.painter().add(m);
}

pub fn status_color(s: Status) -> Color32 {
    match s {
        Status::Watching => GREEN,
        Status::Completed => Color32::from_rgb(0x6F, 0xA8, 0xF0),
        Status::Paused => GOLD,
        Status::Dropped => ACCENT,
        Status::Planning => MUTED,
    }
}

const POSTER_TEXT: f32 = 66.0;
pub fn poster_height(w: f32) -> f32 {
    w * 1.42 + POSTER_TEXT
}

/// Affiche d'un animé : image, note, état dans la liste, titre et une ligne d'information.
pub fn poster(ui: &mut Ui, sh: &mut Shared, m: &Media, rect: Rect, line: Option<&str>) -> Response {
    let resp = ui.interact(rect, ui.scope_id().with(("affiche", m.id, rect.min.x as i32, rect.min.y as i32)), Sense::click());
    let title = m.title(sh.store.settings.english_titles).to_owned();
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &title));
    let hover = ui.ctx().animate_bool_with_time(resp.id, resp.hovered() || resp.has_focus(), 0.12);
    let img = Rect::from_min_size(rect.min, vec2(rect.width(), rect.width() * 1.42));
    cover(ui, sh, &m.cover, img.translate(vec2(0.0, -3.0 * hover)), 10, 330);
    let img = img.translate(vec2(0.0, -3.0 * hover));
    let p = ui.painter();
    if hover > 0.0 {
        p.rect_stroke(img, 10, Stroke::new(2.0, ACCENT.gamma_multiply(hover)), StrokeKind::Inside);
    }
    if let Some(score) = m.score {
        let g = p.layout_no_wrap(format!("{score} %"), bold(12.5), TEXT);
        let tag = Rect::from_min_size(img.min + vec2(8.0, 8.0), g.size() + vec2(12.0, 5.0));
        p.rect_filled(tag, 6, Color32::from_black_alpha(200));
        p.galley(tag.min + vec2(6.0, 2.5), g, TEXT);
    }
    if let Some(e) = sh.store.entries.get(&m.id) {
        let text = match e.status {
            Status::Watching => format!("Ép. {}", e.progress),
            s => s.label().into(),
        };
        let g = p.layout_no_wrap(text, bold(12.0), TEXT);
        let tag = Rect::from_min_size(pos2(img.left() + 8.0, img.bottom() - 30.0), g.size() + vec2(25.0, 5.0));
        p.rect_filled(tag, 6, Color32::from_black_alpha(205));
        p.circle_filled(pos2(tag.left() + 10.0, tag.center().y), 4.0, status_color(e.status));
        p.galley(tag.min + vec2(19.0, 2.5), g, TEXT);
    }
    let y = rect.top() + rect.width() * 1.42 + 7.0;
    let h = clipped(ui, pos2(rect.left(), y), rect.width(), 2, &title, bold(13.5), TEXT);
    let auto = || [m.year.map(|y| y.to_string()), Some(format_name(&m.format).to_owned()).filter(|f| !f.is_empty())].into_iter().flatten().collect::<Vec<_>>().join(" · ");
    let line = line.map_or_else(auto, str::to_owned);
    clipped(ui, pos2(rect.left(), y + h + 1.0), rect.width(), 1, &line, regular(12.5), MUTED);
    if resp.clicked() {
        sh.open(m.id);
    }
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

const GAP: f32 = 16.0;
fn columns(width: f32) -> (usize, f32) {
    let n = ((width + GAP) / (158.0 + GAP)).floor().max(1.0);
    (n as usize, ((width + GAP) / n - GAP).floor())
}

/// Grille d'affiches ; seules les lignes visibles sont dessinées.
pub fn grid(ui: &mut Ui, sh: &mut Shared, items: &[(&Media, Option<String>)]) {
    let (cols, w) = columns(ui.available_width());
    let h = poster_height(w) + 10.0;
    let rows = items.len().div_ceil(cols);
    let (area, _) = ui.allocate_exact_size(vec2(ui.available_width(), h * rows as f32), Sense::hover());
    let clip = ui.clip_rect();
    let first = ((clip.top() - area.top()) / h).floor().max(0.0) as usize;
    let last = ((clip.bottom() - area.top()) / h).ceil().max(0.0) as usize;
    for (i, (m, line)) in items.iter().enumerate().take(last * cols).skip(first * cols) {
        let at = area.min + vec2((i % cols) as f32 * (w + GAP), (i / cols) as f32 * h);
        poster(ui, sh, m, Rect::from_min_size(at, vec2(w, h - 10.0)), line.as_deref());
    }
}

/// Rangée d'affiches avec des flèches pour passer à la suite.
pub fn rail(ui: &mut Ui, sh: &mut Shared, title: &str, items: &[(&Media, Option<String>)]) {
    if items.is_empty() {
        return;
    }
    let (cols, w) = columns(ui.available_width());
    let id = ui.scope_id().with(("rangee", title));
    let mut start = ui.data(|d| d.get_temp::<usize>(id)).unwrap_or(0).min(items.len().saturating_sub(1));
    ui.horizontal(|ui| {
        heading(ui, title);
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if items.len() > cols {
                if icon_button(ui, icon::RIGHT, "Suivants", start + cols < items.len()).clicked() {
                    start = (start + cols).min(items.len() - cols);
                }
                if icon_button(ui, icon::LEFT, "Précédents", start > 0).clicked() {
                    start = start.saturating_sub(cols);
                }
            }
        });
    });
    ui.data_mut(|d| d.insert_temp(id, start));
    ui.add_space(4.0);
    let (area, _) = ui.allocate_exact_size(vec2(ui.available_width(), poster_height(w)), Sense::hover());
    if ui.is_rect_visible(area) {
        for (i, (m, line)) in items.iter().skip(start).take(cols).enumerate() {
            let at = area.min + vec2(i as f32 * (w + GAP), 0.0);
            poster(ui, sh, m, Rect::from_min_size(at, vec2(w, area.height())), line.as_deref());
        }
    }
    ui.add_space(18.0);
}

pub fn heading(ui: &mut Ui, text: &str) {
    ui.label(RichText::new(text).font(bold(19.0)));
}
pub fn page_title(ui: &mut Ui, text: &str) {
    ui.label(RichText::new(text).font(bold(27.0)));
}
pub fn muted(ui: &mut Ui, text: impl Into<String>) -> Response {
    ui.label(RichText::new(text).color(MUTED))
}

pub fn icon_button(ui: &mut Ui, icon: &str, hint: &str, enabled: bool) -> Response {
    let r = ui.add_enabled(enabled, Button::new(RichText::new(icon).font(icons(14.0))).min_size(vec2(32.0, 32.0)));
    r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, enabled, hint));
    r.on_hover_text(hint)
}

fn with_icon(icon: &str, text: &str, color: Color32) -> LayoutJob {
    let mut job = LayoutJob::default();
    let fmt = |font| egui::TextFormat { font_id: font, color, valign: egui::Align::Center, ..Default::default() };
    if !icon.is_empty() {
        job.append(icon, 0.0, fmt(icons(14.0)));
    }
    job.append(text, if icon.is_empty() { 0.0 } else { 9.0 }, fmt(bold(14.0)));
    job
}
pub fn button(ui: &mut Ui, icon: &str, text: &str) -> Response {
    ui.add(Button::new(with_icon(icon, text, TEXT)))
}
pub fn primary(ui: &mut Ui, icon: &str, text: &str) -> Response {
    ui.add(Button::new(with_icon(icon, text, Color32::WHITE)).fill(FILL))
}
pub fn chip(ui: &mut Ui, text: &str, on: bool) -> Response {
    let r = ui.add(Button::new(RichText::new(text).size(13.5).color(if on { Color32::WHITE } else { TEXT })).fill(if on { FILL } else { CARD }).corner_radius(16));
    r.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, on, text));
    r
}

pub fn loading(ui: &mut Ui) {
    ui.add_space(60.0);
    ui.vertical_centered(|ui| ui.add(egui::Spinner::new().size(30.0).color(ACCENT)));
}

/// Message d'erreur ; renvoie vrai si l'on demande à réessayer.
pub fn failure(ui: &mut Ui, message: &str) -> bool {
    ui.add_space(40.0);
    ui.vertical_centered(|ui| {
        ui.label(message);
        button(ui, icon::REFRESH, "Réessayer").clicked()
    })
    .inner
}

pub fn combo<T: PartialEq + Clone>(ui: &mut Ui, id: &str, value: &mut T, options: &[(T, &str)], width: f32) -> bool {
    let before = value.clone();
    let text = options.iter().find(|(v, _)| v == value).map_or("", |(_, t)| t);
    egui::ComboBox::from_id_salt(id).selected_text(text).width(width).height(360.0).show_ui(ui, |ui| {
        for (v, t) in options {
            ui.selectable_value(value, v.clone(), *t);
        }
    });
    *value != before
}

/// Chiffre clé avec son libellé.
pub fn tile(ui: &mut Ui, width: f32, value: &str, label: &str) {
    let (r, _) = ui.allocate_exact_size(vec2(width, 78.0), Sense::hover());
    ui.painter().rect_filled(r, 10, PANEL);
    ui.painter().text(r.min + vec2(16.0, 12.0), Align2::LEFT_TOP, value, bold(23.0), TEXT);
    clipped(ui, r.min + vec2(16.0, 46.0), width - 24.0, 1, label, regular(13.0), MUTED);
}

/// Histogramme à une seule série : effectif au survol, libellés sous l'axe.
pub fn columns_chart(ui: &mut Ui, values: &[(String, u64)], unit: &str) {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 170.0), Sense::hover());
    let max = values.iter().map(|v| v.1).max().unwrap_or(0).max(1) as f32;
    let step = r.width() / values.len().max(1) as f32;
    let base = r.bottom() - 24.0;
    ui.painter().hline(r.x_range(), base, Stroke::new(1.0, LINE));
    for (i, (label, n)) in values.iter().enumerate() {
        let slot = Rect::from_min_max(pos2(r.left() + i as f32 * step, r.top()), pos2(r.left() + (i + 1) as f32 * step, base));
        let hit = ui.interact(slot, ui.scope_id().with(("colonne", unit, i)), Sense::hover());
        let h = (*n as f32 / max * (slot.height() - 22.0)).max(if *n > 0 { 2.0 } else { 0.0 });
        let w = (step - 8.0).clamp(2.0, 46.0);
        let bar = Rect::from_min_max(pos2(slot.center().x - w / 2.0, base - h), pos2(slot.center().x + w / 2.0, base));
        ui.painter().rect_filled(bar, CornerRadius { nw: 4, ne: 4, sw: 0, se: 0 }, if hit.hovered() { TEXT } else { ACCENT });
        ui.painter().text(pos2(slot.center().x, base + 5.0), Align2::CENTER_TOP, label, regular(12.5), MUTED);
        if *n as f32 == max && *n > 0 {
            ui.painter().text(pos2(slot.center().x, bar.top() - 3.0), Align2::CENTER_BOTTOM, thousands(*n), regular(12.5), TEXT);
        }
        hit.on_hover_text_at_pointer(format!("{label} : {} {unit}", thousands(*n)));
    }
}

/// Barres horizontales avec la valeur en bout de ligne.
pub fn bars_chart(ui: &mut Ui, values: &[(String, u64)]) {
    let max = values.iter().map(|v| v.1).max().unwrap_or(0).max(1) as f32;
    for (label, n) in values {
        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 21.0), Sense::hover());
        clipped(ui, r.min, 130.0, 1, label, regular(13.5), TEXT);
        let w = (r.width() - 200.0).max(20.0) * *n as f32 / max;
        let bar = Rect::from_min_size(pos2(r.left() + 138.0, r.top() + 3.0), vec2(w.max(2.0), 13.0));
        ui.painter().rect_filled(bar, CornerRadius { nw: 0, sw: 0, ne: 4, se: 4 }, ACCENT);
        ui.painter().text(pos2(bar.right() + 8.0, bar.center().y), Align2::LEFT_CENTER, thousands(*n), regular(13.0), MUTED);
    }
}

pub fn thousands(n: u64) -> String {
    let s = n.to_string();
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i).is_multiple_of(3) {
            out.push('\u{a0}');
        }
        out.push(c);
    }
    out
}

/// « dans 3 j 4 h », « dans 12 min »…
pub fn until(secs: i64) -> String {
    let (d, h, m) = (secs / 86400, secs / 3600 % 24, secs / 60 % 60);
    match (d, h) {
        _ if secs <= 0 => "disponible".into(),
        (0, 0) => format!("dans {} min", m.max(1)),
        (0, h) => format!("dans {h} h {m:02}"),
        (d, 0) => format!("dans {d} j"),
        (d, h) => format!("dans {d} j {h} h"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn readable_numbers_and_delays() {
        assert_eq!(thousands(1234567), "1\u{a0}234\u{a0}567");
        assert_eq!(thousands(12), "12");
        assert_eq!(until(90000), "dans 1 j 1 h");
        assert_eq!(until(3900), "dans 1 h 05");
        assert_eq!(until(20), "dans 1 min");
        assert_eq!(until(0), "disponible");
    }
}
