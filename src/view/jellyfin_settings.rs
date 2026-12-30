use super::*;

pub(super) fn settings(out: &mut Scene, state: &State, assets: &Assets) {
    use crate::state::JellyfinAuthStage;
    let language = state.preferences.language;
    let s = state.scroll;
    let status = state.jellyfin_status();
    let connected = status == crate::state::JellyfinStatus::Connected;
    let info = Rect::new(SETTINGS_X, 164.8 - s, SETTINGS_WIDTH, 124.);
    out.glass(info, 24.);
    out.border(info, 24., 1., c(0xffffff, 0.10));
    out.icon(
        assets,
        "tv",
        Rect::new(SETTINGS_X + 24., info.y + 24., 40., 40.),
        c(0xffffff, 0.92),
    );
    out.text(
        language.t("jellyfin"),
        Rect::new(SETTINGS_X + 84., info.y + 16., 560., 38.),
        text(28., 600, -0.02),
        WHITE,
        false,
    );
    let status_key = match status {
        crate::state::JellyfinStatus::Connected => "connected",
        crate::state::JellyfinStatus::NotConnected => "jellyfinNotConnected",
        crate::state::JellyfinStatus::SessionExpired => "jellyfinSessionExpired",
    };
    out.text(
        language.t(status_key),
        Rect::new(info.x + info.w - 260., info.y + 21., 236., 28.),
        text(18.5, 550, 0.).right(),
        if connected {
            c(0xa6e8bd, 1.)
        } else {
            c(0xffffff, 0.74)
        },
        false,
    );
    if connected {
        let server = language.format(
            "jellyfinServerDetail",
            &[
                ("server", &state.jellyfin_server_name()),
                ("url", &state.jellyfin_server_url()),
            ],
        );
        let (server, server_style) =
            assets.fit_line(&server, text(17.5, 500, 0.), info.w - 240., 12.);
        out.text(
            server,
            Rect::new(SETTINGS_X + 84., info.y + 58., info.w - 240., 24.),
            server_style,
            c(0xffffff, 0.88),
            false,
        );
        let account = language.format(
            "jellyfinAccountLine",
            &[("account", &state.jellyfin_account_name())],
        );
        let (account, account_style) =
            assets.fit_line(&account, text(16.5, 450, 0.), info.w - 240., 12.);
        out.text(
            account,
            Rect::new(SETTINGS_X + 84., info.y + 86., info.w - 240., 22.),
            account_style,
            c(0xffffff, 0.70),
            false,
        );
    } else {
        let hint_key = if status == crate::state::JellyfinStatus::SessionExpired {
            "jellyfinSignInAgainHint"
        } else {
            "jellyfinConnectHint"
        };
        let hint = language.t(hint_key);
        let (hint, hint_style) = assets.fit_line(hint, text(16.5, 450, 0.), info.w - 240., 12.);
        out.text(
            hint,
            Rect::new(SETTINGS_X + 84., info.y + 62., info.w - 240., 44.),
            hint_style,
            c(0xffffff, 0.72),
            false,
        );
    }

    if connected {
        let apps = state.jellyfin_playback_apps();
        let app = state.jellyfin_playback_app();
        let playback_missing = state.jellyfin_playback_missing();
        let app_label = if playback_missing {
            language.t("jellyfinNotInstalled").to_owned()
        } else {
            app.map_or_else(
                || language.t("jellyfinNoCompatibleApp").to_owned(),
                |app| app.app_name.to_owned(),
            )
        };
        let handoff = if playback_missing && !apps.is_empty() {
            language.t("jellyfinChooseAnother").to_owned()
        } else {
            app.map_or_else(
                || language.t("jellyfinNoCompatibleApp").to_owned(),
                |app| {
                    language
                        .t(match app.handoff {
                            crate::discovery::playback::Handoff::Item => "jellyfinOpensItem",
                            crate::discovery::playback::Handoff::AppOnly => {
                                "jellyfinOpensAppOnlyNoHandoff"
                            }
                        })
                        .to_owned()
                },
            )
        };
        row(
            out,
            state,
            assets,
            Row {
                app: None,
                target: Target::JellyfinPlayback,
                rect: Rect::new(SETTINGS_X, 302.8 - s, SETTINGS_WIDTH, 90.7),
                title: language.t("jellyfinPlaybackApp"),
                icon: Some("tv"),
                value: Some(&app_label),
                description: Some(&handoff),
                selected: false,
                chevron: false,
            },
        );
        out.text(
            language.t("jellyfinHomeRows"),
            Rect::new(SETTINGS_X, 412.8 - s, SETTINGS_WIDTH, 32.),
            text(23., 600, -0.02),
            c(0xffffff, 0.88),
            false,
        );
        for (index, (kind, icon)) in [
            (
                crate::discovery::home::JellyfinHomeRow::ContinueWatching,
                "clock",
            ),
            (crate::discovery::home::JellyfinHomeRow::NextUp, "right"),
            (
                crate::discovery::home::JellyfinHomeRow::RecentlyAdded,
                "sparkles",
            ),
        ]
        .into_iter()
        .enumerate()
        {
            let enabled = kind.enabled(&state.preferences.jellyfin_home_rows);
            row(
                out,
                state,
                assets,
                Row {
                    app: None,
                    target: Target::JellyfinHomeRow(kind),
                    rect: Rect::new(
                        SETTINGS_X,
                        452.8 + index as f32 * 84. - s,
                        SETTINGS_WIDTH,
                        72.,
                    ),
                    title: language.t(kind.label_key()),
                    icon: Some(icon),
                    value: Some(language.t(if enabled { "stateOn" } else { "stateOff" })),
                    description: None,
                    selected: false,
                    chevron: false,
                },
            );
        }
        out.shape(
            Rect::new(SETTINGS_X + 24., 710.8 - s, SETTINGS_WIDTH - 48., 1.),
            0.,
            c(0xffffff, 0.14),
        );
        row(
            out,
            state,
            assets,
            Row {
                app: None,
                target: Target::JellyfinSignOut,
                rect: Rect::new(SETTINGS_X, 728.8 - s, SETTINGS_WIDTH, 72.),
                title: language.t("jellyfinSignOut"),
                icon: Some("left"),
                value: None,
                description: None,
                selected: false,
                chevron: false,
            },
        );
        row(
            out,
            state,
            assets,
            Row {
                app: None,
                target: Target::JellyfinChangeServer,
                rect: Rect::new(SETTINGS_X, 812.8 - s, SETTINGS_WIDTH, 72.),
                title: language.t("jellyfinChangeServer"),
                icon: Some("settings"),
                value: None,
                description: None,
                selected: false,
                chevron: true,
            },
        );
        return;
    }

    let mut y = 302.8;
    let draw_error = |out: &mut Scene, y: &mut f32| {
        if let Some(key) = state.jellyfin_error_key() {
            let value = language.t(key);
            let style = text(17., 500, 0.).leading(1.4);
            let lines = assets.lines(value, style, 1080.).max(1) as f32;
            out.icon(
                assets,
                "alert",
                Rect::new(SETTINGS_X, *y + 2., 20., 20.),
                c(0xffc9b8, 0.95),
            );
            out.text(
                value,
                Rect::new(SETTINGS_X + 32., *y, SETTINGS_WIDTH - 32., lines * 23.8),
                style,
                c(0xffc9b8, 0.95),
                false,
            );
            *y += lines * 23.8 + 18.;
        }
    };

    match state.jellyfin_stage {
        JellyfinAuthStage::Closed | JellyfinAuthStage::Server | JellyfinAuthStage::Validating => {
            let editing = state.text_input_active()
                && state.keyboard_field == crate::state::TextField::JellyfinServer;
            let display = if editing {
                state.editing_display()
            } else if state.jellyfin_server_input.trim().is_empty() {
                language.t("jellyfinServerAddressHint").to_owned()
            } else {
                state.jellyfin_server_input.clone()
            };
            row(
                out,
                state,
                assets,
                Row {
                    app: None,
                    target: Target::JellyfinServer,
                    rect: Rect::new(SETTINGS_X, y - s, SETTINGS_WIDTH, 90.7),
                    title: language.t("jellyfinServerAddress"),
                    icon: Some("link"),
                    value: None,
                    description: Some(&display),
                    selected: false,
                    chevron: false,
                },
            );
            y += 102.7;
            let connect_label = if status == crate::state::JellyfinStatus::SessionExpired {
                language.t("jellyfinSignInAgain")
            } else {
                language.t("jellyfinConnect")
            };
            let validating = language.t("jellyfinValidating");
            row(
                out,
                state,
                assets,
                Row {
                    app: None,
                    target: Target::JellyfinConnect,
                    rect: Rect::new(SETTINGS_X, y - s, SETTINGS_WIDTH, 72.),
                    title: connect_label,
                    icon: Some("link"),
                    value: (state.jellyfin_stage == JellyfinAuthStage::Validating)
                        .then_some(validating),
                    description: None,
                    selected: false,
                    chevron: true,
                },
            );
            y += 84.;
            row(
                out,
                state,
                assets,
                Row {
                    app: None,
                    target: Target::JellyfinUsePassword,
                    rect: Rect::new(SETTINGS_X, y - s, SETTINGS_WIDTH, 72.),
                    title: language.t("jellyfinUsePasswordInstead"),
                    icon: Some("type"),
                    value: None,
                    description: None,
                    selected: false,
                    chevron: true,
                },
            );
            y += 84.;
            draw_error(out, &mut y);
            let label_style = text(14.5, 600, 0.04);
            if state.jellyfin_discovering {
                out.text(
                    language.t("jellyfinSearchingNetwork"),
                    Rect::new(SETTINGS_X, y - s, SETTINGS_WIDTH, 26.),
                    label_style,
                    c(0xffffff, 0.68),
                    false,
                );
            } else {
                if state.jellyfin_discovery_failed {
                    out.text(
                        language.t("jellyfinDiscoveryFailed"),
                        Rect::new(SETTINGS_X, y - s, SETTINGS_WIDTH, 26.),
                        label_style,
                        c(0xffc9b8, 0.95),
                        false,
                    );
                    y += 38.;
                } else if state.jellyfin_discovered.is_empty() {
                    out.text(
                        language.t("jellyfinNoServersFound"),
                        Rect::new(SETTINGS_X, y - s, SETTINGS_WIDTH, 26.),
                        label_style,
                        c(0xffffff, 0.58),
                        false,
                    );
                    y += 38.;
                } else {
                    out.text(
                        language.t("jellyfinFoundServers"),
                        Rect::new(SETTINGS_X, y - s, SETTINGS_WIDTH, 26.),
                        label_style,
                        c(0xffffff, 0.68),
                        false,
                    );
                    y += 40.;
                    for (index, server) in state.jellyfin_discovered.iter().enumerate() {
                        row(
                            out,
                            state,
                            assets,
                            Row {
                                app: None,
                                target: Target::JellyfinDiscovered(index),
                                rect: Rect::new(SETTINGS_X, y - s, SETTINGS_WIDTH, 78.),
                                title: &server.server_name,
                                icon: Some("tv"),
                                value: None,
                                description: Some(&server.server_url),
                                selected: false,
                                chevron: true,
                            },
                        );
                        y += 90.;
                    }
                }
                row(
                    out,
                    state,
                    assets,
                    Row {
                        app: None,
                        target: Target::JellyfinRefreshServers,
                        rect: Rect::new(SETTINGS_X, y - s, SETTINGS_WIDTH, 68.),
                        title: language.t("jellyfinRefreshServers"),
                        icon: Some("refresh"),
                        value: None,
                        description: None,
                        selected: false,
                        chevron: true,
                    },
                );
            }
        }
        JellyfinAuthStage::QuickConnectStarting
        | JellyfinAuthStage::QuickConnect
        | JellyfinAuthStage::QuickConnectExpired => {
            let expired = state.jellyfin_stage == JellyfinAuthStage::QuickConnectExpired;
            let has_code = !state.jellyfin_quick_code.is_empty();
            let card_height = if has_code { 250. } else { 170. };
            let card = Rect::new(SETTINGS_X, y - s, SETTINGS_WIDTH, card_height);
            out.glass(card, 24.);
            out.border(card, 24., 1., c(0xffffff, 0.07));
            if has_code {
                out.text(
                    language.t("jellyfinQuickConnectCode"),
                    Rect::new(card.x + 36., card.y + 22., card.w - 72., 24.),
                    text(18.4, 500, -0.01),
                    c(0xffffff, 0.68),
                    false,
                );
                out.text(
                    &state.jellyfin_quick_code,
                    Rect::new(card.x + 36., card.y + 48., card.w - 72., 62.),
                    text(48., 650, 0.08),
                    WHITE,
                    false,
                );
                let server = language.format(
                    "jellyfinServerDetail",
                    &[
                        ("server", &state.jellyfin_auth_server_name()),
                        ("url", &state.jellyfin_auth_server_url()),
                    ],
                );
                let (server, server_style) =
                    assets.fit_line(&server, text(16., 450, 0.), card.w - 72., 11.);
                out.text(
                    server,
                    Rect::new(card.x + 36., card.y + 124., card.w - 72., 24.),
                    server_style,
                    c(0xffffff, 0.68),
                    false,
                );
                let (instruction, instruction_style) = assets.fit_line(
                    language.t("jellyfinQuickConnectInstructions"),
                    text(16., 450, 0.),
                    card.w - 72.,
                    11.,
                );
                out.text(
                    instruction,
                    Rect::new(card.x + 36., card.y + 156., card.w - 72., 28.),
                    instruction_style,
                    c(0xffffff, 0.68),
                    false,
                );
                out.text(
                    language.t("jellyfinQuickConnectWaiting"),
                    Rect::new(card.x + 36., card.y + 200., card.w - 72., 26.),
                    text(18.4, 500, 0.),
                    c(0x9fe0b5, 1.),
                    false,
                );
            } else {
                let message = language.t(if expired {
                    "jellyfinQuickConnectExpired"
                } else if state.jellyfin_error_key().is_some() {
                    "jellyfinQuickConnectTitle"
                } else {
                    "jellyfinQuickConnectStarting"
                });
                let (message, style) =
                    assets.fit_line(message, text(20.8, 550, -0.01), card.w - 72., 11.);
                out.text(
                    message,
                    Rect::new(card.x + 36., card.y + 62., card.w - 72., 34.),
                    style,
                    if state.jellyfin_error_key().is_some() {
                        WHITE
                    } else {
                        c(0xffffff, 0.78)
                    },
                    false,
                );
                if state.jellyfin_error_key().is_none() {
                    out.text(
                        language.t("jellyfinQuickConnectWaiting"),
                        Rect::new(card.x + 36., card.y + 108., card.w - 72., 26.),
                        text(17.4, 450, 0.),
                        c(0xffffff, 0.56),
                        false,
                    );
                }
            }
            y += card_height + 20.;
            draw_error(out, &mut y);
            if expired || state.jellyfin_error_key().is_some() {
                row(
                    out,
                    state,
                    assets,
                    Row {
                        app: None,
                        target: Target::JellyfinNewCode,
                        rect: Rect::new(SETTINGS_X, y - s, SETTINGS_WIDTH, 72.),
                        title: language.t(if expired {
                            "jellyfinNewCode"
                        } else {
                            "jellyfinRetry"
                        }),
                        icon: Some("refresh"),
                        value: None,
                        description: None,
                        selected: false,
                        chevron: true,
                    },
                );
                y += 84.;
            }
            row(
                out,
                state,
                assets,
                Row {
                    app: None,
                    target: Target::JellyfinUsePassword,
                    rect: Rect::new(SETTINGS_X, y - s, SETTINGS_WIDTH, 72.),
                    title: language.t("jellyfinUsePasswordInstead"),
                    icon: Some("type"),
                    value: None,
                    description: None,
                    selected: false,
                    chevron: true,
                },
            );
        }
        JellyfinAuthStage::Password | JellyfinAuthStage::PasswordPending => {
            let pending = state.jellyfin_stage == JellyfinAuthStage::PasswordPending;
            let editing_user = state.text_input_active()
                && state.keyboard_field == crate::state::TextField::JellyfinUsername;
            let user_display = if editing_user {
                state.editing_display()
            } else if state.jellyfin_username.trim().is_empty() {
                language.t("jellyfinUsernameHint").to_owned()
            } else {
                state.jellyfin_username.clone()
            };
            row(
                out,
                state,
                assets,
                Row {
                    app: None,
                    target: Target::JellyfinUsername,
                    rect: Rect::new(SETTINGS_X, y - s, SETTINGS_WIDTH, 90.7),
                    title: language.t("jellyfinUsername"),
                    icon: Some("type"),
                    value: None,
                    description: Some(&user_display),
                    selected: false,
                    chevron: false,
                },
            );
            y += 102.7;
            let editing_password = state.text_input_active()
                && state.keyboard_field == crate::state::TextField::JellyfinPassword;
            let password_display = if editing_password {
                state.editing_display()
            } else if state.jellyfin_password_mask().is_empty() {
                language.t("jellyfinPasswordHint").to_owned()
            } else {
                state.jellyfin_password_mask()
            };
            let signing_in = language.t("jellyfinSigningIn");
            row(
                out,
                state,
                assets,
                Row {
                    app: None,
                    target: Target::JellyfinPassword,
                    rect: Rect::new(SETTINGS_X, y - s, SETTINGS_WIDTH, 90.7),
                    title: language.t("jellyfinPassword"),
                    icon: Some("type"),
                    value: pending.then_some(signing_in),
                    description: Some(&password_display),
                    selected: false,
                    chevron: false,
                },
            );
            y += 102.7;
            row(
                out,
                state,
                assets,
                Row {
                    app: None,
                    target: Target::JellyfinSignIn,
                    rect: Rect::new(SETTINGS_X, y - s, SETTINGS_WIDTH, 72.),
                    title: language.t("jellyfinSignIn"),
                    icon: Some("link"),
                    value: None,
                    description: None,
                    selected: false,
                    chevron: true,
                },
            );
            y += 84.;
            draw_error(out, &mut y);
        }
    }
}

