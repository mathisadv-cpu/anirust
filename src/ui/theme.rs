use eframe::egui::{self, Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Stroke, Visuals};
use std::sync::Arc;

pub const BG: Color32 = Color32::from_rgb(0x12, 0x12, 0x14);
pub const PANEL: Color32 = Color32::from_rgb(0x19, 0x19, 0x1C);
pub const CARD: Color32 = Color32::from_rgb(0x22, 0x22, 0x26);
pub const HOVER: Color32 = Color32::from_rgb(0x2D, 0x2D, 0x33);
pub const LINE: Color32 = Color32::from_rgb(0x34, 0x34, 0x3B);
pub const TEXT: Color32 = Color32::from_rgb(0xED, 0xEB, 0xE6);
pub const MUTED: Color32 = Color32::from_rgb(0xA3, 0xA1, 0xAA);
pub const ACCENT: Color32 = Color32::from_rgb(0xEE, 0x64, 0x50);
pub const FILL: Color32 = Color32::from_rgb(0xC9, 0x3F, 0x2C);
pub const GOLD: Color32 = Color32::from_rgb(0xF2, 0xB8, 0x4B);
pub const GREEN: Color32 = Color32::from_rgb(0x5F, 0xBF, 0x8A);

/// Icônes de Segoe Fluent Icons (Windows 11) ou Segoe MDL2 Assets (Windows 10).
pub mod icon {
    pub const HOME: &str = "\u{E80F}";
    pub const SEARCH: &str = "\u{E721}";
    pub const CALENDAR: &str = "\u{E787}";
    pub const LIST: &str = "\u{E8FD}";
    pub const STATS: &str = "\u{E9D2}";
    pub const SETTINGS: &str = "\u{E713}";
    pub const BACK: &str = "\u{E72B}";
    pub const ADD: &str = "\u{E710}";
    pub const REMOVE: &str = "\u{E738}";
    pub const HEART: &str = "\u{EB51}";
    pub const HEART_FULL: &str = "\u{EB52}";
    pub const STAR: &str = "\u{E735}";
    pub const REFRESH: &str = "\u{E72C}";
    pub const SHUFFLE: &str = "\u{E8B1}";
    pub const LEFT: &str = "\u{E76B}";
    pub const RIGHT: &str = "\u{E76C}";
    pub const DOWNLOAD: &str = "\u{E896}";
    pub const PLAY: &str = "\u{E768}";
    pub const DELETE: &str = "\u{E74D}";
    pub const OPEN: &str = "\u{E8A7}";
}

pub fn bold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("bold".into()))
}
pub fn regular(size: f32) -> FontId {
    FontId::proportional(size)
}
pub fn icons(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("icons".into()))
}

pub fn install(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::default();
    let root = std::env::var("WINDIR").unwrap_or_else(|_| "C:\\Windows".into()) + "\\Fonts\\";
    // Polices déjà présentes dans Windows ; celle d'egui reste en secours.
    let mut add = |name: &str, files: &[&str]| {
        if let Some(bytes) = files.iter().find_map(|f| std::fs::read(format!("{root}{f}")).ok()) {
            fonts.font_data.insert(name.into(), Arc::new(FontData::from_owned(bytes)));
        }
    };
    add("segoe", &["segoeui.ttf"]);
    add("semibold", &["seguisb.ttf", "segoeuib.ttf"]);
    add("japonais", &["YuGothM.ttc", "msgothic.ttc"]);
    add("coreen", &["malgun.ttf"]);
    add("fluent", &["SegoeIcons.ttf", "segmdl2.ttf"]);
    let known: Vec<String> = fonts.font_data.keys().cloned().collect();
    let base = fonts.families[&FontFamily::Proportional].clone();
    for (family, first) in [
        (FontFamily::Proportional, &["segoe"][..]),
        (FontFamily::Name("bold".into()), &["semibold", "segoe"][..]),
        (FontFamily::Name("icons".into()), &["fluent"][..]),
    ] {
        let list = first.iter().chain(&["japonais", "coreen"]).map(|n| n.to_string()).filter(|n| known.contains(n)).chain(base.clone()).collect();
        fonts.families.insert(family, list);
    }
    ctx.set_fonts(fonts);

    ctx.set_theme(egui::Theme::Dark);
    ctx.all_styles_mut(|st| {
        let mut v = Visuals::dark();
        v.panel_fill = BG;
        v.window_fill = PANEL;
        v.window_stroke = Stroke::new(1.0, LINE);
        v.extreme_bg_color = CARD;
        v.faint_bg_color = CARD;
        v.override_text_color = Some(TEXT);
        v.hyperlink_color = ACCENT;
        v.selection.bg_fill = FILL;
        v.selection.stroke = Stroke::new(1.0, Color32::WHITE);
        for (w, fill) in [
            (&mut v.widgets.noninteractive, PANEL),
            (&mut v.widgets.inactive, CARD),
            (&mut v.widgets.hovered, HOVER),
            (&mut v.widgets.active, LINE),
            (&mut v.widgets.open, HOVER),
        ] {
            w.corner_radius = CornerRadius::same(8);
            w.bg_fill = fill;
            w.weak_bg_fill = fill;
            w.bg_stroke = Stroke::NONE;
            w.fg_stroke = Stroke::new(1.0, TEXT);
            w.expansion = 0.0;
        }
        // Fond des cases à cocher : il doit se détacher des panneaux.
        v.widgets.inactive.bg_fill = Color32::from_rgb(0x45, 0x45, 0x4E);
        v.widgets.hovered.bg_fill = Color32::from_rgb(0x55, 0x55, 0x60);
        v.widgets.noninteractive.bg_stroke = Stroke::new(1.0, LINE);
        v.widgets.hovered.bg_stroke = Stroke::new(1.0, LINE);
        st.visuals = v;
        st.spacing.item_spacing = egui::vec2(8.0, 8.0);
        st.spacing.button_padding = egui::vec2(12.0, 7.0);
        st.spacing.interact_size.y = 32.0;
        st.spacing.combo_width = 120.0;
        st.interaction.selectable_labels = false;
        for (style, size) in [(egui::TextStyle::Body, 14.5), (egui::TextStyle::Button, 14.0), (egui::TextStyle::Small, 12.5)] {
            st.text_styles.insert(style, regular(size));
        }
    });
}
