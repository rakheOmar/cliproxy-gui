//! The window shell: a sidebar of pages, a header with connection status and server controls,
//! the active page, and a toast.

use rune::{Cx, El, ScrollSpec, TextStyle, col, icon, row, text};
use rune_theme_opencode::icons as ic;
use rune_kit::{Badge, BadgeVariant, Button, ButtonVariant, Spinner};
use rune_theme_opencode as brand;

use crate::app::{Connection, Page, ProcessState, State};
use crate::i18n::page_label;
use crate::t;
use crate::jobs::Job;

/// Builds the whole window.
pub fn shell(s: &State, cx: &mut Cx<State>) -> El {
    let dark = s.settings.dark(cx.system_dark());
    let mut kit = brand::kit(dark).clone();
    kit.ty.ui = TextStyle::new(13.0, 440.0).lh(16.0).tracking(-0.04);
    kit.ty.ui_medium = TextStyle::new(13.0, 530.0).lh(16.0).tracking(-0.04);
    kit.ty.small = TextStyle::new(12.0, 440.0).lh(16.0);
    kit.ty.mono = TextStyle::new(13.0, 440.0).mono().lh(20.0);
    let k = &kit;
    let c = &k.c;
    let body = col()
        .key("shell")
        .w_full()
        .h_full()
        .fill(c.bg_deep)
        .px(8.0).pb(8.0)
        .child(header(s, k))
        .child(row().key("main").grow(1.0).min_h(0.0).w_full().px(24.0).justify_center()
            .fill(c.bg_base).radius(10.0).border(1.0, c.border_muted)
            .child(row().w_full().max_w(1008.0).gap(28.0)
                .child(sidebar(s, k))
                .child(crate::app::views::page(s, k))));
    match &s.toast {
        Some(toast) => {
            let (ink, bg) = if toast.error { (c.danger.fg, c.danger.bg) } else { (c.text_base, c.layer_02) };
            body.child(
                row()
                    .key("toast")
                    .pin(None, None, Some(16.0), Some(16.0))
                    .max_w(620.0)
                    .justify_center()
                    .child(
                        row()
                            .key("toast-card")
                            .shrink()
                            .mx(16.0)
                            .px(14.0)
                            .py(10.0)
                            .radius(k.radius.md)
                            .fill(bg)
                            .border(1.0, c.border_base)
                            .live_region(rune::LiveRegion::Polite)
                            .child(text(&toast.text).font(k.ty.ui).color(ink).shrink().wrap_anywhere()),
                    ),
            )
        }
        None => body,
    }
}

/// The left navigation column.
fn sidebar(s: &State, k: &rune_kit::Kit) -> El {
    let c = &k.c;
    let mut nav = col().key("nav").gap(4.0).w_full();
    for page in Page::ALL {
        let glyph = match page {
            Page::Overview => &ic::SERVER,
            Page::Providers => &ic::PROVIDERS,
            Page::Keys => &ic::LOCK,
            Page::Usage => &ic::WINDOW_ANALYTICS,
            Page::Credentials => &ic::FOLDER,
            Page::Antigravity => &ic::SHARE,
            Page::Oauth => &ic::SHARE,
            Page::Clients => &ic::MONITOR,
            Page::Mcp => &ic::MCP,
            Page::Routing => &ic::BRANCH,
            Page::Logs => &ic::TERMINAL,
            Page::Plugins => &ic::EXTENSIONS,
            Page::Settings => &ic::SLIDERS,
            Page::Wizard => &ic::CHECKLIST,
        };
        let active = s.page == page;
        nav = nav.child(
            row()
                .key(format!("nav/{}", page.label()))
                .w_full()
                .px(8.0).h(28.0)
                .mt(if matches!(page, Page::Credentials | Page::Clients | Page::Settings) { 12.0 } else { 0.0 })
                .radius(4.0)
                .gap(8.0)
                .center_y()
                .focusable(true)
                .role("tab")
                .label(page_label(page))
                .checked(active)
                .fill(if active { c.layer_02 } else { c.bg_base })
                .hover_fill(c.hover)
                .press_fill(c.pressed)
                .on_press(move |s: &mut State, _: &mut rune::Tx| s.page = page)
                .child(icon(glyph, 16.0).color(if active { c.icon_base } else { c.icon_muted }))
                .child(text(page_label(page)).font(k.ty.ui).color(if active { c.text_base } else { c.text_muted })),
        );
    }
    col()
        .key("sidebar")
        .w(256.0).pr(12.0)
        .h_full()
        .scroll(ScrollSpec::default())
        .pt(50.0).pb(48.0)
        .child(nav)
}

