use std::rc::Rc;

use adw::prelude::*;
use gamerun_core::config::{OptionKind, OverrideValue};
use gtk::glib;
use gtk4 as gtk;
use libadwaita as adw;

use crate::state::{ActiveView, AppController};
use crate::style::{
    WidePreferencesPage, build_clean_combo_row, build_env_map_group, choice_display_labels, esc,
    make_pill,
};

pub fn build(ctrl: &Rc<AppController>) -> gtk::Widget {
    let page = WidePreferencesPage::new();

    // 1. Global Preset & Launcher Paths
    let (
        preset_ids,
        preset_labels,
        cur_preset,
        steam_override,
        heroic_override,
        steam_det,
        heroic_det,
        grouped,
        base_env,
    ) = {
        let st = ctrl.state.borrow();
        let mut p_ids = vec![String::new()];
        let mut p_labels = vec!["None".to_string()];
        for (id, p) in &st.config.presets {
            p_ids.push(id.clone());
            p_labels.push(format!("{} ({id})", p.name));
        }
        let cur_p = st
            .config
            .defaults
            .effective_preset()
            .unwrap_or("")
            .to_string();
        let steam_det = st
            .discovery
            .steam_root
            .as_ref()
            .map(|p| p.display().to_string())
            .unwrap_or_else(|| "Not detected".into());
        let heroic_det = st
            .discovery
            .heroic_config_dir
            .as_ref()
            .map(|p| p.display().to_string())
            .unwrap_or_else(|| "Not detected".into());
        (
            p_ids,
            p_labels,
            cur_p,
            st.config.paths.steam_root.clone().unwrap_or_default(),
            st.config.paths.heroic_config.clone().unwrap_or_default(),
            steam_det,
            heroic_det,
            st.grouped_options(),
            st.config.defaults.base_env.clone(),
        )
    };

    let general_group = adw::PreferencesGroup::builder()
        .title("General")
        .description("Default preset and optional launcher path overrides.")
        .build();

    let cur_idx = preset_ids
        .iter()
        .position(|id| id == &cur_preset)
        .unwrap_or(0);
    let preset_row = build_clean_combo_row(
        "Global Default Preset",
        Some("Applied to all games unless overridden per-game or via --preset"),
        &preset_labels,
        cur_idx as u32,
    );
    {
        let c = ctrl.clone();
        let ids = preset_ids.clone();
        preset_row.connect_selected_notify(move |row| {
            let idx = row.selected() as usize;
            if let Some(pid) = ids.get(idx) {
                let next = if pid.is_empty() {
                    None
                } else {
                    Some(pid.clone())
                };
                {
                    let mut st = c.state.borrow_mut();
                    if st.config.defaults.preset == next {
                        return;
                    }
                    st.config.defaults.preset = next;
                }
                c.mark_dirty();
            }
        });
    }
    general_group.add(&preset_row);

    // Launcher path overrides expander
    let paths_sub = format!("Steam: {steam_det}  ·  Heroic: {heroic_det}");
    let paths_exp = adw::ExpanderRow::builder()
        .title("Launcher Paths")
        .subtitle(esc(&paths_sub))
        .expanded(!steam_override.is_empty() || !heroic_override.is_empty())
        .build();

    let steam_row = adw::EntryRow::builder()
        .title("Steam Root Override")
        .text(&steam_override)
        .build();
    {
        let c = ctrl.clone();
        steam_row.connect_changed(move |entry| {
            let t = entry.text().trim().to_string();
            c.state.borrow_mut().config.paths.steam_root =
                if t.is_empty() { None } else { Some(t) };
            c.mark_dirty();
        });
    }
    let heroic_row = adw::EntryRow::builder()
        .title("Heroic Config Override")
        .text(&heroic_override)
        .build();
    {
        let c = ctrl.clone();
        heroic_row.connect_changed(move |entry| {
            let t = entry.text().trim().to_string();
            c.state.borrow_mut().config.paths.heroic_config =
                if t.is_empty() { None } else { Some(t) };
            c.mark_dirty();
        });
    }
    paths_exp.add_row(&steam_row);
    paths_exp.add_row(&heroic_row);
    general_group.add(&paths_exp);

    page.add(&general_group);

    // 2. Dynamic Options grouped by `group`
    if grouped.is_empty() {
        let empty_group = adw::PreferencesGroup::builder()
            .title("Options")
            .description("ProtonLaunchOptions has zero hard-coded options. Define toggles, choices, wrappers, and environment flags in Manage Options.")
            .build();
        let row = adw::ActionRow::builder()
            .title("No options configured yet")
            .subtitle("Open Manage Options to create your first option.")
            .activatable(true)
            .build();
        let go_btn = gtk::Button::builder()
            .label("Manage Options")
            .valign(gtk::Align::Center)
            .css_classes(["suggested-action"])
            .build();
        let c = ctrl.clone();
        go_btn.connect_clicked(move |_| c.navigate_to(ActiveView::ManageOptions));
        row.add_suffix(&go_btn);
        let c2 = ctrl.clone();
        row.connect_activated(move |_| c2.navigate_to(ActiveView::ManageOptions));
        empty_group.add(&row);
        page.add(&empty_group);
    } else {
        for (group_name, opts) in grouped {
            let group = adw::PreferencesGroup::builder()
                .title(esc(&group_name))
                .build();

            for (_, opt) in opts {
                let mut sub_parts: Vec<String> = Vec::new();
                if let Some(desc) = opt.description.as_deref().filter(|s| !s.trim().is_empty()) {
                    sub_parts.push(desc.to_string());
                }
                if !opt.when_session.is_empty() {
                    sub_parts.push(format!("Sessions: {}", opt.when_session.join(", ")));
                }
                let subtitle = sub_parts.join(" · ");

                match opt.kind {
                    OptionKind::Toggle => {
                        let row = adw::SwitchRow::builder()
                            .title(esc(&opt.name))
                            .title_lines(2)
                            .subtitle_lines(2)
                            .active(opt.global_default.as_bool().unwrap_or(false))
                            .build();
                        if !subtitle.is_empty() {
                            row.set_subtitle(&esc(&subtitle));
                        }
                        if let Some(slot) = opt.slot.filter(|s| *s != gamerun_core::Slot::Env) {
                            row.add_suffix(&make_pill(slot.label(), None));
                        }
                        let c = ctrl.clone();
                        let opt_id = opt.id.clone();
                        row.connect_active_notify(move |sw| {
                            let val = OverrideValue::Bool(sw.is_active());
                            {
                                let mut st = c.state.borrow_mut();
                                if let Some(o) = st.config.find_option_mut(&opt_id) {
                                    if o.global_default == val {
                                        return;
                                    }
                                    o.global_default = val;
                                }
                            }
                            c.mark_dirty();
                        });
                        group.add(&row);
                    }
                    OptionKind::Choice => {
                        let choice_ids: Vec<String> =
                            opt.choices.iter().map(|c| c.id.clone()).collect();
                        let choice_labels = choice_display_labels(&opt.choices);
                        let cur_choice = opt.global_default.as_choice().unwrap_or("");
                        let sel = choice_ids
                            .iter()
                            .position(|id| id == cur_choice)
                            .unwrap_or(0);
                        let row = build_clean_combo_row(
                            &opt.name,
                            Some(&subtitle),
                            &choice_labels,
                            sel as u32,
                        );

                        let c = ctrl.clone();
                        let opt_id = opt.id.clone();
                        row.connect_selected_notify(move |combo| {
                            let idx = combo.selected() as usize;
                            if let Some(cid) = choice_ids.get(idx) {
                                let val = OverrideValue::Choice(cid.clone());
                                {
                                    let mut st = c.state.borrow_mut();
                                    if let Some(o) = st.config.find_option_mut(&opt_id) {
                                        if o.global_default == val {
                                            return;
                                        }
                                        o.global_default = val;
                                    }
                                }
                                c.mark_dirty();
                            }
                        });
                        group.add(&row);
                    }
                }
            }

            page.add(&group);
        }
    }

    // 3. Base Environment Variables ([defaults.base_env])
    let c_change = ctrl.clone();
    let c_rebuild = ctrl.clone();
    let env_group = build_env_map_group(
        "Base Environment Variables",
        Some("Applied to every launch before option, preset, and game environment variables."),
        &base_env,
        Rc::new(move |new_map| {
            c_change.state.borrow_mut().config.defaults.base_env = new_map;
            c_change.mark_dirty();
        }),
        Rc::new(move || {
            let c2 = c_rebuild.clone();
            glib::idle_add_local_once(move || c2.rebuild_current_view());
        }),
    );
    page.add(&env_group);

    page.upcast()
}
