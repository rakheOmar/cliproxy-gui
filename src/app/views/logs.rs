//! Logs: the server's log tail, filtered, with the cursor loop owned by `app::poll`.

use rune::{El, ScrollSpec, col, row, text};
use rune_kit::{Button, ButtonVariant, Kit};

use super::{Section, empty, error_line, hint, json_summary, page_title, text_row};
use crate::app::{Load, State};
use crate::jobs::Job;
use crate::t;

pub fn logs(s: &State, k: &Kit) -> El {
    let filter = s.log_filter.text.trim().to_lowercase();
    let shown: Vec<&String> = s.logs.iter().chain(&s.server.history).filter(|l| filter.is_empty() || l.to_lowercase().contains(&filter)).collect();

    let mut lines = col().key("log-lines").w_full().gap(1.0);
    for (i, line) in shown.iter().enumerate() {
        lines = lines.child(text((*line).clone()).key(format!("log/{i}")).font(k.ty.mono).color(k.c.text_muted).wrap_anywhere().selectable(true));
    }

    col()
        .key("logs")
        .gap(20.0)
        .child(page_title(k, t!("logs.title"), t!("logs.subtitle")))
        .children(s.logs_error.as_ref().map(|_| error_line(k, &s.logs_error)))
        .child(
            Section::new(t!("logs.serverLog"))
                .action(
                    row()
                        .key("log-actions")
                        .flex_wrap().shrink()
                        .gap(8.0)
                        .child(
                            Button::new(t!("common.refresh"))
                                .variant(ButtonVariant::Outline)
                                .disabled(s.busy())
                                .on_press(|s: &mut State, tx: &mut rune::Tx| s.start(Job::Logs { after: s.log_cursor.clone(), limit: Some(200) }, tx))
                                .build(k),
                        )
                        .child(
                            Button::new(t!("logs.clearServer"))
                                .variant(ButtonVariant::Danger)
                                .disabled(s.busy())
                                .on_press(|s: &mut State, tx: &mut rune::Tx| s.start(Job::LogsClear, tx))
                                .build(k),
                        )
                        .child(
                            Button::new(t!("logs.clearView"))
                                .variant(ButtonVariant::Ghost)
                                .disabled(s.busy())
                                .on_press(|s: &mut State, _: &mut rune::Tx| {
                                    s.logs.clear();
                                    s.server.history.clear();
                                    s.logs_error = None;
                                })
                                .build(k),
                        ),
                )
                .child(text_row(k, "log-filter", t!("logs.filter"), &s.log_filter, false, |s| &mut s.log_filter))
                .child(if s.logs.is_empty() && s.server.history.is_empty() {
                    empty(k, t!("logs.empty"))
                } else if shown.is_empty() {
                    hint(k, t!("logs.noMatch"))
                } else {
                    col()
                        .key("log-viewport")
                        .w_full()
                        .max_h(420.0)
                        .min_h(0.0)
                        .scroll(ScrollSpec::stick_bottom())
                        .child(lines)
                })
                .build(k),
        )
        .child(error_card(s, k))
        .child(request_card(s, k))
        .child(models_card(s, k))
}

/// The error log, fetched on demand.
fn error_card(s: &State, k: &Kit) -> El {
    Section::new(t!("logs.errorLog"))
        .action(
            Button::new(t!("logs.fetchErrors"))
                .variant(ButtonVariant::Outline)
                .disabled(s.busy())
                .on_press(|s: &mut State, tx: &mut rune::Tx| s.start(Job::ErrorLogs, tx))
                .build(k),
        )
        .child(load_text(k, &s.error_logs, t!("logs.noErrorsFetched")))
        .build(k)
}

/// One request record by id.
fn request_card(s: &State, k: &Kit) -> El {
    Section::new(t!("logs.requestRecord"))
        .action(Button::new(t!("logs.lookUp"))
            .variant(ButtonVariant::Outline)
            .disabled(s.busy() || s.request_id.text.trim().is_empty())
            .on_press(|s: &mut State, tx: &mut rune::Tx| s.start(Job::RequestLog(s.request_id.text.trim().to_string()), tx))
            .build(k))
        .child(
            col()
                .w_full()
                .gap(8.0)
                .child(text_row(k, "request-id", t!("logs.requestId"), &s.request_id, false, |s| &mut s.request_id))
                .child(match &s.request_log {
                    Load::Idle => hint(k, t!("logs.noRequest")),
                    Load::Failed(message) => error_line(k, &Some(message.clone())),
                    Load::Ready((id, value)) => {
                        let record = value.as_str().map(str::to_string).unwrap_or_else(|| value.to_string());
                        text(format!("{id}: {record}")).font(k.ty.mono).color(k.c.text_muted).wrap_anywhere().selectable(true)
                    }
                }),
        )
        .build(k)
}

/// The model catalog of one routing channel.
fn models_card(s: &State, k: &Kit) -> El {
    Section::new(t!("logs.modelDefinitions"))
        .action(Button::new(t!("logs.loadModels"))
            .variant(ButtonVariant::Outline)
            .disabled(s.busy() || s.model_channel.text.trim().is_empty())
            .on_press(|s: &mut State, tx: &mut rune::Tx| s.start(Job::ModelDefinitions(s.model_channel.text.trim().to_string()), tx))
            .build(k))
        .child(
            col()
                .w_full()
                .gap(8.0)
                .child(text_row(k, "model-channel", t!("logs.channel"), &s.model_channel, false, |s| &mut s.model_channel))
                .child(match &s.model_definitions {
                    Load::Idle => hint(k, t!("logs.noChannel")),
                    Load::Failed(message) => error_line(k, &Some(message.clone())),
                    Load::Ready((channel, value)) => hint(k, format!("{channel}: {}", json_summary(value))),
                }),
        )
        .build(k)
}

/// A `Load<String>` as monospace text.
fn load_text(k: &Kit, load: &Load<String>, idle: &str) -> El {
    match load {
        Load::Idle => hint(k, idle),
        Load::Failed(message) => error_line(k, &Some(message.clone())),
        Load::Ready(body) => text(body.clone()).font(k.ty.mono).color(k.c.text_muted).wrap_anywhere().selectable(true),
    }
}