pub(super) fn confirmation(out: &mut Scene, state: &State, assets: &Assets) {
    let language = state.preferences.language;
    let sign_out = matches!(state.overlay, Some(Overlay::JellyfinSignOut));
    let title = if sign_out {
        language.t("jellyfinSignOutTitle")
    } else {
        language.t("jellyfinChangeServer")
    };
    let mut body = if sign_out {
        language.t("jellyfinSignOutBody").to_owned()
    } else {
        language.t("jellyfinChangeServerBody").to_owned()
    };
    let error = state.jellyfin_error_key();
    if let Some(key) = error {
        body.push_str("\n\n");
        body.push_str(language.t(key));
    } else if state.jellyfin_signout_pending() {
        body.push_str("\n\n");
        body.push_str(language.t("jellyfinSigningOut"));
    }
    let width = 760.;
    let body_style = text(20.8, 500, -0.02).leading(1.5);
    let body_height = assets.lines(&body, body_style, width - 72.).max(1) as f32 * 31.2;
    let height = 220. + body_height;
    let panel = Rect::new((1920. - width) / 2., (1080. - height) / 2., width, height);
    out.modal = Some(panel);
    out.shadow(panel, 28., 100., 24., 0.47);
    out.modal_surface(panel, 28.);
    out.border(panel, 28., 1., c(0xffffff, 0.12));
    out.text(
        title,
        Rect::new(panel.x + 36., panel.y + 32., width - 72., 44.),
        text(30., 600, -0.025),
        WHITE,
        false,
    );
    out.text(
        &body,
        Rect::new(panel.x + 36., panel.y + 92., width - 72., body_height),
        body_style,
        c(0xf5f5f5, 0.78),
        false,
    );
    for (index, (target, label, destructive)) in [
        (Target::CancelDelete, "cancel", false),
        (
            Target::ConfirmDelete,
            if error.is_some() {
                "jellyfinRetry"
            } else if sign_out {
                "jellyfinSignOut"
            } else {
                "jellyfinChangeServer"
            },
            sign_out,
        ),
    ]
    .into_iter()
    .enumerate()
    {
        let rect = Rect::new(
            panel.x + 28. + index as f32 * (width / 2. - 4.),
            panel.y + panel.h - 92.,
            width / 2. - 54.,
            64.,
        );
        let focused = state.focus == target;
        out.shape(
            rect,
            14.,
            if destructive {
                c(0xd63b35, if focused { 1. } else { 0.28 })
            } else if focused {
                c(0xe5ebf0, 1.)
            } else {
                c(0xffffff, 0.10)
            },
        );
        if focused && !destructive {
            out.border(rect, 14., 1.5, c(0xffffff, 0.72));
        }
        let label_style = text(20.8, 600, -0.02);
        let label_height = label_style.size * label_style.line_height;
        out.text(
            language.t(label),
            Rect::new(
                rect.x + 16.,
                rect.y + (rect.h - label_height) / 2.,
                rect.w - 32.,
                label_height,
            ),
            label_style,
            if focused && !destructive {
                c(0x242424, 1.)
            } else {
                WHITE
            },
            true,
        );
        out.control(target, rect, false);
    }
}

