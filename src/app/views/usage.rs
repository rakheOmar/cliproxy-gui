//! Usage: locally recorded request totals, rolling quota windows and per-model/provider/key breakdowns.

use rune::{El, col, row, text};
use rune_kit::{Button, ButtonVariant, Kit};

use super::{Section, empty, error_line, hint, page_title};
use crate::app::{Load, State};
use crate::jobs::Job;
use crate::t;
use crate::usage::{Breakdown, Summary, Totals};

pub fn usage(s: &State, k: &Kit) -> El {
    let busy = s.busy();
    let toolbar = row()
        .key("usage-actions")
        .flex_wrap()
        .gap(8.0)
        .child(
            Button::new(t!("common.refresh"))
                .variant(ButtonVariant::Outline)
                .disabled(busy)
                .on_press(|s: &mut State, tx: &mut rune::Tx| s.start(Job::UsageFetch(200), tx))
                .build(k),
        )
        .child(
            Button::new(t!("usage.loadHistory"))
                .variant(ButtonVariant::Outline)
                .disabled(busy)
                .on_press(|s: &mut State, tx: &mut rune::Tx| s.start(Job::UsageHistory, tx))
                .build(k),
        )
        .child(
            Button::new(t!("usage.clearHistory"))
                .variant(ButtonVariant::Danger)
                .disabled(busy)
                .on_press(|s: &mut State, tx: &mut rune::Tx| s.start(Job::UsageClear, tx))
                .build(k),
        );

    let mut body = col()
        .key("usage")
        .gap(20.0)
        .child(page_title(k, t!("usage.title"), t!("usage.subtitle")))
        .child(toolbar);

    match &s.usage {
        Load::Idle => body = body.child(empty(k, t!("usage.idle"))),
        Load::Failed(e) => body = body.child(error_line(k, &Some(e.clone()))),
        Load::Ready(summary) => {
            body = body.child(windows_card(k, summary));
            if summary.events == 0 {
                body = body.child(empty(k, t!("usage.none")));
            } else {
                body = body
                    .child(breakdown_card(k, t!("usage.byModel"), "model", &summary.by_model))
                    .child(breakdown_card(k, t!("usage.byProvider"), "provider", &summary.by_provider))
                    .child(breakdown_card(k, t!("usage.byKey"), "key", &summary.by_key))
                    .child(hint(k, t!("usage.quotaHint")));
            }
        }
    }
    body
}

/// The rolling quota windows: requests and tokens over the last five hours and seven days.
fn windows_card(k: &Kit, summary: &Summary) -> El {
    Section::new(t!("usage.quotaWindows"))
        .child(
            col()
                .key("quota-windows")
                .w_full()
                .gap(6.0)
                .child(window_row(k, "Last 5 hours", t!("usage.last5h"), &summary.last5h))
                .child(window_row(k, "Last 7 days", t!("usage.last7d"), &summary.last7d)),
        )
        .build(k)
}

fn window_row(k: &Kit, key: &str, label: &str, totals: &Totals) -> El {
    row()
        .key(format!("window/{key}"))
        .flex_wrap()
        .w_full()
        .gap(12.0)
        .center_y()
        .child(text(label.to_string()).font(k.ty.small).color(k.c.text_faint).w(140.0).wrap())
        .child(text(t!("usage.requests", count = totals.requests)).font(k.ty.ui).color(k.c.text_base))
        .child(text(t!("usage.tokens", count = totals.tokens())).font(k.ty.ui).color(k.c.text_muted))
}

/// One breakdown card: a label per entry with its request and token totals underneath.
fn breakdown_card(k: &Kit, title: &str, key: &str, items: &[Breakdown]) -> El {
    let mut list = col().key(format!("breakdown/{key}")).w_full().gap(6.0);
    if items.is_empty() {
        list = list.child(empty(k, t!("usage.nothingRecorded")));
    } else {
        for item in items {
            list = list.child(
                col()
                    .key(format!("breakdown/{key}/{}", item.label))
                    .w_full()
                    .gap(2.0)
                    .child(text(item.label.clone()).font(k.ty.ui_medium).color(k.c.text_base).wrap_anywhere())
                    .child(hint(k, t!("usage.requestsTokens", requests = item.totals.requests, tokens = item.totals.tokens()))),
            );
        }
    }
    Section::new(title.to_string()).child(list).build(k)
}
