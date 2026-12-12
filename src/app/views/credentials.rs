//! Credentials: the signed-in accounts, their status and per-account actions.

use rune::{El, col, row, text};
use rune_kit::{Badge, BadgeVariant, Button, ButtonVariant, Kit};

use super::{Section, empty, hint, json_summary, page_title};
use crate::app::{Load, State};
use crate::jobs::Job;
use crate::t;

pub fn credentials(s: &State, k: &Kit) -> El {
    let mut body = col()
        .key("credentials")
        .gap(20.0)
        .child(page_title(k, t!("credentials.title"), t!("credentials.subtitle")));

    let actions = row()
        .key("credential-actions")
        .gap(8.0)
        .child(
            Button::new(t!("common.reload"))
                .variant(ButtonVariant::Outline)
                .disabled(s.busy())
                .on_press(|s: &mut State, tx: &mut rune::Tx| s.start(Job::Credentials, tx))
                .build(k),
        );

    let list = match &s.credentials {
        Load::Ready(v) => credential_list(k, v, s.busy()),
        Load::Failed(e) => hint(k, t!("credentials.loadFailed", error = e)),
        Load::Idle => empty(k, t!("credentials.idle")),
    };
    body = body.child(Section::new(t!("credentials.accounts")).action(actions).child(list).build(k));

    if let Load::Ready((name, models)) = &s.credential_models {
        body = body.child(
            Section::new(t!("credentials.models", name = name))
                .child(col().key("models").w_full().gap(4.0).child(hint(k, json_summary(models))))
                .build(k),
        );
    }

    body
}

fn credential_list(k: &Kit, value: &serde_json::Value, busy: bool) -> El {
    let value = value.get("files").unwrap_or(value);
    let items: Vec<&serde_json::Value> = match value {
        serde_json::Value::Array(items) => items.iter().collect(),
        serde_json::Value::Object(map) => map.values().collect(),
        other => return hint(k, json_summary(other)),
    };
    if items.is_empty() {
        return empty(k, t!("credentials.none"));
    }
    let mut list = col().key("credential-list").w_full().gap(6.0);
    for item in items {
        let Some(name) = account_name(item) else { continue };
        let status = item.get("status").or_else(|| item.get("disabled")).map(|v| json_summary(v)).unwrap_or_else(|| t!("common.active").into());
        let disabled = item.get("disabled").and_then(|v| v.as_bool()).unwrap_or(false);
        let badge = if disabled { BadgeVariant::Danger } else { BadgeVariant::Success };
        let n = name.clone();
        let n2 = name.clone();
        let n3 = name.clone();
        let n4 = name.clone();
        list = list.child(
            row()
                .key(format!("credential/{name}"))
                .w_full()
                .gap(12.0)
                .center_y()
                .py(4.0)
                .child(text(name.clone()).font(k.ty.ui_medium).color(k.c.text_base).grow(1.0))
                .child(Badge::new(status).variant(badge).build(k))
                .child(cooldown_button(k, item, busy))
                .child(
                    Button::new(if disabled { t!("common.enable") } else { t!("common.disable") })
                        .variant(ButtonVariant::Neutral)
                        .disabled(busy)
                        .on_press(move |s: &mut State, tx: &mut rune::Tx| s.start(Job::CredentialStatus { name: n.clone(), disabled: !disabled }, tx))
                        .build(k),
                )
                .child(
                    Button::new(t!("common.models"))
                        .variant(ButtonVariant::Ghost)
                        .disabled(busy)
                        .on_press(move |s: &mut State, tx: &mut rune::Tx| s.start(Job::CredentialModels(n2.clone()), tx))
                        .build(k),
                )
                .child(
                    Button::new(t!("common.refresh"))
                        .variant(ButtonVariant::Ghost)
                        .disabled(busy)
                        .on_press(move |s: &mut State, tx: &mut rune::Tx| s.start(Job::CredentialRefresh(n3.clone()), tx))
                        .build(k),
                )
                .child(
                    Button::new(t!("common.delete"))
                        .variant(ButtonVariant::Danger)
                        .disabled(busy)
                        .on_press(move |s: &mut State, tx: &mut rune::Tx| s.start(Job::CredentialDelete { name: n4.clone(), all: false }, tx))
                        .build(k),
                ),
        );
    }
    list
}

pub(super) fn account_name(item: &serde_json::Value) -> Option<String> {
    item.get("name").or_else(|| item.get("id"))?.as_str().filter(|s| !s.trim().is_empty()).map(str::to_string)
}

pub(super) fn cooldown_button(k: &Kit, item: &serde_json::Value, busy: bool) -> El {
    let index = item.get("auth_index").and_then(|v| v.as_str()).unwrap_or_default().trim().to_string();
    Button::new(t!("credentials.resetCooldowns"))
        .variant(ButtonVariant::Neutral)
        .disabled(busy || index.is_empty())
        .on_press(move |s: &mut State, tx: &mut rune::Tx| s.start(Job::CooldownReset(index.clone()), tx))
        .build(k)
}
