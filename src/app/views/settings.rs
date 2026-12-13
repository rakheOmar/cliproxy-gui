//! Settings: the management endpoint, the saved profiles, the local server binary and the language.

use rune::{El, col, row, text};
use rune_kit::{Badge, BadgeVariant, Button, ButtonVariant, Kit};

use super::{Section, field, hint, page_title, text_row};
use crate::app::{Connection, Load, State};
use crate::i18n::I18N;
use crate::jobs::Job;
use crate::t;

pub fn settings(s: &State, k: &Kit) -> El {
    let mut body = col()
        .key("settings")
        .gap(20.0)
        .child(page_title(k, t!("settings.title"), t!("settings.subtitle")));

    body = body.child(
        Section::new(t!("settings.management"))
            .child(
                col()
                    .key("management")
                    .w_full()
                    .gap(12.0)
                    .child(text_row(k, "url", t!("settings.url"), &s.url_edit, false, |s| &mut s.url_edit))
                    .child(text_row(k, "key", t!("settings.key"), &s.key_edit, true, |s| &mut s.key_edit))
                    .child(hint(k, t!("settings.managementHint", url = s.settings.local_base())))
                    .child(
                        row()
                            .key("management-actions")
                            .gap(8.0)
                            .child(
                                Button::new(t!("settings.saveConnect"))
                                    .variant(ButtonVariant::Submit)
                                    .disabled(s.busy())
                                    .on_press(|s: &mut State, tx: &mut rune::Tx| {
                                        if s.save_profile() { s.start(Job::Ping, tx); }
                                    })
                                    .build(k),
                            )
                            .child(
                                Button::new(t!("settings.saveOnly"))
                                    .variant(ButtonVariant::Neutral)
                                    .on_press(|s: &mut State, _: &mut rune::Tx| {
                                        s.save_profile();
                                    })
                                    .build(k),
                            ),
                    ),
            )
            .build(k),
    );

    body = body.child(language(k));
    body = body.child(appearance(s, k));

    let profile = s.settings.active_profile().map(|p| p.name.clone()).unwrap_or_else(|| t!("overview.notSet").into());
    body = body.child(
        Section::new(t!("settings.profile"))
            .child(
                col()
                    .key("profile")
                    .w_full()
                    .gap(12.0)
                    .child(field(k, t!("settings.active"), profile))
                    .child(text_row(k, "profile-name", t!("settings.saveAs"), &s.profile_name, false, |s| &mut s.profile_name))
                    .child(hint(k, t!("settings.profileHint"))),
            )
            .build(k),
    );

    body = body.child(
        Section::new(t!("settings.savedProfiles"))
            .child(saved_profiles(s, k))
            .build(k),
    );

    body = body.child(
        Section::new(t!("settings.localServer"))
            .child(
                col()
                    .key("local-server")
                    .w_full()
                    .gap(12.0)
                    .child(text_row(k, "binary", t!("settings.binary"), &s.binary_edit, false, |s| &mut s.binary_edit))
                    .child(
                        row()
                            .key("locate")
                            .gap(8.0)
                            .child(
                                Button::new(t!("settings.locate"))
                                    .variant(ButtonVariant::Outline)
                                    .on_press(|s: &mut State, _: &mut rune::Tx| {
                                        match crate::server::locate() {
                                            Some(path) => {
                                                s.binary_edit.replace_text(path.to_string_lossy().into_owned());
                                            }
                                            None => s.toast(t!("settings.notFound"), true),
                                        }
                                    })
                                    .build(k),
                            )
                            .child(
                                Button::new(t!("settings.savePath"))
                                    .variant(ButtonVariant::Neutral)
                                    .on_press(|s: &mut State, _: &mut rune::Tx| {
                                        let mut settings = s.settings.clone();
                                        settings.binary = Some(s.binary_edit.text.trim().to_string()).filter(|p| !p.is_empty());
                                        if s.persist(settings) { s.toast(t!("settings.pathSaved"), false); }
                                    })
                                    .build(k),
                            ),
                    )
                    .child(text_row(k, "port", t!("settings.port"), &s.port_edit, false, |s| &mut s.port_edit))
                    .child(hint(k, t!("wizard.serverHint"))),
            )
            .build(k),
    );

    if let Connection::Failed(message) = &s.connection {
        body = body.child(Section::new(t!("settings.lastError")).child(hint(k, message.clone())).build(k));
    }

    body = body.child(update_card(s, k));

    body
}

/// Every saved profile with its active marker and switch/delete actions.
fn saved_profiles(s: &State, k: &Kit) -> El {
    let mut list = col().key("saved-profiles").w_full().gap(6.0);
    if s.settings.profiles.is_empty() {
        return list.child(hint(k, t!("settings.noProfiles")));
    }
    for profile in &s.settings.profiles {
        let name = profile.name.clone();
        let key = format!("profile/{name}");
        let active = s.settings.active.as_deref() == Some(name.as_str());
        let switch_name = name.clone();
        let delete_name = name.clone();
        let mut actions = row().key("actions").gap(6.0).center_y();
        if active {
            actions = actions.child(Badge::new(t!("settings.activeBadge")).variant(BadgeVariant::Success).build(k));
        } else {
            actions = actions.child(
                Button::new(t!("settings.switch"))
                    .variant(ButtonVariant::Outline)
                    .disabled(s.busy())
                    .on_press(move |s: &mut State, _: &mut rune::Tx| s.activate_profile(&switch_name))
                    .build(k),
            );
        }
        list = list.child(
            row()
                .key(key)
                .w_full()
                .gap(12.0)
                .center_y()
                .child(col().grow(1.0).min_w(0.0).gap(2.0)
                    .child(text(name).font(k.ty.ui).color(k.c.text_base).wrap_anywhere())
                    .child(text(profile.base.clone()).font(k.ty.ui_compact).color(k.c.text_muted).wrap_anywhere().selectable(true)))
                .child(actions)
                .child(
                    Button::new(t!("settings.delete"))
                        .variant(ButtonVariant::Danger)
                        .disabled(s.busy())
                        .on_press(move |s: &mut State, _: &mut rune::Tx| s.remove_profile(&delete_name))
                        .build(k),
                ),
        );
    }
    list
}

