//! The overview page: connection, server, endpoint and quick stats.

use rune::{El, col, row, text};
use rune_kit::{Badge, BadgeVariant, Button, ButtonVariant, Kit};

use super::{Section, field, hint, page_title};
use crate::app::{Connection, Load, ProcessState, State};
use crate::jobs::Job;
use crate::t;

pub fn overview(s: &State, k: &Kit) -> El {
    let c = &k.c;
    let mut body = col()
        .key("overview")
        .gap(20.0)
        .child(page_title(k, t!("overview.title"), t!("overview.subtitle")));

    let profile = s.settings.active_profile().map(|p| p.name.clone()).unwrap_or_else(|| t!("overview.notSet").into());
    let base = if s.url_edit.text.is_empty() { t!("overview.notSet").to_string() } else { s.url_edit.text.clone() };
    body = body.child(
        Section::new(t!("overview.server"))
            .child(
                col()
                    .key("server-card")
                    .w_full()
                    .gap(6.0)
                    .child(field(k, t!("overview.profile"), profile))
                    .child(field(k, t!("overview.endpoint"), base))
                    .child(field(k, t!("overview.port"), s.settings.port.to_string()))
                    .child(field(
                        k,
                        t!("overview.process"),
                        match s.process {
                            ProcessState::NotLocated => t!("overview.processNotLocated"),
                            ProcessState::Stopped => t!("overview.processStopped"),
                            ProcessState::Running => t!("overview.processRunning"),
                        },
                    )),
            )
            .build(k),
    );

    let (state, detail, variant) = match &s.connection {
        Connection::NotConfigured => (t!("overview.notConnected").to_string(), t!("overview.notConnectedDetail").to_string(), BadgeVariant::Neutral),
        Connection::Connecting => (t!("overview.connecting").to_string(), String::new(), BadgeVariant::Warning),
        Connection::Connected { version } => (t!("overview.connected").to_string(), version.clone().unwrap_or_default(), BadgeVariant::Success),
        Connection::Failed(message) => (t!("overview.failed").to_string(), message.clone(), BadgeVariant::Danger),
    };
    body = body.child(
        Section::new(t!("overview.connection"))
            .action(Button::new(t!("overview.reconnect"))
                .variant(ButtonVariant::Neutral)
                .disabled(s.busy())
                .on_press(|s: &mut State, tx: &mut rune::Tx| s.start(Job::Ping, tx))
                .build(k))
            .child(
                col()
                    .key("connection-card")
                    .w_full()
                    .gap(8.0)
                    .child(row().key("connection-state").gap(12.0).center_y().child(Badge::new(state).variant(variant).build(k)).child(text(detail).font(k.ty.ui).color(c.text_muted).shrink().wrap())),
            )
            .build(k),
    );

    let local = s.settings.local_base();
    body = body.child(
        Section::new(t!("overview.endpoints"))
            .child(
                col()
                    .key("endpoints")
                    .w_full()
                    .gap(6.0)
                    .child(field(k, "OpenAI", format!("{local}/v1")))
                    .child(field(k, "Claude", format!("{local}/v1")))
                    .child(field(k, "Gemini", format!("{local}/v1beta")))
                    .child(hint(k, t!("overview.endpointsHint"))),
            )
            .build(k),
    );

    let stats = match &s.usage_queue {
        Load::Ready(v) => object_rows_or_summary(k, v),
        Load::Failed(e) => col().key("stats").w_full().gap(6.0).child(hint(k, t!("overview.usageFailed", error = e))),
        Load::Idle => col().key("stats").w_full().gap(6.0).child(
            row()
                .key("stats-idle")
                .gap(8.0)
                .center_y()
                .child(
                    Button::new(t!("overview.loadUsage"))
                        .variant(ButtonVariant::Outline)
                        .disabled(s.busy())
                        .on_press(|s: &mut State, tx: &mut rune::Tx| s.start(Job::UsageQueue(50), tx))
                        .build(k),
                ),
        ),
    };
    body = body.child(Section::new(t!("overview.quickStats")).child(stats).build(k));

    body
}

fn object_rows_or_summary(k: &Kit, v: &serde_json::Value) -> El {
    if v.is_object() { super::object_rows(k, v) } else { super::list_rows(k, v) }
}
