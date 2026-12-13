//! The page bodies. Each page is a plain function from state to an `El`.

mod antigravity;
mod credentials;
mod clients;
mod logs;
mod mcp;
mod oauth;
mod overview;
mod plugins;
mod providers;
mod routing;
mod settings;
mod usage;
mod wizard;

use rune::{El, ScrollSpec, TextEdit, col, row, text};
use rune_kit::{Kit, TextArea, TextInput};

use crate::app::{Page, State};

/// A settings group, with optional controls aligned to its heading.
struct Section {
    title: String,
    action: Option<El>,
    description: Option<String>,
    children: Vec<El>,
}

impl Section {
    fn new(title: impl Into<String>) -> Self {
        Self { title: title.into(), action: None, description: None, children: Vec::new() }
    }

    fn action(mut self, action: El) -> Self {
        self.action = Some(action);
        self
    }

    fn description(mut self, description: impl Into<String>) -> Self {
        self.description = Some(description.into());
        self
    }

    fn child(mut self, child: El) -> Self {
        self.children.push(child);
        self
    }

    fn build(self, k: &Kit) -> El {
        let mut section = col().role("group").label(self.title.clone()).w_full().px(20.0).py(20.0)
            .radius(8.0).fill(k.c.layer_01).border(1.0, k.c.border_muted).gap(16.0)
            .child(row().w_full().center_y().gap(12.0).flex_wrap()
                .child(text(self.title).font(k.ty.ui_medium).color(k.c.text_base).grow(1.0).min_w(110.0).wrap_anywhere())
                .children(self.action));
        if let Some(description) = self.description {
            section = section.child(hint(k, description));
        }
        section.child(rune::el().w_full().h(1.0).fill(k.c.border_muted)).children(self.children)
    }
}

/// Builds the body of the active page.
pub fn page(s: &State, k: &Kit) -> El {
    col()
        .key(format!("page/{}", s.page.label()))
        .grow(1.0)
        .min_h(0.0)
        .min_w(0.0).shrink().max_w(728.0)
        .h_full()
        .scroll(ScrollSpec::default())
        .child(
            col()
                .key("page-inner")
                .w_full()
                .py(48.0)
                .child(match s.page {
                    Page::Overview => overview::overview(s, k),
                    Page::Providers => providers::providers(s, k),
                    Page::Keys => providers::keys(s, k),
                    Page::Usage => usage::usage(s, k),
                    Page::Credentials => credentials::credentials(s, k),
                    Page::Antigravity => antigravity::antigravity(s, k),
                    Page::Oauth => oauth::oauth(s, k),
                    Page::Clients => clients::clients(s, k),
                    Page::Mcp => mcp::mcp(s, k),
                    Page::Routing => routing::routing(s, k),
                    Page::Logs => logs::logs(s, k),
                    Page::Plugins => plugins::plugins(s, k),
                    Page::Settings => settings::settings(s, k),
                    Page::Wizard => wizard::wizard(s, k),
                }),
        )
}

/// A muted line of body text.
pub fn hint(k: &Kit, message: impl Into<String>) -> El {
    text(message.into()).font(k.ty.ui.lh(18.0)).color(k.c.text_muted).shrink().wrap_anywhere()
}

/// A short label + value row.
pub fn field(k: &Kit, label: &str, value: impl Into<String>) -> El {
    row()
        .key(format!("field/{label}"))
        .w_full().gap(16.0).py(5.0).center_y()
        .child(text(label.to_string()).font(k.ty.ui).color(k.c.text_muted).w(180.0).wrap_anywhere())
        .child(text(value.into()).font(k.ty.ui_medium).color(k.c.text_base).shrink().wrap_anywhere().selectable(true))
}

/// Renders a JSON value compactly for a detail row.
pub fn json_summary(value: &serde_json::Value) -> String {
    let s = value.to_string();
    if s.chars().count() > 160 { s.chars().take(157).collect::<String>() + "…" } else { s }
}

/// A page placeholder for when there is nothing to show.
pub fn empty(k: &Kit, message: &str) -> El {
    col().key("empty").w_full().py(24.0).center().child(text(message).font(k.ty.ui).color(k.c.text_muted).wrap())
}

/// The page header line: a title and a description.
pub fn page_title(k: &Kit, title: &str, description: &str) -> El {
    col()
        .key("page-title")
        .gap(6.0).mb(8.0)
        .child(text(title).font(rune::TextStyle::new(15.0, 600.0).lh(24.0)).color(k.c.text_base))
        .child(hint(k, description))
}

/// A labelled input row: the field's name on the left, the input on the right.
pub fn text_row(k: &Kit, key: &str, label: &str, edit: &TextEdit, secure: bool, on_edit: impl for<'a> Fn(&'a mut State) -> &'a mut TextEdit + 'static) -> El {
    let mut input = TextInput::new(edit).label(label).width(None).on_edit(on_edit);
    if secure {
        input = input.secure();
    }
    row()
        .key(format!("row/{key}"))
        .w_full()
        .gap(12.0)
        .center_y()
        .child(col().key("label").grow(1.0).min_w(104.0).child(text(label.to_string()).font(k.ty.ui_medium).color(k.c.text_base).wrap_anywhere()))
        .child(col().key("control").w(320.0).shrink().min_w(0.0).child(input.build(k)))
}

/// JSON documents keep their line breaks and scroll inside a bounded editor.
fn json_editor(k: &Kit, key: &str, label: &str, edit: &TextEdit, on_edit: impl for<'a> Fn(&'a mut State) -> &'a mut TextEdit + 'static) -> El {
    col().key(format!("row/{key}")).w_full().gap(8.0)
        .child(text(label).font(k.ty.ui_medium).color(k.c.text_base).wrap())
        .child(TextArea::new(edit).label(label).width(None).auto_grow(3, 8).wrap_anywhere()
            .return_inserts_newline(true).on_edit(on_edit).build(k))
}

/// Renders a JSON object's entries as label/value rows (one level deep).
pub fn object_rows(k: &Kit, value: &serde_json::Value) -> El {
    let mut list = col().key("object").w_full().gap(4.0);
    match value {
        serde_json::Value::Object(map) => {
            for (key, v) in map {
                list = list.child(field(k, key, json_summary(v)));
            }
        }
        other => list = list.child(hint(k, json_summary(other))),
    }
    list
}

/// Renders a JSON array of strings or objects as one row each.
pub fn list_rows(k: &Kit, value: &serde_json::Value) -> El {
    let mut list = col().key("list").w_full().gap(4.0);
    match value {
        serde_json::Value::Array(items) => {
            for (i, item) in items.iter().enumerate() {
                list = list.child(field(k, &i.to_string(), json_summary(item)));
            }
        }
        other => list = list.child(hint(k, json_summary(other))),
    }
    list
}

/// A small error line, or nothing.
pub fn error_line(k: &Kit, message: &Option<String>) -> El {
    match message {
        Some(m) => text(m.clone()).font(k.ty.small).color(k.c.danger.fg).wrap_anywhere().selectable(true),
        None => rune::el().key("no-error").w(0.0),
    }
}