/// The language picker: one button per catalog locale, the current one filled.
fn language(k: &Kit) -> El {
    let mut row_el = row().key("language").gap(8.0).flex_wrap();
    for (index, locale) in I18N.locales().iter().enumerate() {
        let current = I18N.locale_untracked() == index;
        let id = locale.id().to_string();
        row_el = row_el.child(
            Button::new(locale.label())
                .variant(if current { ButtonVariant::Submit } else { ButtonVariant::Outline })
                .on_press(move |s: &mut State, _: &mut rune::Tx| {
                    if let Some(index) = I18N.find_locale(&id) {
                        let mut settings = s.settings.clone();
                        settings.locale = Some(id.clone());
                        if s.persist(settings) {
                            I18N.set_locale(index);
                            if let Some(tray) = &s.tray { tray.set_menu(crate::app::tray::menu()); }
                        }
                    }
                })
                .build(k),
        );
    }
    Section::new(t!("settings.language"))
        .child(col().w_full().gap(8.0).child(row_el).child(hint(k, t!("settings.languageHint"))))
        .build(k)
}

/// The appearance picker: follow the system, or force light or dark.
fn appearance(s: &State, k: &Kit) -> El {
    let choices = [
        ("system", t!("settings.system"), None),
        ("light", t!("settings.light"), Some(rune::ColorScheme::Light)),
        ("dark", t!("settings.dark"), Some(rune::ColorScheme::Dark)),
    ];
    let mut row_el = row().key("appearance").gap(8.0).flex_wrap();
    for (id, label, scheme) in choices {
        let current = match scheme {
            Some(scheme) => s.settings.appearance.is_some() && s.settings.color_scheme() == scheme,
            None => s.settings.appearance.is_none(),
        };
        row_el = row_el.child(
            Button::new(label)
                .variant(if current { ButtonVariant::Submit } else { ButtonVariant::Outline })
                .on_press(move |s: &mut State, tx: &mut rune::Tx| {
                    let mut settings = s.settings.clone();
                    settings.appearance = if id == "system" { None } else { Some(id.to_string()) };
                    if s.persist(settings) { tx.set_color_scheme(s.settings.color_scheme()); }
                })
                .build(k),
        );
    }
    Section::new(t!("settings.appearance"))
        .child(col().w_full().gap(8.0).child(row_el).child(hint(k, t!("settings.appearanceHint"))))
        .build(k)
}

/// The latest CLIProxyAPI release the server reports, with a check-again button, and
/// this app's own update status with a one-click download of a newer build.
fn update_card(s: &State, k: &Kit) -> El {
    let mut content = col()
        .key("update")
        .w_full()
        .gap(12.0)
        .child(match &s.app_latest {
            Load::Ready(latest) => field(k, t!("settings.latestVersion"), latest.clone()),
            Load::Failed(message) => hint(k, t!("settings.versionCheckFailed", error = message.clone())),
            Load::Idle => hint(k, t!("settings.versionCheckIdle")),
        });
    content = content.child(
        Button::new(t!("settings.checkAgain"))
            .variant(ButtonVariant::Outline)
            .disabled(s.busy())
            .on_press(|s: &mut State, tx: &mut rune::Tx| s.start(Job::AppVersion, tx))
            .build(k),
    );
    content = content.child(app_update_rows(s, k));
    Section::new(t!("settings.updateCheck")).child(content).build(k)
}

/// This app's own version, the latest release, and a download action when newer.
fn app_update_rows(s: &State, k: &Kit) -> El {
    let mut rows = col()
        .key("app-update")
        .w_full()
        .gap(8.0)
        .child(field(k, t!("update.current"), crate::update::current().to_string()));
    let download = |label: String, job: Job| {
        Button::new(label)
            .variant(ButtonVariant::Outline)
            .disabled(s.busy())
            .on_press(move |s: &mut State, tx: &mut rune::Tx| s.start(job.clone(), tx))
            .build(k)
    };
    rows = rows.child(match &s.update_release {
        Load::Ready(release) => {
            let mut block = col()
                .key("app-update-release")
                .gap(8.0)
                .child(field(k, t!("update.latest"), release.tag.clone()));
            if !release.notes.is_empty() {
                block = block.child(hint(k, release.notes.clone()));
            }
            if release.is_newer() {
                block = match &s.update_download {
                    Load::Ready(path) => block.child(hint(k, t!("update.ready", path = path.clone()))),
                    Load::Failed(message) => block
                        .child(hint(k, t!("update.downloadFailed", error = message.clone())))
                        .child(download(t!("update.download").to_string(), Job::UpdateDownload(release.url.clone()))),
                    Load::Idle if release.url.is_empty() => block.child(hint(k, t!("settings.noReleaseAsset"))),
                    Load::Idle => block.child(download(t!("update.download").to_string(), Job::UpdateDownload(release.url.clone()))),
                };
            }
            block
        }
        Load::Failed(message) => hint(k, t!("update.checkFailed", error = message.clone())),
        Load::Idle => hint(k, t!("update.idle")),
    });
    rows = rows.child(
        Button::new(t!("update.check"))
            .variant(ButtonVariant::Outline)
            .disabled(s.busy())
            .on_press(|s: &mut State, tx: &mut rune::Tx| s.start(Job::UpdateCheck, tx))
            .build(k),
    );
    rows
}