/// The top bar of the main area.
fn header(s: &State, k: &rune_kit::Kit) -> El {
    let c = &k.c;
    let (status, variant) = match &s.connection {
        Connection::NotConfigured => (t!("header.notConnected").to_string(), BadgeVariant::Neutral),
        Connection::Connecting => (t!("header.connecting").to_string(), BadgeVariant::Warning),
        Connection::Connected { version } => (version.clone().map(|v| format!("{} · {v}", t!("header.connected"))).unwrap_or_else(|| t!("header.connected").into()), BadgeVariant::Success),
        Connection::Failed(_) => (t!("header.failed").to_string(), BadgeVariant::Danger),
    };
    let running = matches!(s.process, ProcessState::Running);
    let located = !matches!(s.process, ProcessState::NotLocated);
    row()
        .key("header")
        .w_full()
        .px(8.0)
        .h(44.0)
        .gap(12.0)
        .center_y()
        .child(row().key("brand").center_y().gap(8.0)
            .child(icon(&ic::TERMINAL, 16.0).color(c.icon_base))
            .child(text("CLIProxy").font(k.ty.ui_medium).color(c.text_base))
            .child(text(env!("CARGO_PKG_VERSION")).font(k.ty.small).color(c.text_faint)))
        .child(Badge::new(status).variant(variant).build(k))
        .child(
            row()
                .key("server")
                .gap(8.0)
                .center_y()
                .child(text(if running { t!("header.serverRunning") } else if located { t!("header.serverStopped") } else { t!("header.noBinary") }).font(k.ty.small).color(c.text_muted))
                .child(
                    Button::new(if running { t!("header.stop") } else { t!("header.start") })
                        .variant(ButtonVariant::Neutral)
                        .disabled(!located || s.busy())
                        .on_press(move |s: &mut State, tx: &mut rune::Tx| s.set_server_running(!running, tx))
                        .build(k),
                ),
        )
        .child(row().key("header-spacer").grow(1.0))
        .child(
            row()
                .key("header-actions")
                .gap(8.0)
                .center_y()
                .child(if s.busy() { Spinner::new().size(14.0).build(k) } else { rune::el().key("idle").w(0.0) })
                .child(
                    Button::new(t!("header.connect"))
                        .variant(ButtonVariant::Submit)
                        .disabled(s.busy())
                        .on_press(|s: &mut State, tx: &mut rune::Tx| {
                            if s.save_profile() { s.start(Job::Ping, tx); }
                        })
                        .build(k),
                )
                .child(
                    Button::new(t!("header.settings"))
                        .variant(ButtonVariant::Ghost)
                        .on_press(|s: &mut State, _: &mut rune::Tx| {
                            s.page = Page::Settings;
                        })
                        .build(k),
                ),
        )
}

#[cfg(test)]
mod tests {
    use super::*;
    use rune::{Env, Runtime};

    #[test]
    fn shell_renders_every_page() {
        for page in Page::ALL {
            let mut state = State::default();
            state.page = page;
            let mut rt = Runtime::new(state, crate::app::view, (1120.0, 760.0), Env { system_dark: true, scale: 1.0 });
            rt.frame(1.0 / 60.0);
            assert!(rt.presented("sidebar").is_some(), "{page:?} renders the sidebar");
            assert!(rt.presented("header").is_some(), "{page:?} renders the header");
        }
    }

    #[test]
    fn nav_press_switches_page() {
        let mut rt = Runtime::new(State::default(), crate::app::view, (1120.0, 760.0), Env { system_dark: true, scale: 1.0 });
        rt.frame(1.0 / 60.0);
        let (x, y) = rt.find("nav/Logs").expect("logs nav row");
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        rt.frame(1.0 / 60.0);
        assert_eq!(rt.state.page, Page::Logs);
    }
}
