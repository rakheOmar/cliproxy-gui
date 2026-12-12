//! Routing: the live routing map from the usage queue, refreshed on a timer when armed.

use rune::{El, col, text};
use rune_kit::{Button, ButtonVariant, Kit};

use super::{Section, empty, hint, object_rows, page_title};
use crate::app::{Load, State};
use crate::jobs::Job;
use crate::t;

pub fn routing(s: &State, k: &Kit) -> El {
    let mut body = col()
        .key("routing")
        .gap(20.0)
        .child(page_title(k, t!("routing.title"), t!("routing.subtitle")));

    let live = s.routing_live;
    let entries = match &s.usage_queue {
        Load::Ready(v) if v.is_array() => super::list_rows(k, v),
        Load::Ready(v) => object_rows(k, v),
        Load::Failed(e) => hint(k, t!("routing.failed", error = e)),
        Load::Idle => empty(k, t!("routing.idle")),
    };
    body = body.child(
        Section::new(t!("routing.map"))
            .action(
                rune::row()
                    .key("routing-actions")
                    .gap(8.0)
                    .center_y()
                    .child(
                        Button::new(t!("common.refresh"))
                            .variant(ButtonVariant::Outline)
                            .disabled(s.busy())
                            .on_press(|s: &mut State, tx: &mut rune::Tx| s.start(Job::UsageQueue(50), tx))
                            .build(k),
                    )
                    .child(text(t!("routing.live")).font(k.ty.ui).color(k.c.text_base))
                    .child(
                        rune::el()
                            .key("routing-live-switch")
                            .role("switch")
                            .label(t!("routing.live"))
                            .checked(live)
                            .focusable(true)
                            .size(36.0, 20.0)
                            .radius(10.0)
                            .fill(if live { k.c.bg_contrast } else { k.c.bg_button_neutral })
                            .on_press(|s: &mut State, _: &mut rune::Tx| s.routing_live = !s.routing_live),
                    ),
            )
            .child(entries)
            .build(k),
    );
    body.child(hint(k, t!("routing.hint")))
}
