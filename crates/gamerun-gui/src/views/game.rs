use std::collections::HashMap;
use std::rc::Rc;

use adw::prelude::*;
use gamerun_core::config::{OptionKind, OverrideValue};
use gamerun_core::launchers::LauncherKind;
use gamerun_core::resolve::{
    ResolutionSource, ResolveRequest, ResolvedOption, RuntimeContext, resolve_command,
};
use gtk::glib;
use gtk4 as gtk;
use libadwaita as adw;

use crate::dialogs;
use crate::sidebar;
use crate::state::{ActiveView, AppController};
use crate::style::{
    WidePreferencesPage, build_clean_combo_row, build_env_map_expander, build_token_list_expander,
    choice_display_labels, esc, format_bytes, make_icon_label_button, make_pill,
};

pub fn build(ctrl: &Rc<AppController>, game_key: &str) -> gtk::Widget {
    let root = gtk::Box::new(gtk::Orientation::Vertical, 0);

    let (
        discovered,
        launcher,
        raw_id,
        display_name,
        game_cfg,
        override_count,
        resolved_map,
        preview_session,
        grouped,
        preset_ids,
        preset_labels,
        global_preset,
        heroic_banner_dismissed,
    ) = {
        let st = ctrl.state.borrow();
        let discovered = st.find_discovered_game(game_key).cloned();
        let launcher = discovered
            .as_ref()
            .map(|g| g.launcher)
            .unwrap_or_else(|| LauncherKind::from_game_key(game_key));
        let raw_id = discovered
            .as_ref()
            .map(|g| g.raw_id.clone())
            .unwrap_or_else(|| {
                game_key
                    .split_once(':')
                    .map(|(_, id)| id.to_string())
                    .unwrap_or_else(|| game_key.to_string())
            });
        let display_name = st
            .config
            .games
            .get(game_key)
            .and_then(|g| g.name.as_deref())
            .filter(|s| !s.trim().is_empty())
            .map(ToOwned::to_owned)
            .or_else(|| discovered.as_ref().map(|g| g.name.clone()))
            .unwrap_or_else(|| game_key.to_string());
        let game_cfg = st.config.games.get(game_key).cloned().unwrap_or_default();
        let override_count = st.game_override_count(game_key);

        let resolved = resolve_command(
            &st.config,
            &ResolveRequest {
                session_override: Some(st.preview_session.clone()),
                game_override: Some(game_key.to_string()),
                game_cmd: vec!["%command%".to_string()],
                ..Default::default()
            },
            &RuntimeContext::from_system_env(),
        );
        let resolved_map: HashMap<String, ResolvedOption> = resolved
            .resolved_options
            .into_iter()
            .map(|ro| (ro.option_id.clone(), ro))
            .collect();

        let global_preset = st.config.defaults.effective_preset().map(ToOwned::to_owned);
        let inherit_label = match &global_preset {
            Some(gp) => format!("None (Global: {gp})"),
            None => "None (Global)".to_string(),
        };
        let mut p_ids = vec![String::new()];
        let mut p_labels = vec![inherit_label];
        for (id, p) in &st.config.presets {
            p_ids.push(id.clone());
            p_labels.push(format!("{} ({id})", p.name));
        }

        (
            discovered,
            launcher,
            raw_id,
            display_name,
            game_cfg,
            override_count,
            resolved_map,
            st.preview_session.clone(),
            st.grouped_options(),
            p_ids,
            p_labels,
            global_preset,
            st.heroic_banner_dismissed,
        )
    };
    let _ = global_preset;

    // Dismissible Heroic banner
    if launcher == LauncherKind::Heroic && !heroic_banner_dismissed {
        let banner = adw::Banner::builder()
            .title("Heroic Tip: Set `gamerun` once under Settings -> Game Defaults -> Advanced -> Wrapper.")
            .button_label("Dismiss")
            .revealed(true)
            .build();
        let c = ctrl.clone();
        banner.connect_button_clicked(move |b| {
            c.state.borrow_mut().heroic_banner_dismissed = true;
            b.set_revealed(false);
        });
        root.append(&banner);
    }

    let page = WidePreferencesPage::new();

    // 1. Hero Header Card
    let hero_group = adw::PreferencesGroup::new();
    let hero_card = gtk::Box::new(gtk::Orientation::Horizontal, 16);
    hero_card.add_css_class("card");
    hero_card.add_css_class("gamerun-hero-card");

    // Cover art or graceful symbolic fallback
    let cover_widget: gtk::Widget = if let Some(art_path) = discovered
        .as_ref()
        .and_then(|d| d.cover_art_path.as_ref())
        .filter(|p| p.is_file())
    {
        let pic = gtk::Picture::for_filename(art_path);
        pic.set_size_request(184, 86);
        pic.set_can_shrink(true);
        pic.set_content_fit(gtk::ContentFit::Cover);
        pic.set_overflow(gtk::Overflow::Hidden);
        pic.add_css_class("gamerun-cover");
        pic.set_valign(gtk::Align::Center);
        pic.upcast()
    } else {
        let fallback = gtk::Box::new(gtk::Orientation::Vertical, 0);
        fallback.set_size_request(120, 86);
        fallback.set_halign(gtk::Align::Center);
        fallback.set_valign(gtk::Align::Center);
        fallback.add_css_class("gamerun-cover-fallback");
        let icon = gtk::Image::builder()
            .icon_name("applications-games-symbolic")
            .pixel_size(40)
            .vexpand(true)
            .hexpand(true)
            .build();
        fallback.append(&icon);
        fallback.upcast()
    };
    hero_card.append(&cover_widget);

    let info_col = gtk::Box::new(gtk::Orientation::Vertical, 6);
    info_col.set_hexpand(true);
    info_col.set_valign(gtk::Align::Center);

    let title_row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    let title_lbl = gtk::Label::builder()
        .label(&display_name)
        .xalign(0.0)
        .wrap(true)
        .css_classes(["title-2"])
        .build();
    let launcher_cls = match launcher {
        LauncherKind::Steam => "gamerun-pill-steam",
        LauncherKind::Heroic => "gamerun-pill-heroic",
        LauncherKind::Custom => "gamerun-pill-custom",
    };
    title_row.append(&title_lbl);
    title_row.append(&make_pill(launcher.display_name(), Some(launcher_cls)));
    info_col.append(&title_row);

    let mut meta_parts = vec![game_key.to_string()];
    if let Some(disc) = &discovered {
        if let Some(tag) = &disc.runner_tag {
            meta_parts.push(tag.clone());
        }
        if let Some(sz) = disc.size_on_disk {
            meta_parts.push(format_bytes(sz));
        }
    }
    let meta_lbl = gtk::Label::builder()
        .label(meta_parts.join(" · "))
        .xalign(0.0)
        .css_classes(["caption", "dim-label"])
        .build();
    info_col.append(&meta_lbl);

    if launcher == LauncherKind::Steam
        && let Some(disc) = &discovered
    {
        let lo_str = disc
            .existing_launch_options
            .as_deref()
            .filter(|s| !s.is_empty())
            .unwrap_or("(empty)");
        let lo_lbl = gtk::Label::builder()
            .label(format!("Steam LaunchOptions: {lo_str}"))
            .xalign(0.0)
            .ellipsize(gtk::pango::EllipsizeMode::End)
            .css_classes(if disc.has_gamerun_launch_option {
                vec!["caption", "success"]
            } else {
                vec!["caption", "dim-label"]
            })
            .build();
        info_col.append(&lo_lbl);
    }

    // Action buttons row
    let actions = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    actions.set_margin_top(4);

    let (copy_cmd, copy_label) = match launcher {
        LauncherKind::Steam => ("gamerun %command%".to_string(), "Copy Command"),
        LauncherKind::Heroic => ("gamerun".to_string(), "Copy `gamerun`"),
        LauncherKind::Custom => (format!("gamerun --game {game_key} --"), "Copy Command"),
    };
    let copy_btn = make_icon_label_button("edit-copy-symbolic", copy_label);
    copy_btn.set_tooltip_text(Some(&copy_cmd));
    {
        let c = ctrl.clone();
        let cmd = copy_cmd.clone();
        copy_btn.connect_clicked(move |_| {
            c.copy_to_clipboard(&cmd, "Copied launch command");
        });
    }
    actions.append(&copy_btn);

    if launcher == LauncherKind::Steam {
        let has_wrap = discovered
            .as_ref()
            .is_some_and(|d| d.has_gamerun_launch_option);
        let steam_btn = gtk::Button::builder()
            .label(if has_wrap {
                "Re-apply in Steam"
            } else {
                "Apply in Steam"
            })
            .tooltip_text("Patch Steam localconfig.vdf (requires Steam closed; creates backup)")
            .build();
        if !has_wrap {
            steam_btn.add_css_class("suggested-action");
        }
        let c = ctrl.clone();
        let app_id = raw_id.clone();
        steam_btn.connect_clicked(move |_| dialogs::apply_steam_single(&c, &app_id));
        actions.append(&steam_btn);
    }

    let reset_all_btn = gtk::Button::builder()
        .label("Reset Overrides")
        .sensitive(override_count > 0)
        .build();
    if override_count > 0 {
        reset_all_btn.add_css_class("destructive-action");
    }
    {
        let c = ctrl.clone();
        let gkey = game_key.to_string();
        reset_all_btn.connect_clicked(move |_| {
            {
                let mut st = c.state.borrow_mut();
                if launcher == LauncherKind::Custom {
                    if let Some(gc) = st.config.games.get_mut(&gkey) {
                        gc.preset = None;
                        gc.overrides.clear();
                        gc.custom_env.clear();
                        gc.custom_outer_wrappers.clear();
                        gc.custom_inner_wrappers.clear();
                        gc.custom_game_args.clear();
                    }
                } else {
                    st.config.games.remove(&gkey);
                }
            }
            c.mark_dirty();
            sidebar::rebuild_games_list(&c);
            let c2 = c.clone();
            glib::idle_add_local_once(move || c2.rebuild_current_view());
            c.toast("Cleared game overrides");
        });
    }
    actions.append(&reset_all_btn);

    if launcher == LauncherKind::Custom {
        let del_btn = gtk::Button::builder()
            .icon_name("user-trash-symbolic")
            .tooltip_text("Delete Custom Game")
            .css_classes(["destructive-action"])
            .build();
        let c = ctrl.clone();
        let gkey = game_key.to_string();
        del_btn.connect_clicked(move |_| {
            let alert = adw::AlertDialog::builder()
                .heading("Delete Custom Game?")
                .body(format!(
                    "Remove '{gkey}' and all its overrides from config.toml?"
                ))
                .default_response("cancel")
                .close_response("cancel")
                .build();
            alert.add_response("cancel", "Cancel");
            alert.add_response("delete", "Delete");
            alert.set_response_appearance("delete", adw::ResponseAppearance::Destructive);

            let c_in = c.clone();
            let g_in = gkey.clone();
            alert.connect_response(None, move |_, resp| {
                if resp == "delete" {
                    c_in.state.borrow_mut().config.games.remove(&g_in);
                    c_in.mark_dirty();
                    c_in.refresh_libraries(false);
                    c_in.navigate_to(ActiveView::GlobalDefaults);
                    c_in.toast(&format!("Deleted {g_in}"));
                }
            });
            alert.present(Some(&c.window));
        });
        actions.append(&del_btn);
    }

    info_col.append(&actions);
    hero_card.append(&info_col);
    hero_group.add(&hero_card);
    page.add(&hero_group);

    // 2. Active Preset & Custom Display Name
    let profile_group = adw::PreferencesGroup::builder().title("Profile").build();

    let cur_preset = game_cfg.effective_preset().unwrap_or("").to_string();
    let sel_p = preset_ids
        .iter()
        .position(|id| id == &cur_preset)
        .unwrap_or(0);
    let preset_row = build_clean_combo_row(
        "Active Preset",
        Some("Preset overrides apply above Global Defaults and below Game Overrides"),
        &preset_labels,
        sel_p as u32,
    );
    {
        let c = ctrl.clone();
        let gkey = game_key.to_string();
        let dname = display_name.clone();
        let ids = preset_ids.clone();
        preset_row.connect_selected_notify(move |combo| {
            let idx = combo.selected() as usize;
            if let Some(pid) = ids.get(idx) {
                let next = if pid.is_empty() {
                    None
                } else {
                    Some(pid.clone())
                };
                {
                    let mut st = c.state.borrow_mut();
                    let cur = st
                        .config
                        .games
                        .get(&gkey)
                        .and_then(|g| g.effective_preset())
                        .map(ToOwned::to_owned);
                    if cur == next {
                        return;
                    }
                    let entry = st.config.games.entry(gkey.clone()).or_default();
                    if entry.name.is_none() && launcher != LauncherKind::Custom {
                        entry.name = Some(dname.clone());
                    }
                    entry.preset = next;
                    prune_if_empty(&mut st.config, &gkey, launcher);
                }
                c.mark_dirty();
                sidebar::rebuild_games_list(&c);
                let c2 = c.clone();
                glib::idle_add_local_once(move || c2.rebuild_current_view());
            }
        });
    }
    profile_group.add(&preset_row);

    if launcher == LauncherKind::Custom {
        let name_row = adw::EntryRow::builder()
            .title("Display Name")
            .text(&display_name)
            .build();
        let c = ctrl.clone();
        let gkey = game_key.to_string();
        name_row.connect_changed(move |entry| {
            let t = entry.text().trim().to_string();
            {
                let mut st = c.state.borrow_mut();
                let entry_cfg = st.config.games.entry(gkey.clone()).or_default();
                entry_cfg.name = if t.is_empty() { None } else { Some(t.clone()) };
            }
            c.mark_dirty();
            sidebar::rebuild_games_list(&c);
        });
        profile_group.add(&name_row);
    }

    page.add(&profile_group);

    // 3. Dynamic Options grouped by `group`
    if grouped.is_empty() {
        let empty_group = adw::PreferencesGroup::builder()
            .title("Options")
            .description("No options defined in config.toml yet. Add options under Manage Options.")
            .build();
        page.add(&empty_group);
    } else {
        for (group_name, opts) in grouped {
            let group = adw::PreferencesGroup::builder()
                .title(esc(&group_name))
                .build();

            for (_, opt) in opts {
                let Some(ro) = resolved_map.get(&opt.id) else {
                    continue;
                };
                let is_overridden = game_cfg.overrides.contains_key(&opt.id);

                let (prov_text, prov_class) = match &ro.pre_session_source {
                    ResolutionSource::Global => ("Global".to_string(), None),
                    ResolutionSource::Preset(pid) => {
                        (format!("Preset: {pid}"), Some("gamerun-pill-accent"))
                    }
                    ResolutionSource::GameOverride => {
                        ("Override".to_string(), Some("gamerun-pill-success"))
                    }
                    other => (other.display_label(), Some("gamerun-pill-accent")),
                };

                let mut sub_parts: Vec<String> = Vec::new();
                if let Some(desc) = opt.description.as_deref().filter(|s| !s.trim().is_empty()) {
                    sub_parts.push(desc.to_string());
                }
                if !ro.active_in_session {
                    sub_parts.push(format!("Inactive in {preview_session}"));
                }
                if matches!(
                    ro.source,
                    ResolutionSource::SessionForce(_) | ResolutionSource::SessionRemap { .. }
                ) {
                    sub_parts.push(ro.source.display_label());
                }
                let subtitle = sub_parts.join(" · ");

                let reset_btn = gtk::Button::builder()
                    .icon_name("edit-undo-symbolic")
                    .tooltip_text("Reset override to inherited value")
                    .valign(gtk::Align::Center)
                    .css_classes(["flat"])
                    .visible(is_overridden)
                    .sensitive(is_overridden)
                    .build();
                {
                    let c = ctrl.clone();
                    let gkey = game_key.to_string();
                    let opt_id = opt.id.clone();
                    reset_btn.connect_clicked(move |_| {
                        {
                            let mut st = c.state.borrow_mut();
                            if let Some(gc) = st.config.games.get_mut(&gkey) {
                                gc.overrides.remove(&opt_id);
                            }
                            prune_if_empty(&mut st.config, &gkey, launcher);
                        }
                        c.mark_dirty();
                        sidebar::rebuild_games_list(&c);
                        let c2 = c.clone();
                        glib::idle_add_local_once(move || c2.rebuild_current_view());
                    });
                }

                let prov_pill = make_pill(&prov_text, prov_class);

                match opt.kind {
                    OptionKind::Toggle => {
                        let row = adw::SwitchRow::builder()
                            .title(esc(&opt.name))
                            .title_lines(2)
                            .subtitle_lines(2)
                            .active(ro.pre_session_value.as_bool().unwrap_or(false))
                            .build();
                        if !subtitle.is_empty() {
                            row.set_subtitle(&esc(&subtitle));
                        }
                        row.add_suffix(&prov_pill);
                        row.add_suffix(&reset_btn);

                        let c = ctrl.clone();
                        let gkey = game_key.to_string();
                        let dname = display_name.clone();
                        let opt_id = opt.id.clone();
                        row.connect_active_notify(move |sw| {
                            let val = OverrideValue::Bool(sw.is_active());
                            {
                                let mut st = c.state.borrow_mut();
                                let entry = st.config.games.entry(gkey.clone()).or_default();
                                if entry.name.is_none() && launcher != LauncherKind::Custom {
                                    entry.name = Some(dname.clone());
                                }
                                entry.overrides.insert(opt_id.clone(), val);
                            }
                            c.mark_dirty();
                            sidebar::rebuild_games_list(&c);
                            let c2 = c.clone();
                            glib::idle_add_local_once(move || c2.rebuild_current_view());
                        });
                        group.add(&row);
                    }
                    OptionKind::Choice => {
                        let choice_ids: Vec<String> =
                            opt.choices.iter().map(|c| c.id.clone()).collect();
                        let choice_labels = choice_display_labels(&opt.choices);
                        let cur = ro.pre_session_value.as_choice().unwrap_or("");
                        let sel = choice_ids.iter().position(|id| id == cur).unwrap_or(0);
                        let row = build_clean_combo_row(
                            &opt.name,
                            Some(&subtitle),
                            &choice_labels,
                            sel as u32,
                        );
                        row.add_suffix(&prov_pill);
                        row.add_suffix(&reset_btn);

                        let c = ctrl.clone();
                        let gkey = game_key.to_string();
                        let dname = display_name.clone();
                        let opt_id = opt.id.clone();
                        row.connect_selected_notify(move |combo| {
                            let idx = combo.selected() as usize;
                            if let Some(cid) = choice_ids.get(idx) {
                                let val = OverrideValue::Choice(cid.clone());
                                {
                                    let mut st = c.state.borrow_mut();
                                    let entry = st.config.games.entry(gkey.clone()).or_default();
                                    if entry.name.is_none() && launcher != LauncherKind::Custom {
                                        entry.name = Some(dname.clone());
                                    }
                                    entry.overrides.insert(opt_id.clone(), val);
                                }
                                c.mark_dirty();
                                sidebar::rebuild_games_list(&c);
                                let c2 = c.clone();
                                glib::idle_add_local_once(move || c2.rebuild_current_view());
                            }
                        });
                        group.add(&row);
                    }
                }
            }

            page.add(&group);
        }
    }

    // 4. Custom Additions (env + outer/inner wrappers + game args)
    let custom_group = adw::PreferencesGroup::builder()
        .title("Custom Additions")
        .description("Per-game environment variables, wrappers, and extra game arguments.")
        .build();

    {
        let c1 = ctrl.clone();
        let c2 = ctrl.clone();
        let gkey = game_key.to_string();
        let dname = display_name.clone();
        custom_group.add(&build_env_map_expander(
            "Custom Environment Variables",
            "Merged after base, option, and preset env",
            &game_cfg.custom_env,
            Rc::new(move |new_map| {
                {
                    let mut st = c1.state.borrow_mut();
                    let entry = st.config.games.entry(gkey.clone()).or_default();
                    if entry.name.is_none() && launcher != LauncherKind::Custom {
                        entry.name = Some(dname.clone());
                    }
                    entry.custom_env = new_map;
                    prune_if_empty(&mut st.config, &gkey, launcher);
                }
                c1.mark_dirty();
                sidebar::rebuild_games_list(&c1);
            }),
            Rc::new(move || c2.rebuild_current_view()),
        ));
    }

    {
        let c1 = ctrl.clone();
        let c2 = ctrl.clone();
        let gkey = game_key.to_string();
        let dname = display_name.clone();
        custom_group.add(&build_token_list_expander(
            "Custom Outer Wrappers",
            "Slot 1: runs before /usr/bin/env boundary",
            "wrapper-bin",
            &game_cfg.custom_outer_wrappers,
            Rc::new(move |tokens| {
                {
                    let mut st = c1.state.borrow_mut();
                    let entry = st.config.games.entry(gkey.clone()).or_default();
                    if entry.name.is_none() && launcher != LauncherKind::Custom {
                        entry.name = Some(dname.clone());
                    }
                    entry.custom_outer_wrappers = tokens;
                    prune_if_empty(&mut st.config, &gkey, launcher);
                }
                c1.mark_dirty();
                sidebar::rebuild_games_list(&c1);
            }),
            Rc::new(move || c2.rebuild_current_view()),
        ));
    }

    {
        let c1 = ctrl.clone();
        let c2 = ctrl.clone();
        let gkey = game_key.to_string();
        let dname = display_name.clone();
        custom_group.add(&build_token_list_expander(
            "Custom Inner Wrappers",
            "Slot 4: runs after /usr/bin/env, before game executable",
            "inner-wrapper",
            &game_cfg.custom_inner_wrappers,
            Rc::new(move |tokens| {
                {
                    let mut st = c1.state.borrow_mut();
                    let entry = st.config.games.entry(gkey.clone()).or_default();
                    if entry.name.is_none() && launcher != LauncherKind::Custom {
                        entry.name = Some(dname.clone());
                    }
                    entry.custom_inner_wrappers = tokens;
                    prune_if_empty(&mut st.config, &gkey, launcher);
                }
                c1.mark_dirty();
                sidebar::rebuild_games_list(&c1);
            }),
            Rc::new(move || c2.rebuild_current_view()),
        ));
    }

    {
        let c1 = ctrl.clone();
        let c2 = ctrl.clone();
        let gkey = game_key.to_string();
        let dname = display_name.clone();
        custom_group.add(&build_token_list_expander(
            "Custom Game Arguments",
            "Slot 5: appended after the game executable ({home}, {monitor_hz})",
            "--fullscreen",
            &game_cfg.custom_game_args,
            Rc::new(move |tokens| {
                {
                    let mut st = c1.state.borrow_mut();
                    let entry = st.config.games.entry(gkey.clone()).or_default();
                    if entry.name.is_none() && launcher != LauncherKind::Custom {
                        entry.name = Some(dname.clone());
                    }
                    entry.custom_game_args = tokens;
                    prune_if_empty(&mut st.config, &gkey, launcher);
                }
                c1.mark_dirty();
                sidebar::rebuild_games_list(&c1);
            }),
            Rc::new(move || c2.rebuild_current_view()),
        ));
    }

    page.add(&custom_group);
    root.append(&page.upcast());
    root.upcast()
}

fn prune_if_empty(config: &mut gamerun_core::Config, game_key: &str, launcher: LauncherKind) {
    if launcher != LauncherKind::Custom
        && let Some(gc) = config.games.get(game_key)
        && gc.override_count() == 0
    {
        config.games.remove(game_key);
    }
}
