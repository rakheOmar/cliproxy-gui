//! The setup wizard: connect, start the server, save a profile, finish.

use rune::{El, col, row, text};
use rune_kit::{Badge, BadgeVariant, Button, ButtonVariant, Card, Kit};

use super::{field, hint, page_title, text_row};
use crate::app::{Connection, Page, ProcessState, State};
use crate::jobs::Job;
use crate::t;

/// The last step index (Finish).
const LAST_STEP: usize = 3;

pub fn wizard(s: &State, k: &Kit) -> El {
    let step = s.wizard_step.min(LAST_STEP);
    col()
        .key("wizard")
        .gap(14.0)
        .child(page_title(k, t!("wizard.title"), t!("wizard.subtitle")))
        .child(
            row()
                .key("wizard-body")
                .w_full()
                .flex_wrap()
                .gap(18.0)
                .child(step_list(step, k))
                .child(
                    col()
                        .key("wizard-panel")
                        .grow(1.0)
                        .min_w(380.0)
                        .gap(12.0)
                        .child(step_card(s, step, k))
                        .child(nav_buttons(step, k)),
                ),
        )
}

/// The numbered step list, the current step highlighted.
fn step_list(current: usize, k: &Kit) -> El {
    let mut list = col().key("wizard-steps").w(220.0).gap(4.0);
    for index in 0..=LAST_STEP {
        let title = step_title(index);
        let is_current = index == current;
        let done = index < current;
        list = list.child(
            row()
                .key(format!("wizard-step/{index}"))
                .w_full()
                .px(10.0)
                .py(8.0)
                .gap(10.0)
                .center_y()
                .radius(k.radius.sm)
                .focusable(true)
                .role("tab")
                .checked(is_current)
                .label(title)
                .fill(if is_current { k.c.layer_02 } else { k.c.page })
                .hover_fill(k.c.hover)
                .press_fill(k.c.pressed)
                .on_press(move |s: &mut State| s.wizard_step = index)
                .child(
                    rune::el()
                        .key("number")
                        .size(22.0, 22.0)
                        .radius(11.0)
                        .center()
                        .a11y_hidden()
                        .fill(if is_current { k.c.bg_contrast } else if done { k.c.layer_03 } else { k.c.layer_01 })
                        .child(
                            text((index + 1).to_string())
                                .font(k.ty.small)
                                .color(if is_current { k.c.text_inverse } else { k.c.text_muted }),
                        ),
                )
                .child(
                    text(title)
                        .shrink().wrap()
                        .font(if is_current { k.ty.ui_medium } else { k.ty.ui })
                        .color(if is_current { k.c.text_base } else if done { k.c.text_muted } else { k.c.text_faint }),
                ),
        );
    }
    list
}

fn step_title(index: usize) -> &'static str {
    match index {
        0 => t!("wizard.step.connect"),
        1 => t!("wizard.step.server"),
        2 => t!("wizard.step.profile"),
        _ => t!("wizard.step.finish"),
    }
}

fn step_card(s: &State, step: usize, k: &Kit) -> El {
    let body = match step {
        0 => connect_step(s, k),
        1 => server_step(s, k),
        2 => profile_step(s, k),
        _ => finish_step(s, k),
    };
    Card::new().title(step_title(step), None).child(body).build(k)
}

/// Step 1: the management endpoint and key, with a test connection.
fn connect_step(s: &State, k: &Kit) -> El {
    col()
        .key("wizard-connect")
        .w_full()
        .gap(10.0)
        .child(text_row(k, "wizard-url", t!("wizard.url"), &s.url_edit, false, |s| &mut s.url_edit))
        .child(text_row(k, "wizard-key", t!("wizard.key"), &s.key_edit, true, |s| &mut s.key_edit))
        .child(hint(k, t!("wizard.connectHint")))
        .child(
            row()
                .key("wizard-connect-actions")
                .flex_wrap()
                .gap(8.0)
                .center_y()
                .child(
                    Button::new(t!("wizard.testConnection"))
                        .variant(ButtonVariant::Submit)
                        .disabled(s.busy())
                        .on_press(|s: &mut State, tx: &mut rune::Tx| {
                            s.start(Job::Ping, tx);
                        })
                        .build(k),
                )
                .child(connection_badge(s, k)),
        )
}

