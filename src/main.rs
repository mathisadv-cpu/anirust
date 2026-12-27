#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
//! AniRust : client Windows natif et non officiel pour découvrir et suivre des animés.
mod api;
mod images;
mod model;
mod store;
mod transfer;
mod ui;
mod update;

use eframe::egui;
use windows_sys::Win32::{
    Foundation::{ERROR_ALREADY_EXISTS, GetLastError},
    System::Threading::CreateMutexW,
    UI::WindowsAndMessaging::{FindWindowW, SW_RESTORE, SetForegroundWindow, ShowWindow},
};

/// Affiche la fenêtre déjà ouverte s'il y en a une. L'installateur surveille aussi ce mutex.
fn already_running() -> bool {
    let wide = |t: &str| t.encode_utf16().chain([0]).collect::<Vec<u16>>();
    // SAFETY: chaînes UTF-16 terminées par zéro, valides pendant chaque appel. Le mutex vit
    // volontairement jusqu'à la fin du processus.
    unsafe {
        CreateMutexW(std::ptr::null(), 0, wide("AniRustInstance").as_ptr());
        if GetLastError() != ERROR_ALREADY_EXISTS {
            return false;
        }
        let window = FindWindowW(std::ptr::null(), wide("AniRust").as_ptr());
        if !window.is_null() {
            ShowWindow(window, SW_RESTORE);
            SetForegroundWindow(window);
        }
        true
    }
}

fn main() -> eframe::Result {
    // Des données séparées (essais) n'entrent pas en conflit avec l'instance normale.
    if std::env::var_os("ANIRUST_DATA").is_none() && already_running() {
        return Ok(());
    }
    let icon = eframe::icon_data::from_png_bytes(include_bytes!("../assets/anirust.png")).expect("icône intégrée");
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default().with_title("AniRust").with_inner_size([1280.0, 820.0]).with_min_inner_size([900.0, 600.0]).with_icon(icon),
        centered: true,
        ..Default::default()
    };
    eframe::run_native("AniRust", options, Box::new(|cc| Ok(Box::new(ui::App::new(cc)))))
}
