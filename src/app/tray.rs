//! The system tray: keeps the app reachable while its window is hidden and controls the server.

use rune::AppHandle;
use rune::tray::{Tray, TrayEvent, TrayIcon, TrayItem, TraySpec};

use super::State;
use crate::t;

/// Installs the tray. Keep the returned handle alive for as long as the tray should exist.
pub fn setup(handle: AppHandle<State>) -> Option<Tray> {
    let h = handle.clone();
    let spec = TraySpec::new("dev.cliproxy.gui", "CLIProxy", icon()).tooltip("CLIProxy").menu(menu());
    match Tray::new(spec, move |event| match event {
        TrayEvent::Activate { .. } => h.open(),
        TrayEvent::Menu(id) => match id.as_str() {
            "open" => h.open(),
            "hide" => h.hide(),
            "start" => h.update(|s, tx| {
                if !s.server.is_running() { s.toggle_server(tx); }
            }),
            "stop" => h.update(|s, tx| {
                if s.server.is_running() { s.toggle_server(tx); }
            }),
            "quit" => h.quit(),
            _ => {}
        },
        _ => {}
    }) {
        Ok(tray) => Some(tray),
        Err(err) => {
            eprintln!("tray unavailable: {err}");
            None
        }
    }
}

fn menu() -> Vec<TrayItem> {
    vec![
        TrayItem::action("open", t!("tray.open")),
        TrayItem::action("hide", t!("tray.hide")),
        TrayItem::Separator,
        TrayItem::action("start", t!("wizard.startServer")),
        TrayItem::action("stop", t!("wizard.stopServer")),
        TrayItem::Separator,
        TrayItem::action("quit", t!("tray.quit")),
    ]
}

/// A 32×32 ring-and-dot glyph, tinted by the platform where template icons are supported.
fn icon() -> TrayIcon {
    const SIZE: u32 = 32;
    let center = (SIZE as f32 - 1.0) * 0.5;
    let mut pixels = vec![0u8; (SIZE * SIZE * 4) as usize];
    for y in 0..SIZE {
        for x in 0..SIZE {
            let dx = x as f32 - center;
            let dy = y as f32 - center;
            let dist = (dx * dx + dy * dy).sqrt();
            let ring = (1.2 - (dist - 9.0).abs()).clamp(0.0, 1.0);
            let dot = (3.2 - dist).clamp(0.0, 1.0);
            let alpha = (ring.max(dot) * 255.0).round() as u8;
            let idx = ((y * SIZE + x) * 4) as usize;
            pixels[idx..idx + 4].copy_from_slice(&[240, 240, 240, alpha]);
        }
    }
    TrayIcon::rgba(SIZE, SIZE, pixels).template(true)
}
