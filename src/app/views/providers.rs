//! Providers and client keys: view config sections, edit one path, and list client API keys.

use rune::{El, col, row, text};
use rune_kit::{Button, ButtonVariant, Kit};

use super::{Section, empty, hint, json_editor, object_rows, page_title, text_row};
use crate::app::{Load, State};
use crate::jobs::{Job, WriteOp};
use crate::t;

pub fn providers(s: &State, k: &Kit) -> El {
    let mut body = col()
        .key("providers")
        .gap(20.0)
        .child(page_title(k, t!("providers.title"), t!("providers.subtitle")));

    let load = match &s.config {
        Load::Ready(v) => object_rows(k, v),
        Load::Failed(e) => hint(k, t!("providers.configFailed", error = e)),
        Load::Idle => empty(k, t!("providers.idle")),
    };
    let path_disabled = s.busy() || s.edit_path.text.trim().trim_matches('/').trim().is_empty();
    body = body.child(
        Section::new(t!("providers.config"))
            .action(
                row()
                    .key("config-actions")
                    .gap(8.0)
                    .child(
                        Button::new(t!("common.reload"))
                            .variant(ButtonVariant::Outline)
                            .disabled(s.busy())
                            .on_press(|s: &mut State, tx: &mut rune::Tx| s.start(Job::Config, tx))
                            .build(k),
                    )
                    .child(
                        Button::new(t!("providers.viewYaml"))
                            .variant(ButtonVariant::Ghost)
                            .disabled(s.busy())
                            .on_press(|s: &mut State, tx: &mut rune::Tx| s.start(Job::ConfigYaml, tx))
                            .build(k),
                    ),
            )
            .child(load)
            .build(k),
    );

    body = body.child(
        Section::new(t!("providers.editPath"))
            .child(
                col()
                    .key("edit-path")
                    .w_full()
                    .gap(12.0)
                    .child(text_row(k, "edit-path", t!("providers.path"), &s.edit_path, false, |s| &mut s.edit_path))
                    .child(json_editor(k, "edit-value", t!("providers.jsonValue"), &s.edit_value, |s| &mut s.edit_value))
                    .child(
                        row()
                            .key("edit-actions")
                            .flex_wrap()
                            .gap(8.0)
                            .child(
                                Button::new(t!("providers.patch"))
                                    .variant(ButtonVariant::Submit)
                                    .disabled(path_disabled)
                                    .on_press(|s: &mut State, tx: &mut rune::Tx| {
                                        let path = s.edit_path.text.trim().to_string();
                                        match serde_json::from_str(&s.edit_value.text) {
                                            Ok(v) => s.write(&path, WriteOp::Patch(v), tx),
                                            Err(e) => s.toast(t!("providers.invalidJson", error = e), true),
                                        }
                                    })
                                    .build(k),
                            )
                            .child(
                                Button::new(t!("providers.replace"))
                                    .variant(ButtonVariant::Submit)
                                    .disabled(path_disabled)
                                    .on_press(|s: &mut State, tx: &mut rune::Tx| {
                                        let path = s.edit_path.text.trim().to_string();
                                        match serde_json::from_str(&s.edit_value.text) {
                                            Ok(v) => s.write(&path, WriteOp::Put(v), tx),
                                            Err(e) => s.toast(t!("providers.invalidJson", error = e), true),
                                        }
                                    })
                                    .build(k),
                            )
                            .child(
                                Button::new(t!("providers.deletePath"))
                                    .variant(ButtonVariant::Danger)
                                    .disabled(path_disabled)
                                    .on_press(|s: &mut State, tx: &mut rune::Tx| {
                                        let path = s.edit_path.text.trim().to_string();
                                        s.write(&path, WriteOp::Delete, tx);
                                    })
                                    .build(k),
                            )
                            .child(
                                Button::new(t!("providers.loadPath"))
                                    .variant(ButtonVariant::Ghost)
                                    .disabled(path_disabled)
                                    .on_press(|s: &mut State, tx: &mut rune::Tx| {
                                        let path = s.edit_path.text.trim().to_string();
                                        s.start(Job::ConfigNode(path), tx);
                                    })
                                    .build(k),
                            )
                            .child(hint(k, t!("providers.writesHint"))),
                    ),
            )
            .build(k),
    );

    if let Load::Failed(e) = &s.config_node {
        body = body.child(Section::new(t!("providers.node")).child(hint(k, t!("providers.nodeFailed", error = e))).build(k));
    }
    if let Some((path, value)) = s.config_node.ready() {
        body = body.child(Section::new(t!("providers.nodeTitle", path = path)).child(object_rows(k, value)).build(k));
    }

    match &s.config_yaml {
        Load::Ready(yaml) => body = body.child(Section::new(t!("providers.yaml")).child(text(yaml.clone()).font(k.ty.mono).color(k.c.text_muted).wrap_anywhere().selectable(true)).build(k)),
        Load::Failed(e) => body = body.child(Section::new(t!("providers.yaml")).child(hint(k, t!("providers.yamlFailed", error = e))).build(k)),
        Load::Idle => {}
    }

    let api_call = match &s.api_call_result {
        Load::Ready(v) => object_rows(k, v),
        Load::Failed(e) => hint(k, e),
        Load::Idle => empty(k, t!("providers.apiCallIdle")),
    };
    body = body.child(
        Section::new(t!("providers.apiCall"))
            .child(
                col()
                    .key("api-call")
                    .w_full()
                    .gap(12.0)
                    .child(json_editor(k, "api-call-body", t!("providers.apiCallBody"), &s.api_call_body, |s| &mut s.api_call_body))
                    .child(
                        Button::new(t!("providers.send"))
                            .variant(ButtonVariant::Submit)
                            .disabled(s.busy())
                            .on_press(|s: &mut State, tx: &mut rune::Tx| match serde_json::from_str(&s.api_call_body.text) {
                                Ok(v) => s.start(Job::ApiCall(v), tx),
                                Err(e) => s.toast(t!("providers.invalidJson", error = e), true),
                            })
                            .build(k),
                    )
                    .child(api_call),
            )
            .build(k),
    );

    body
}