pub(super) fn http_consent(out: &mut Scene, state: &State, assets: &Assets) {
    let language = state.preferences.language;
    let width = 760.;
    let url = state.jellyfin_auth_server_url();
    let body_style = text(20.8, 500, -0.02).leading(1.5);
    // A 2048-char valid URL otherwise wraps into a modal taller than the TV.
    let (display_url, _) = assets.fit_line(&url, body_style, (width - 72.) * 0.46, body_style.size);
    let body = language.format("jellyfinHttpWarningBody", &[("url", &display_url)]);
    let body_lines = assets.lines(&body, body_style, width - 72.).clamp(1, 6);
    let body_height = body_lines as f32 * 31.2;
    let height = 220. + body_height;
    let panel = Rect::new((1920. - width) / 2., (1080. - height) / 2., width, height);
    out.modal = Some(panel);
    out.shadow(panel, 28., 100., 24., 0.47);
    out.modal_surface(panel, 28.);
    out.border(panel, 28., 1., c(0xffffff, 0.12));
    out.text(
        language.t("jellyfinHttpWarningTitle"),
        Rect::new(panel.x + 36., panel.y + 32., width - 72., 44.),
        text(30., 600, -0.025),
        WHITE,
        false,
    );
    out.text(
        &body,
        Rect::new(panel.x + 36., panel.y + 92., width - 72., body_height),
        body_style,
        c(0xf5f5f5, 0.78),
        false,
    );
    for (index, (target, label)) in [
        (Target::CancelDelete, language.t("cancel")),
        (Target::ConfirmDelete, language.t("jellyfinContinue")),
    ]
    .into_iter()
    .enumerate()
    {
        let rect = Rect::new(
            panel.x + 28. + index as f32 * (width / 2. - 4.),
            panel.y + panel.h - 92.,
            width / 2. - 54.,
            64.,
        );
        let focused = state.focus == target;
        out.shape(
            rect,
            14.,
            if focused {
                c(0xe5ebf0, 1.)
            } else {
                c(0xffffff, 0.10)
            },
        );
        if focused {
            out.border(rect, 14., 1.5, c(0xffffff, 0.72));
        }
        let label_style = text(20.8, 600, -0.02);
        let label_height = label_style.size * label_style.line_height;
        out.text(
            label,
            Rect::new(
                rect.x + 16.,
                rect.y + (rect.h - label_height) / 2.,
                rect.w - 32.,
                label_height,
            ),
            label_style,
            if focused { c(0x242424, 1.) } else { WHITE },
            true,
        );
        out.control(target, rect, false);
    }
}
