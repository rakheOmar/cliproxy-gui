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
    account_rows(k, items, busy, "credential", t!("credentials.none"))
}

pub(super) fn account_rows(k: &Kit, items: Vec<&serde_json::Value>, busy: bool, prefix: &str, none: &str) -> El {
    let mut list = col().key(format!("{prefix}-list")).w_full().gap(12.0);
    let mut found = false;
    for item in items {
        let Some(name) = account_name(item) else { continue };
        found = true;
        let status = item["status"].as_str().unwrap_or_default().trim();
        let disabled = item["disabled"].as_bool().unwrap_or(status == "disabled");
        let (status, badge) = match status {
            _ if disabled => (t!("common.disabled"), BadgeVariant::Danger),
            "" | "active" => (t!("common.active"), BadgeVariant::Success),
            other => (other, BadgeVariant::Warning),
        };
        let action = |label, variant, job: Job| {
            Button::new(label).variant(variant).disabled(busy)
                .on_press(move |s: &mut State, tx: &mut rune::Tx| s.start(job.clone(), tx)).build(k)
        };
        list = list.child(
            col().key(format!("{prefix}/{name}")).w_full().gap(8.0).py(4.0)
                .child(row().w_full().gap(12.0).center_y()
                    .child(text(&name).font(k.ty.ui_medium).color(k.c.text_base).grow(1.0).wrap_anywhere())
                    .child(Badge::new(status).variant(badge).build(k)))
                .child(row().w_full().gap(8.0).flex_wrap()
                    .child(cooldown_button(k, item, busy))
                    .child(action(if disabled { t!("common.enable") } else { t!("common.disable") }, ButtonVariant::Neutral,
                        Job::CredentialStatus { name: name.clone(), disabled: !disabled }))
                    .child(action(t!("common.models"), ButtonVariant::Ghost, Job::CredentialModels(name.clone())))
                    .child(action(t!("common.refresh"), ButtonVariant::Ghost, Job::CredentialRefresh(name.clone())))
                    .child(action(t!("common.delete"), ButtonVariant::Danger, Job::CredentialDelete { name, all: false }))),
        );
    }
    if found { list } else { empty(k, none) }
}

pub(super) fn account_name(item: &serde_json::Value) -> Option<String> {
    ["name", "id"].into_iter().find_map(|key| item[key].as_str().filter(|s| !s.trim().is_empty())).map(str::to_string)
}

fn cooldown_button(k: &Kit, item: &serde_json::Value, busy: bool) -> El {
    let index = item.get("auth_index").and_then(|v| v.as_str()).unwrap_or_default().trim().to_string();
    Button::new(t!("credentials.resetCooldowns"))
        .variant(ButtonVariant::Neutral)
        .disabled(busy || index.is_empty())
        .on_press(move |s: &mut State, tx: &mut rune::Tx| s.start(Job::CooldownReset(index.clone()), tx))
        .build(k)
}