/// Step 2: the local server binary and port, with a start/stop button.
fn server_step(s: &State, k: &Kit) -> El {
    let running = matches!(s.process, ProcessState::Running);
    let located = !s.binary_edit.text.trim().is_empty();
    col()
        .key("wizard-server")
        .w_full()
        .gap(10.0)
        .child(text_row(k, "wizard-binary", t!("wizard.binary"), &s.binary_edit, false, |s| &mut s.binary_edit))
        .child(
            row().key("wizard-locate").gap(8.0).child(
                Button::new(t!("wizard.locate"))
                    .variant(ButtonVariant::Outline)
                    .on_press(|s: &mut State| match crate::server::locate() {
                        Some(path) => {
                            s.binary_edit.replace_text(path.to_string_lossy().into_owned());
                        }
                        None => s.toast(t!("wizard.notFound"), true),
                    })
                    .build(k),
            ),
        )
        .child(text_row(k, "wizard-port", t!("wizard.port"), &s.port_edit, false, |s| &mut s.port_edit))
        .child(hint(k, t!("wizard.serverHint")))
        .child(
            Button::new(if running { t!("wizard.stopServer") } else { t!("wizard.startServer") })
                .variant(if running { ButtonVariant::Danger } else { ButtonVariant::Submit })
                .disabled(!running && !located)
                .on_press(move |s: &mut State, tx: &mut rune::Tx| s.set_server_running(!running, tx))
                .build(k),
        )
}

/// Step 3: name and save the profile.
fn profile_step(s: &State, k: &Kit) -> El {
    col()
        .key("wizard-profile")
        .w_full()
        .gap(10.0)
        .child(text_row(k, "wizard-profile-name", t!("wizard.profileName"), &s.profile_name, false, |s| &mut s.profile_name))
        .child(hint(k, t!("wizard.profileHint")))
        .child(
            Button::new(t!("wizard.saveProfile"))
                .variant(ButtonVariant::Submit)
                .on_press(|s: &mut State| { s.save_profile(); })
                .build(k),
        )
}

/// Step 4: a summary and the way to the overview.
fn finish_step(s: &State, k: &Kit) -> El {
    let url = if s.url_edit.text.trim().is_empty() { t!("wizard.notSet").to_string() } else { s.url_edit.text.clone() };
    let binary = if s.binary_edit.text.trim().is_empty() { t!("wizard.binaryMissing").to_string() } else { s.binary_edit.text.clone() };
    col()
        .key("wizard-finish")
        .w_full()
        .gap(8.0)
        .child(field(k, t!("wizard.summaryUrl"), url))
        .child(field(k, t!("wizard.summaryBinary"), binary))
        .child(
            row()
                .key("wizard-finish-connection")
                .flex_wrap()
                .gap(8.0)
                .center_y()
                .child(text(t!("wizard.summaryConnection")).font(k.ty.small).color(k.c.text_faint).w(140.0).wrap())
                .child(connection_badge(s, k)),
        )
        .child(hint(k, t!("wizard.finishHint")))
        .child(
            Button::new(t!("wizard.goOverview"))
                .variant(ButtonVariant::Submit)
                .on_press(|s: &mut State| s.page = Page::Overview)
                .build(k),
        )
}

/// The connection state as a badge and detail line.
fn connection_badge(s: &State, k: &Kit) -> El {
    let (label, detail, variant) = match &s.connection {
        Connection::NotConfigured => (t!("wizard.notConnected").to_string(), String::new(), BadgeVariant::Neutral),
        Connection::Connecting => (t!("wizard.connecting").to_string(), String::new(), BadgeVariant::Warning),
        Connection::Connected { version } => (t!("wizard.connected").to_string(), version.clone().unwrap_or_default(), BadgeVariant::Success),
        Connection::Failed(message) => (t!("wizard.failed").to_string(), message.clone(), BadgeVariant::Danger),
    };
    row()
        .key("wizard-connection")
        .shrink()
        .gap(8.0)
        .center_y()
        .child(Badge::new(label).variant(variant).build(k))
        .child(text(detail).font(k.ty.small).color(k.c.text_muted).shrink().wrap_anywhere())
}

/// Back / Next, disabled at the ends, with the step counter.
fn nav_buttons(step: usize, k: &Kit) -> El {
    row()
        .key("wizard-nav")
        .gap(8.0)
        .center_y()
        .child(
            Button::new(t!("wizard.back"))
                .variant(ButtonVariant::Outline)
                .disabled(step == 0)
                .on_press(|s: &mut State| s.wizard_step = s.wizard_step.saturating_sub(1))
                .build(k)
                .key("wizard-back"),
        )
        .child(
            Button::new(t!("wizard.next"))
                .variant(ButtonVariant::Submit)
                .disabled(step == LAST_STEP)
                .on_press(|s: &mut State| s.wizard_step = (s.wizard_step + 1).min(LAST_STEP))
                .build(k)
                .key("wizard-next"),
        )
        .child(rune::spacer())
        .child(
            text(t!("wizard.stepOf", current = step + 1, total = LAST_STEP + 1))
                .font(k.ty.small)
                .color(k.c.text_faint),
        )
}
