//! Plugins: installed plugins and the store catalog.

use rune::{El, col, row};
use rune_kit::{Button, ButtonVariant, Kit};

use super::{Section, empty, hint, json_summary, page_title, text_row};
use crate::app::{Load, State};
use crate::jobs::Job;
use crate::t;

pub fn plugins(s: &State, k: &Kit) -> El {
    let mut body = col()
        .key("plugins")
        .gap(20.0)
        .child(page_title(k, t!("plugins.title"), t!("plugins.subtitle")));

    let installed = match &s.plugins {
        Load::Ready(v) => entries(k, v, EntryMode::Installed, s.busy()),
        Load::Failed(e) => hint(k, t!("plugins.loadFailed", error = e)),
        Load::Idle => empty(k, t!("plugins.idle")),
    };
    body = body.child(
        Section::new(t!("plugins.installed"))
            .action(
                Button::new(t!("common.reload"))
                    .variant(ButtonVariant::Outline)
                    .disabled(s.busy())
                    .on_press(|s: &mut State, tx: &mut rune::Tx| s.start(Job::Plugins, tx))
                    .build(k),
            )
            .child(installed)
            .build(k),
    );

    let store = match &s.plugin_store {
        Load::Ready(v) => entries(k, v, EntryMode::Store, s.busy()),
        Load::Failed(e) => hint(k, t!("plugins.loadStoreFailed", error = e)),
        Load::Idle => empty(k, t!("plugins.storeIdle")),
    };
    body = body.child(
        Section::new(t!("plugins.store"))
            .action(
                Button::new(t!("common.reload"))
                    .variant(ButtonVariant::Outline)
                    .disabled(s.busy())
                    .on_press(|s: &mut State, tx: &mut rune::Tx| s.start(Job::PluginStore, tx))
                    .build(k),
            )
            .child(store)
            .build(k),
    );
    body = body.child(quota_card(s, k));
    body
}

/// Quota of the selected plugin and account.
fn quota_card(s: &State, k: &Kit) -> El {
    let id = s.quota_plugin.clone();
    let disabled = s.busy() || id.is_empty() || s.quota_auth_index.text.trim().is_empty();
    let mut card = Section::new(t!("plugins.quota"))
        .description(if id.is_empty() { t!("plugins.quotaHint").to_string() } else { id.clone() })
        .child(
            col()
                .key("quota-form")
                .w_full()
                .gap(12.0)
                .child(text_row(k, "quota/auth-index", t!("plugins.authIndex"), &s.quota_auth_index, false, |s| &mut s.quota_auth_index))
                .child(
                    row()
                        .key("quota-actions")
                        .gap(8.0)
                        .child(
                            Button::new(t!("plugins.readQuota"))
                                .variant(ButtonVariant::Outline)
                                .disabled(disabled)
                                .on_press(move |s: &mut State, tx: &mut rune::Tx| {
                                    let id = s.quota_plugin.clone();
                                    s.start(Job::PluginQuota { id, auth_index: s.quota_auth_index.text.trim().into() }, tx)
                                })
                                .build(k),
                        )
                        .child(
                            Button::new(t!("plugins.clearQuota"))
                                .variant(ButtonVariant::Danger)
                                .disabled(disabled)
                                .on_press(move |s: &mut State, tx: &mut rune::Tx| {
                                    let id = s.quota_plugin.clone();
                                    s.start(Job::PluginQuotaClear { id, auth_index: s.quota_auth_index.text.trim().into() }, tx)
                                })
                                .build(k),
                        ),
                ),
        );
    card = match &s.plugin_quota {
        Load::Idle => card,
        Load::Failed(e) => card.child(hint(k, t!("plugins.quotaFailed", error = e))),
        Load::Ready((id, value)) => card.child(
            col()
                .key("quota-value")
                .w_full()
                .gap(4.0)
                .child(rune::text(id.clone()).font(k.ty.small).color(k.c.text_muted).wrap_anywhere())
                .child(rune::text(serde_json::to_string_pretty(value).unwrap_or_default()).font(k.ty.mono).color(k.c.text_base).wrap_anywhere().selectable(true)),
        ),
    };
    card.build(k)
}

enum EntryMode {
    Installed,
    Store,
}

/// One row per plugin: its id/name plus the action that belongs to the list it came from.
fn entries(k: &Kit, value: &serde_json::Value, mode: EntryMode, busy: bool) -> El {
    let value = value.get("plugins").unwrap_or(value);
    let items: Vec<&serde_json::Value> = match value {
        serde_json::Value::Array(items) => items.iter().collect(),
        serde_json::Value::Object(map) => map.values().collect(),
        other => return hint(k, json_summary(other)),
    };
    if items.is_empty() {
        return empty(k, t!("plugins.nothing"));
    }
    let mut list = col().key("plugin-list").w_full().gap(6.0);
    for item in items {
        let Some(id) = item.get("id").and_then(|v| v.as_str()).filter(|id| !id.trim().is_empty()) else { continue };
        let id = id.to_string();
        let label = item.get("name").and_then(|v| v.as_str()).unwrap_or(&id).to_string();
        let description = item.get("description").and_then(|v| v.as_str()).unwrap_or("").to_string();
        let row_id = item.get("store_id").and_then(|v| v.as_str()).unwrap_or(&id);
        let row_key = format!("plugin/{row_id}");
        let action = match mode {
            EntryMode::Installed => {
                let remove_id = id.clone();
                let quota_id = id.clone();
                row()
                    .gap(6.0)
                    .child(
                        Button::new(t!("plugins.quota"))
                            .variant(ButtonVariant::Outline)
                            .disabled(busy)
                            .on_press(move |s: &mut State| {
                                s.quota_plugin = quota_id.clone();
                                s.plugin_quota = Load::Idle;
                            })
                            .build(k),
                    )
                    .child(
                        Button::new(t!("common.remove"))
                            .variant(ButtonVariant::Danger)
                            .disabled(busy)
                            .on_press(move |s: &mut State, tx: &mut rune::Tx| s.start(Job::PluginRemove(remove_id.clone()), tx))
                            .build(k),
                    )
            }
            EntryMode::Store => {
                let source = item.get("source_id").and_then(|v| v.as_str()).unwrap_or_default().to_string();
                Button::new(t!("common.install"))
                    .variant(ButtonVariant::Submit)
                    .disabled(busy)
                    .on_press(move |s: &mut State, tx: &mut rune::Tx| s.start(Job::PluginInstall { id: id.clone(), source: source.clone() }, tx))
                    .build(k)
            }
        };
        list = list.child(
            row()
                .key(row_key)
                .w_full()
                .gap(12.0)
                .center_y()
                .py(4.0)
                .child(col().grow(1.0).min_w(0.0).gap(2.0)
                    .child(rune::text(label).font(k.ty.ui_medium).color(k.c.text_base).wrap_anywhere())
                    .child(rune::text(description).font(k.ty.small).color(k.c.text_muted).wrap_anywhere()))
                .child(action),
        );
    }
    list
}
