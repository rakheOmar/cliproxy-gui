//! MCP servers and agent skills found in the known client files.

use rune::{El, col, row};
use rune_kit::{Badge, BadgeVariant, Button, ButtonVariant, Kit};

use super::{Section, empty, error_line, json_editor, page_title, text_row};
use crate::app::{Load, State};
use crate::jobs::Job;
use crate::mcp::{Server, Skill};
use crate::t;

pub fn mcp(s: &State, k: &Kit) -> El {
    let mut body = col()
        .key("mcp")
        .gap(20.0)
        .child(page_title(k, t!("mcp.title"), t!("mcp.subtitle")))
        .child(
            row()
                .key("mcp-actions")
                .gap(8.0)
                .child(
                    Button::new(t!("mcp.rescan"))
                        .variant(ButtonVariant::Outline)
                        .disabled(s.busy())
                        .on_press(|s: &mut State, tx: &mut rune::Tx| s.start(Job::McpDetect, tx))
                        .build(k),
                ),
        );

    body = body.child(Section::new(t!("mcp.servers")).child(servers(s, k)).build(k));
    body = body.child(Section::new(t!("mcp.add")).child(add_server(s, k)).build(k));
    body = body.child(Section::new(t!("mcp.skills")).child(skills(s, k)).build(k));
    body
}

/// The MCP server list, one row per server.
fn servers(s: &State, k: &Kit) -> El {
    let list = match &s.mcp_servers {
        Load::Idle => return empty(k, t!("mcp.scanHint")),
        Load::Failed(e) => return error_line(k, &Some(e.clone())),
        Load::Ready(list) => list,
    };
    if list.is_empty() {
        return empty(k, t!("mcp.noServers"));
    }
    let mut rows = col().key("mcp-servers").w_full().gap(8.0);
    for server in list {
        rows = rows.child(server_row(k, server, s.busy()));
    }
    rows
}

fn server_row(k: &Kit, server: &Server, busy: bool) -> El {
    let path = server.path.display().to_string();
    let key = server.config_key.clone();
    let name = server.name.clone();
    row()
        .key(format!("server/{}", server.key()))
        .w_full()
        .items_center()
        .gap(12.0)
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(2.0)
                .child(rune::text(server.name.clone()).font(k.ty.body_medium).color(k.c.text_base).wrap_anywhere())
                .child(rune::text(format!("{} · {path}", server.host)).font(k.ty.small).color(k.c.text_muted).wrap_anywhere())
                .child(rune::text(server.detail.clone()).font(k.ty.mono).color(k.c.text_faint).truncate()),
        )
        .child(
            Button::new(t!("mcp.remove"))
                .variant(ButtonVariant::Danger)
                .disabled(busy)
                .on_press(move |s: &mut State, tx: &mut rune::Tx| {
                    s.start(Job::McpRemove { path: path.clone(), key: key.clone(), name: name.clone() }, tx)
                })
                .build(k),
        )
}

/// The add-server form: pick a host file, name the server and paste its JSON entry.
fn add_server(s: &State, k: &Kit) -> El {
    let mut hosts = row().key("mcp-hosts").gap(6.0).flex_wrap();
    for host in crate::mcp::HOSTS {
        let label = host.label.to_string();
        let selected = s.mcp_host == host.label;
        hosts = hosts.child(
            Button::new(host.label)
                .variant(if selected { ButtonVariant::Contrast } else { ButtonVariant::Ghost })
                .on_press(move |s: &mut State| s.mcp_host = label.clone())
                .build(k),
        );
    }
    col()
        .key("mcp-add")
        .w_full()
        .gap(10.0)
        .child(hosts)
        .child(text_row(k, "mcp-name", t!("mcp.serverName"), &s.mcp_name, false, |s: &mut State| &mut s.mcp_name))
        .child(json_editor(k, "mcp-json", t!("mcp.serverJson"), &s.mcp_json, |s| &mut s.mcp_json))
        .child(rune::text(t!("mcp.addHint")).font(k.ty.small).color(k.c.text_muted).wrap())
        .child(
            row().key("mcp-add-action").gap(8.0).child(
                Button::new(t!("mcp.addServer"))
                    .variant(ButtonVariant::Submit)
                    .disabled(s.busy())
                    .on_press(|s: &mut State, tx: &mut rune::Tx| {
                        let name = s.mcp_name.text.trim().to_string();
                        match serde_json::from_str::<serde_json::Value>(s.mcp_json.text.trim()) {
                            Ok(entry) if entry.is_object() && !name.is_empty() => {
                                s.start(Job::McpAdd { host: s.mcp_host.clone(), name, entry }, tx)
                            }
                            Ok(_) => s.toast(t!("mcp.invalidEntry"), true),
                            Err(e) => s.toast(t!("providers.invalidJson", error = e), true),
                        }
                    })
                    .build(k),
            ),
        )
}

/// The skill list, one row per skill.
fn skills(s: &State, k: &Kit) -> El {
    let list = match &s.skills {
        Load::Idle => return empty(k, t!("mcp.scanHint")),
        Load::Failed(e) => return error_line(k, &Some(e.clone())),
        Load::Ready(list) => list,
    };
    if list.is_empty() {
        return empty(k, t!("mcp.noSkills"));
    }
    let mut rows = col().key("skills").w_full().gap(8.0);
    for skill in list {
        rows = rows.child(skill_row(k, skill));
    }
    rows
}

fn skill_row(k: &Kit, skill: &Skill) -> El {
    row()
        .key(format!("skill/{}", skill.path.display()))
        .w_full()
        .items_center()
        .gap(12.0)
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(2.0)
                .child(rune::text(skill.name.clone()).font(k.ty.body_medium).color(k.c.text_base).wrap_anywhere())
                .child(rune::text(skill.path.display().to_string()).font(k.ty.mono).color(k.c.text_faint).truncate())
                .child(rune::text(skill.description.clone()).font(k.ty.small).color(k.c.text_muted).wrap()),
        )
        .child(Badge::new(t!("mcp.local")).variant(BadgeVariant::Neutral).build(k))
}