pub fn keys(s: &State, k: &Kit) -> El {
    let mut body = col()
        .key("keys")
        .gap(20.0)
        .child(page_title(k, t!("keys.title"), t!("keys.subtitle")));

    let load = match &s.config {
        Load::Ready(v) => match v.get("access").and_then(|a| a.get("api-keys")) {
            Some(keys) => super::list_rows(k, keys),
            None => hint(k, t!("keys.noSection")),
        },
        Load::Failed(e) => hint(k, t!("providers.configFailed", error = e)),
        Load::Idle => empty(k, t!("keys.idle")),
    };
    body = body.child(
        Section::new(t!("keys.apiKeys"))
            .action(
                Button::new(t!("common.reload"))
                    .variant(ButtonVariant::Outline)
                    .disabled(s.busy())
                    .on_press(|s: &mut State, tx: &mut rune::Tx| s.start(Job::Config, tx))
                    .build(k),
            )
            .child(load)
            .build(k),
    );

    let usage = match &s.usage_api_keys {
        Load::Ready(v) => object_rows(k, v),
        Load::Failed(e) => hint(k, t!("keys.usageFailed", error = e)),
        Load::Idle => empty(k, t!("keys.usageIdle")),
    };
    body = body.child(
        Section::new(t!("keys.usageByKey"))
            .action(
                Button::new(t!("keys.loadUsage"))
                    .variant(ButtonVariant::Outline)
                    .disabled(s.busy())
                    .on_press(|s: &mut State, tx: &mut rune::Tx| s.start(Job::UsageApiKeys, tx))
                    .build(k),
            )
            .child(usage)
            .build(k),
    );
    body
}
