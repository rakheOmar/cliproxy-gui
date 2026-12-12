//! Sign in: OAuth flows for the providers the server supports.

use rune::{El, col, row, text};
use rune_kit::{Badge, BadgeVariant, Button, ButtonVariant, Kit};

use super::{Section, field, hint, page_title, text_row};
use crate::app::{OAuthStatus, State};
use crate::jobs::Job;
use crate::t;

/// Providers the Management API can start a sign-in for.
const PROVIDERS: &[(&str, &str)] = &[
    ("claude", "Claude Code"),
    ("codex", "ChatGPT Codex"),
    ("antigravity", "Antigravity"),
    ("kimi", "Kimi"),
    ("kimi-ai", "Kimi AI"),
    ("xai", "xAI / Grok"),
    ("devin", "Devin"),
    ("meta", "Meta"),
];

pub fn oauth(s: &State, k: &Kit) -> El {
    let mut body = col()
        .key("oauth")
        .gap(20.0)
        .child(page_title(k, t!("oauth.title"), t!("oauth.subtitle")));

    let mut grid = row().key("providers").flex_wrap().gap(8.0);
    for (id, label) in PROVIDERS {
        let id = id.to_string();
        grid = grid.child(
            Button::new(*label)
                .variant(ButtonVariant::Neutral)
                .disabled(s.busy() || s.oauth.status == OAuthStatus::Waiting)
                .on_press(move |s: &mut State, tx: &mut rune::Tx| s.start(Job::OauthStart(id.clone()), tx))
                .build(k),
        );
    }
    body = body.child(Section::new(t!("oauth.connect")).child(grid).build(k));

    let (status, variant) = match &s.oauth.status {
        OAuthStatus::Idle => (t!("oauth.idle").to_string(), BadgeVariant::Neutral),
        OAuthStatus::Waiting => (t!("oauth.waiting").to_string(), BadgeVariant::Warning),
        OAuthStatus::Done => (t!("oauth.done").to_string(), BadgeVariant::Success),
        OAuthStatus::Failed(e) => (t!("oauth.failed", error = e), BadgeVariant::Danger),
    };
    let mut session = col()
        .key("oauth-session")
        .w_full()
        .gap(6.0)
        .child(row().key("oauth-status").gap(12.0).center_y().child(Badge::new(status).variant(variant).build(k)))
        .child(field(k, t!("oauth.provider"), s.oauth.provider.clone().unwrap_or_default()))
        .child(field(k, t!("oauth.state"), s.oauth.state.clone().unwrap_or_default()));
    if let Some(url) = &s.oauth.url {
        session = session.child(field(k, t!("oauth.url"), url.clone()));
    }
    if let Some(code) = &s.oauth.user_code {
        session = session.child(
            row()
                .key("device-code")
                .gap(12.0)
                .center_y()
                .child(text(t!("oauth.deviceCode")).font(k.ty.small).color(k.c.text_faint))
                .child(text(code.clone()).font(k.ty.mono).color(k.c.text_accent)),
        );
    }
    if let Some(state) = s.oauth.state.clone().filter(|_| s.oauth.status == OAuthStatus::Waiting) {
        session = session.child(
            row()
                .key("oauth-actions")
                .gap(8.0)
                .child(
                    Button::new(t!("common.cancel"))
                        .variant(ButtonVariant::Danger)
                        .disabled(s.busy())
                        .on_press(move |s: &mut State, tx: &mut rune::Tx| s.start(Job::OauthCancel(state.clone()), tx))
                        .build(k),
                ),
        );
    }
    if s.oauth.status == OAuthStatus::Waiting {
        session = session.child(hint(k, t!("oauth.pollHint")));
    }
    body = body.child(Section::new(t!("oauth.currentFlow")).child(session).build(k));
    body.child(vertex_card(s, k))
}

/// Imports a Vertex service-account credential from pasted JSON.
fn vertex_card(s: &State, k: &Kit) -> El {
    Section::new(t!("oauth.vertex"))
        .description(t!("oauth.vertexHint"))
        .child(
            col()
                .key("vertex-import")
                .w_full()
                .gap(12.0)
                .child(text_row(k, "vertex/json", t!("oauth.vertexJson"), &s.vertex_json, false, |s| &mut s.vertex_json))
                .child(
                    Button::new(t!("oauth.import"))
                        .variant(ButtonVariant::Submit)
                        .disabled(s.busy())
                        .on_press(|s: &mut State, tx: &mut rune::Tx| match serde_json::from_str::<serde_json::Value>(&s.vertex_json.text) {
                            Ok(credential) if credential.is_object() => s.start(Job::OauthImportVertex(credential), tx),
                            _ => s.toast(t!("oauth.vertexInvalid").to_string(), true),
                        })
                        .build(k),
                ),
        )
        .build(k)
}
