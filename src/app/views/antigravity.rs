//! Antigravity: the Antigravity accounts, their models and cooldowns.

use rune::{El, col, row, text};
use rune_kit::{Badge, BadgeVariant, Button, ButtonVariant, Kit};

use super::{Section, empty, hint, json_summary, page_title};
use super::credentials::{account_name, cooldown_button};
use crate::app::{Load, OAuthStatus, Page, State};
use crate::jobs::Job;
use crate::t;

pub fn antigravity(s: &State, k: &Kit) -> El {
    let mut body = col()
        .key("antigravity")
        .gap(20.0)
        .child(page_title(k, t!("antigravity.title"), t!("antigravity.subtitle")));

    let actions = row()
        .key("antigravity-actions")
        .gap(8.0)
        .child(
            Button::new(t!("common.reload"))
                .variant(ButtonVariant::Outline)
                .disabled(s.busy())
                .on_press(|s: &mut State, tx: &mut rune::Tx| s.start(Job::Credentials, tx))
                .build(k),
        )
        .child(
            Button::new(t!("antigravity.signIn"))
                .variant(ButtonVariant::Submit)
                .disabled(s.busy() || s.oauth.status == OAuthStatus::Waiting)
                .on_press(|s: &mut State, tx: &mut rune::Tx| {
                    s.page = Page::Oauth;
                    s.start(Job::OauthStart("antigravity".into()), tx);
                })
                .build(k),
        );

    let list = match &s.credentials {
        Load::Ready(v) => account_list(k, v, s.busy()),
        Load::Failed(e) => hint(k, t!("credentials.loadFailed", error = e)),
        Load::Idle => empty(k, t!("credentials.idle")),
    };
    body = body.child(Section::new(t!("antigravity.accounts")).action(actions).child(list).build(k));

    let models = match &s.model_definitions {
        Load::Ready((channel, value)) if channel == "antigravity" => hint(k, json_summary(value)),
        _ => hint(k, t!("antigravity.noModels")),
    };
    body = body.child(
        Section::new(t!("antigravity.models"))
            .action(
                Button::new(t!("common.models"))
                    .variant(ButtonVariant::Ghost)
                    .disabled(s.busy())
                    .on_press(|s: &mut State, tx: &mut rune::Tx| s.start(Job::ModelDefinitions("antigravity".into()), tx))
                    .build(k),
            )
            .child(col().key("antigravity-models").w_full().gap(4.0).child(models))
            .build(k),
    );

    if let Load::Ready((name, models)) = &s.credential_models
        && s.credentials.ready().is_some_and(|v| entries(v).iter().any(|item| is_antigravity(item) && account_name(item).as_ref() == Some(name))) {
        body = body.child(
            Section::new(t!("credentials.models", name = name))
                .child(col().key("models").w_full().gap(4.0).child(hint(k, json_summary(models))))
                .build(k),
        );
    }

    body
}

/// The credential entries the server reports, flattened from its `files` list or a bare map.
fn entries(value: &serde_json::Value) -> Vec<&serde_json::Value> {
    let value = value.get("files").unwrap_or(value);
    match value {
        serde_json::Value::Array(items) => items.iter().collect(),
        serde_json::Value::Object(map) => map.values().collect(),
        _ => Vec::new(),
    }
}

fn is_antigravity(item: &serde_json::Value) -> bool {
    item.get("provider").or_else(|| item.get("type")).and_then(|v| v.as_str()).map_or_else(
        || account_name(item).is_some_and(|name| name.to_lowercase().contains("antigravity")),
        |provider| provider.eq_ignore_ascii_case("antigravity"),
    )
}

fn account_list(k: &Kit, value: &serde_json::Value, busy: bool) -> El {
    let accounts: Vec<&serde_json::Value> = entries(value)
        .into_iter()
        .filter(|item| is_antigravity(item))
        .collect();
    if accounts.is_empty() {
        return empty(k, t!("antigravity.none"));
    }
    let mut list = col().key("antigravity-list").w_full().gap(6.0);
    for item in accounts {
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
                .key(format!("antigravity/{name}"))
                .w_full()
                .gap(12.0)
                .center_y()
                .py(4.0)
                .child(text(name).font(k.ty.ui_medium).color(k.c.text_base).grow(1.0))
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
