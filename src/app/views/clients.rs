//! Agent clients: detect installed coding agents and point them at this proxy.

use rune::{El, col, row, text};
use rune_kit::{Badge, BadgeVariant, Button, ButtonVariant, Kit};

use super::{Section, empty, error_line, page_title, text_row};
use crate::app::{Load, State};
use crate::clients::ClientStatus;
use crate::jobs::Job;
use crate::t;

pub fn clients(s: &State, k: &Kit) -> El {
    let mut body = col()
        .key("clients")
        .gap(20.0)
        .child(page_title(k, t!("clients.title"), t!("clients.subtitle")))
        .child(
            Section::new(t!("clients.endpoint"))
                .child(
                    col()
                        .key("client-target")
                        .w_full()
                        .gap(12.0)
                        .child(text_row(k, "clients/base", t!("clients.baseUrl"), &s.client_base, false, |s| &mut s.client_base))
                        .child(text_row(k, "clients/key", t!("clients.apiKey"), &s.client_key, true, |s| &mut s.client_key)),
                )
                .build(k),
        )
        .child(
            row()
                .key("client-actions")
                .gap(8.0)
                .child(
                    Button::new(t!("clients.detect"))
                        .variant(ButtonVariant::Outline)
                        .disabled(s.busy())
                        .on_press(|s: &mut State, tx: &mut rune::Tx| s.start(Job::ClientsDetect, tx))
                        .build(k),
                ),
        );

    match &s.clients {
        Load::Idle => body = body.child(empty(k, t!("clients.detectHint"))),
        Load::Failed(e) => body = body.child(error_line(k, &Some(e.clone()))),
        Load::Ready(list) if list.is_empty() => body = body.child(empty(k, t!("clients.noneDetected"))),
        Load::Ready(list) => {
            for client in list {
                body = body.child(client_card(s, k, client));
            }
        }
    }
    body.child(
        Section::new(t!("sessions.title"))
            .description(t!("sessions.subtitle"))
            .action(
                Button::new(t!("common.refresh"))
                    .variant(ButtonVariant::Outline)
                    .disabled(s.busy())
                    .on_press(|s: &mut State, tx: &mut rune::Tx| s.start(Job::SessionsDetect, tx))
                    .build(k),
            )
            .child(session_rows(s, k))
            .build(k),
    )
}

/// The Codex sessions found on disk, newest first.
fn session_rows(s: &State, k: &Kit) -> El {
    match &s.codex_sessions {
        Load::Idle => empty(k, t!("sessions.idle")),
        Load::Failed(e) => error_line(k, &Some(e.clone())),
        Load::Ready(list) if list.is_empty() => empty(k, t!("sessions.none")),
        Load::Ready(list) => {
            let mut rows = col().key("codex-sessions").w_full().gap(10.0);
            for session in list {
                let title = if session.when.is_empty() {
                    session.id.clone()
                } else {
                    format!("{} · {}", session.when, session.id)
                };
                let preview = if session.preview.is_empty() {
                    t!("sessions.noPreview").to_string()
                } else {
                    session.preview.clone()
                };
                rows = rows.child(
                    col()
                        .key(format!("session/{}", session.id))
                        .w_full()
                        .gap(2.0)
                        .child(text(title).font(k.ty.mono).color(k.c.text_base).wrap_anywhere().selectable(true))
                        .child(text(session.cwd.clone()).font(k.ty.small).color(k.c.text_muted).truncate())
                        .child(text(preview).font(k.ty.small).color(k.c.text_faint).truncate()),
                );
            }
            rows
        }
    }
}

/// One detected client: its config file, status and the actions that apply to it.
fn client_card(s: &State, k: &Kit, client: &ClientStatus) -> El {
    let (label, variant) = if client.configured {
        (t!("clients.configured"), BadgeVariant::Success)
    } else if client.installed {
        (t!("clients.installed"), BadgeVariant::Accent)
    } else {
        (t!("clients.notFound"), BadgeVariant::Neutral)
    };

    let kind = client.kind.clone();
    let mut actions = row()
        .key(format!("client/{}", client.kind))
        .gap(8.0)
        .child(
            Button::new(t!("clients.configure"))
                .variant(ButtonVariant::Submit)
                .disabled(s.busy() || !client.installed || s.client_base.text.trim().is_empty() || s.client_key.text.trim().is_empty())
                .on_press(move |s: &mut State, tx: &mut rune::Tx| {
                    s.start(Job::ClientApply {
                        kind: kind.clone(),
                        base: s.client_base.text.trim().into(),
                        key: s.client_key.text.trim().into(),
                    }, tx)
                })
                .build(k),
        );
    if client.backup.is_some() {
        let kind = client.kind.clone();
        actions = actions.child(
            Button::new(t!("clients.restore"))
                .variant(ButtonVariant::Neutral)
                .disabled(s.busy())
                .on_press(move |s: &mut State, tx: &mut rune::Tx| s.start(Job::ClientRestore(kind.clone()), tx))
                .build(k),
        );
    }

    Section::new(&client.name)
        .description(client.path.display().to_string())
        .action(Badge::new(label).variant(variant).build(k))
        .child(actions)
        .build(k)
}
