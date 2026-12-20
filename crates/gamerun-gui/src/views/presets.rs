use std::rc::Rc;

use adw::prelude::*;
use gamerun_core::config::{
    HookOverrideMode, HooksOverride, OptionKind, OverrideValue, PresetConfig, sanitize_slug,
};
use gtk::glib;
use gtk4 as gtk;
use libadwaita as adw;

use crate::preview;
use crate::state::AppController;
use crate::style::{
    WidePreferencesPage, build_clean_combo_row, build_command_list_expander,
    build_env_map_expander, build_token_list_expander, choice_display_labels, esc,
    make_icon_label_button, make_pill,
};

pub fn build(ctrl: &Rc<AppController>) -> gtk::Widget {
    let page = WidePreferencesPage::new();

    let (presets_list, selected_id, selected_preset, grouped) = {
        let mut st = ctrl.state.borrow_mut();
        if st
            .selected_preset_id
            .as_deref()
            .is_none_or(|id| !st.config.presets.contains_key(id))
        {
            st.selected_preset_id = st.config.presets.keys().next().cloned();
        }
        let list: Vec<(String, String, usize, Option<HooksOverride>)> = st
            .config
            .presets
            .iter()
            .map(|(id, p)| {
                (
                    id.clone(),
                    p.name.clone(),
                    p.overrides.len(),
                    p.hooks.clone(),
                )
            })
            .collect();
        let sel_id = st.selected_preset_id.clone();
        let sel_p = sel_id
            .as_deref()
            .and_then(|id| st.config.presets.get(id).cloned());
        (list, sel_id, sel_p, st.grouped_options())
    };

    // 1. Presets List Group
    let list_group = adw::PreferencesGroup::builder()
        .title("Presets")
        .description("Reusable launch profiles assigned to games or invoked with `gamerun --preset <id> --`.")
        .build();

    let new_btn = make_icon_label_button("list-add-symbolic", "New Preset");
    new_btn.add_css_class("suggested-action");
    new_btn.set_valign(gtk::Align::Center);
    {
        let c = ctrl.clone();
        new_btn.connect_clicked(move |_| show_new_preset_dialog(&c));
    }
    list_group.set_header_suffix(Some(&new_btn));

    if presets_list.is_empty() {
        let empty = adw::ActionRow::builder()
            .title("No presets created yet")
            .subtitle("Click \"New Preset\" to create your first reusable launch profile.")
            .build();
        empty.set_sensitive(false);
        list_group.add(&empty);
        page.add(&list_group);
        return page.upcast();
    }

    for (pid, pname, ov_count, hooks_ov) in &presets_list {
        let is_selected = selected_id.as_deref() == Some(pid.as_str());
        let row = adw::ActionRow::builder()
            .title(esc(pname))
            .subtitle(esc(pid))
            .activatable(true)
            .build();

        if is_selected {
            row.add_suffix(&make_pill("Editing", Some("gamerun-pill-accent")));
        }
        if let Some(h) = hooks_ov {
            if h.enabled == Some(false) {
                row.add_suffix(&make_pill("No Hooks", Some("gamerun-pill-warning")));
            } else {
                row.add_suffix(&make_pill("Hooks", None));
            }
        }
        if *ov_count > 0 {
            row.add_suffix(&make_pill(&format!("{ov_count} ov"), None));
        }

        let copy_btn = gtk::Button::builder()
            .icon_name("edit-copy-symbolic")
            .tooltip_text(format!("Copy `gamerun --preset {pid} --`"))
            .valign(gtk::Align::Center)
            .css_classes(["flat"])
            .build();
        {
            let c = ctrl.clone();
            let cmd = format!("gamerun --preset {pid} --");
            copy_btn.connect_clicked(move |_| c.copy_to_clipboard(&cmd, "Copied preset command"));
        }

        let dup_btn = gtk::Button::builder()
            .icon_name("tab-new-symbolic")
            .tooltip_text("Duplicate preset")
            .valign(gtk::Align::Center)
            .css_classes(["flat"])
            .build();
        {
            let c = ctrl.clone();
            let id = pid.clone();
            dup_btn.connect_clicked(move |_| {
                let new_id = {
                    let mut st = c.state.borrow_mut();
                    let Some(orig) = st.config.presets.get(&id).cloned() else {
                        return;
                    };
                    let mut n = 2;
                    let mut cand = format!("{id}-copy");
                    while st.config.presets.contains_key(&cand) {
                        cand = format!("{id}-copy-{n}");
                        n += 1;
                    }
                    let mut dup = orig;
                    dup.name = format!("{} (Copy)", dup.name);
                    st.config.presets.insert(cand.clone(), dup);
                    st.selected_preset_id = Some(cand.clone());
                    cand
                };
                c.mark_dirty();
                let c2 = c.clone();
                glib::idle_add_local_once(move || c2.rebuild_current_view());
                c.toast(&format!("Duplicated preset as '{new_id}'"));
            });
        }

        let del_btn = gtk::Button::builder()
            .icon_name("user-trash-symbolic")
            .tooltip_text("Delete preset")
            .valign(gtk::Align::Center)
            .css_classes(["flat"])
            .build();
        {
            let c = ctrl.clone();
            let id = pid.clone();
            let name = pname.clone();
            del_btn.connect_clicked(move |_| {
                let alert = adw::AlertDialog::builder()
                    .heading("Delete Preset?")
                    .body(format!("Delete preset \"{name}\" ({id})? Any games referencing it will revert to Global Defaults."))
                    .default_response("cancel")
                    .close_response("cancel")
                    .build();
                alert.add_response("cancel", "Cancel");
                alert.add_response("delete", "Delete");
                alert.set_response_appearance("delete", adw::ResponseAppearance::Destructive);

                let c_in = c.clone();
                let id_in = id.clone();
                alert.connect_response(None, move |_, resp| {
                    if resp == "delete" {
                        {
                            let mut st = c_in.state.borrow_mut();
                            st.config.delete_preset_and_cleanup(&id_in);
                            st.selected_preset_id = st.config.presets.keys().next().cloned();
                        }
                        c_in.mark_dirty();
                        c_in.rebuild_current_view();
                        c_in.toast(&format!("Deleted preset '{id_in}'"));
                    }
                });
                alert.present(Some(&c.window));
            });
        }

        row.add_suffix(&copy_btn);
        row.add_suffix(&dup_btn);
        row.add_suffix(&del_btn);

        {
            let c = ctrl.clone();
            let id = pid.clone();
            row.connect_activated(move |_| {
                c.state.borrow_mut().selected_preset_id = Some(id.clone());
                preview::refresh_preview(&c);
                let c2 = c.clone();
                glib::idle_add_local_once(move || c2.rebuild_current_view());
            });
        }

        list_group.add(&row);
    }
    page.add(&list_group);

    // 2. Selected Preset Editor
    let (Some(pid), Some(preset)) = (selected_id, selected_preset) else {
        return page.upcast();
    };

    let meta_group = adw::PreferencesGroup::builder()
        .title(esc(&format!("Editing Preset: {}", preset.name)))
        .description(esc(&format!("CLI: gamerun --preset {pid} --")))
        .build();

    let name_row = adw::EntryRow::builder()
        .title("Preset Name")
        .text(&preset.name)
        .build();
    {
        let c = ctrl.clone();
        let id = pid.clone();
        name_row.connect_changed(move |e| {
            if let Some(p) = c.state.borrow_mut().config.presets.get_mut(&id) {
                p.name = e.text().to_string();
            }
            c.mark_dirty();
        });
    }
    meta_group.add(&name_row);

    let desc_row = adw::EntryRow::builder()
        .title("Description")
        .text(preset.description.as_deref().unwrap_or(""))
        .build();
    {
        let c = ctrl.clone();
        let id = pid.clone();
        desc_row.connect_changed(move |e| {
            let t = e.text().to_string();
            if let Some(p) = c.state.borrow_mut().config.presets.get_mut(&id) {
                p.description = if t.trim().is_empty() { None } else { Some(t) };
            }
            c.mark_dirty();
        });
    }
    meta_group.add(&desc_row);
    page.add(&meta_group);

    // 3. Preset Option Overrides grouped by `group`
    for (group_name, opts) in grouped {
        let group = adw::PreferencesGroup::builder()
            .title(esc(&format!("Overrides · {group_name}")))
            .build();

        for (_, opt) in opts {
            let is_overridden = preset.overrides.contains_key(&opt.id);
            let effective = preset
                .overrides
                .get(&opt.id)
                .cloned()
                .unwrap_or_else(|| opt.global_default.clone());

            let prov_pill = if is_overridden {
                make_pill("Preset", Some("gamerun-pill-accent"))
            } else {
                make_pill("Global", None)
            };

            let reset_btn = gtk::Button::builder()
                .icon_name("edit-undo-symbolic")
                .tooltip_text("Reset to Global Default")
                .valign(gtk::Align::Center)
                .css_classes(["flat"])
                .visible(is_overridden)
                .sensitive(is_overridden)
                .build();
            {
                let c = ctrl.clone();
                let id = pid.clone();
                let oid = opt.id.clone();
                reset_btn.connect_clicked(move |_| {
                    if let Some(p) = c.state.borrow_mut().config.presets.get_mut(&id) {
                        p.overrides.remove(&oid);
                    }
                    c.mark_dirty();
                    let c2 = c.clone();
                    glib::idle_add_local_once(move || c2.rebuild_current_view());
                });
            }

            match opt.kind {
                OptionKind::Toggle => {
                    let row = adw::SwitchRow::builder()
                        .title(esc(&opt.name))
                        .title_lines(2)
                        .subtitle_lines(2)
                        .active(effective.as_bool().unwrap_or(false))
                        .build();
                    if let Some(desc) = opt.description.as_deref().filter(|s| !s.trim().is_empty())
                    {
                        row.set_subtitle(&esc(desc));
                    }
                    row.add_suffix(&prov_pill);
                    row.add_suffix(&reset_btn);

                    let c = ctrl.clone();
                    let id = pid.clone();
                    let oid = opt.id.clone();
                    row.connect_active_notify(move |sw| {
                        let val = OverrideValue::Bool(sw.is_active());
                        if let Some(p) = c.state.borrow_mut().config.presets.get_mut(&id) {
                            p.overrides.insert(oid.clone(), val);
                        }
                        c.mark_dirty();
                        let c2 = c.clone();
                        glib::idle_add_local_once(move || c2.rebuild_current_view());
                    });
                    group.add(&row);
                }
                OptionKind::Choice => {
                    let cids: Vec<String> = opt.choices.iter().map(|c| c.id.clone()).collect();
                    let clabels = choice_display_labels(&opt.choices);
                    let cur = effective.as_choice().unwrap_or("");
                    let sel = cids.iter().position(|id| id == cur).unwrap_or(0);
                    let row = build_clean_combo_row(
                        &opt.name,
                        opt.description.as_deref().filter(|s| !s.trim().is_empty()),
                        &clabels,
                        sel as u32,
                    );
                    row.add_suffix(&prov_pill);
                    row.add_suffix(&reset_btn);

                    let c = ctrl.clone();
                    let id = pid.clone();
                    let oid = opt.id.clone();
                    row.connect_selected_notify(move |combo| {
                        let idx = combo.selected() as usize;
                        if let Some(cid) = cids.get(idx) {
                            if let Some(p) = c.state.borrow_mut().config.presets.get_mut(&id) {
                                p.overrides
                                    .insert(oid.clone(), OverrideValue::Choice(cid.clone()));
                            }
                            c.mark_dirty();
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

    // 4. Lifecycle Hooks for Preset
    let (hooks_policy_idx, hooks_badge_text, hooks_badge_cls, hooks_custom_cmds) =
        match &preset.hooks {
            None => (0u32, "Inherit", None, false),
            Some(h) if h.enabled == Some(false) => {
                (1u32, "Disabled", Some("gamerun-pill-warning"), false)
            }
            Some(h) if h.mode == HookOverrideMode::Replace => {
                (3u32, "Replace", Some("gamerun-pill-accent"), true)
            }
            Some(_) => (2u32, "Append", Some("gamerun-pill-accent"), true),
        };

    let hooks_group = adw::PreferencesGroup::builder()
        .title("Lifecycle Hooks")
        .description(
            "Disable, append to, or replace Global/Session lifecycle hooks when this preset is active.",
        )
        .build();
    hooks_group.set_header_suffix(Some(&make_pill(hooks_badge_text, hooks_badge_cls)));

    let policy_labels = vec![
        "Inherit (Global / Session)".to_string(),
        "Disable Hooks".to_string(),
        "Append to Hooks".to_string(),
        "Replace Hooks".to_string(),
    ];
    let policy_row = build_clean_combo_row(
        "Hooks Policy",
        Some("Controls whether On Game Start / On Game End commands run for this preset"),
        &policy_labels,
        hooks_policy_idx,
    );
    {
        let c = ctrl.clone();
        let id = pid.clone();
        policy_row.connect_selected_notify(move |combo| {
            let sel = combo.selected();
            if sel == hooks_policy_idx {
                return;
            }
            {
                let mut st = c.state.borrow_mut();
                if let Some(p) = st.config.presets.get_mut(&id) {
                    let prev = p.hooks.clone().unwrap_or_default();
                    p.hooks = match sel {
                        0 => None,
                        1 => Some(HooksOverride {
                            enabled: Some(false),
                            mode: HookOverrideMode::Append,
                            end_delay_ms: None,
                            on_start: Vec::new(),
                            on_end: Vec::new(),
                        }),
                        2 => Some(HooksOverride {
                            enabled: None,
                            mode: HookOverrideMode::Append,
                            end_delay_ms: prev.end_delay_ms,
                            on_start: prev.on_start,
                            on_end: prev.on_end,
                        }),
                        3 => Some(HooksOverride {
                            enabled: Some(true),
                            mode: HookOverrideMode::Replace,
                            end_delay_ms: prev.end_delay_ms,
                            on_start: prev.on_start,
                            on_end: prev.on_end,
                        }),
                        _ => None,
                    };
                }
            }
            c.mark_dirty();
            let c2 = c.clone();
            glib::idle_add_local_once(move || c2.rebuild_current_view());
        });
    }
    hooks_group.add(&policy_row);

    if hooks_custom_cmds {
        let cur_h = preset.hooks.clone().unwrap_or_default();

        let delay_text = cur_h
            .end_delay_ms
            .map(|d| d.to_string())
            .unwrap_or_default();
        let delay_row = adw::EntryRow::builder()
            .title("End Delay Override (ms, blank = inherit)")
            .text(&delay_text)
            .build();
        {
            let c = ctrl.clone();
            let id = pid.clone();
            delay_row.connect_changed(move |entry| {
                let t = entry.text().trim().to_string();
                let parsed = if t.is_empty() {
                    None
                } else {
                    t.parse::<u64>().ok()
                };
                if let Some(p) = c.state.borrow_mut().config.presets.get_mut(&id)
                    && let Some(h) = p.hooks.as_mut()
                {
                    if h.end_delay_ms == parsed {
                        return;
                    }
                    h.end_delay_ms = parsed;
                }
                c.mark_dirty();
            });
        }
        hooks_group.add(&delay_row);

        hooks_group.add(&build_command_list_expander(
            "On Game Start",
            "Preset start commands",
            "echo 'Preset started'",
            &cur_h.on_start,
            {
                let c = ctrl.clone();
                let id = pid.clone();
                Rc::new(move |cmds| {
                    if let Some(p) = c.state.borrow_mut().config.presets.get_mut(&id)
                        && let Some(h) = p.hooks.as_mut()
                    {
                        h.on_start = cmds;
                    }
                    c.mark_dirty();
                })
            },
            {
                let c = ctrl.clone();
                Rc::new(move || c.rebuild_current_view())
            },
        ));

        hooks_group.add(&build_command_list_expander(
            "On Game End",
            "Preset end commands",
            "echo 'Preset stopped'",
            &cur_h.on_end,
            {
                let c = ctrl.clone();
                let id = pid.clone();
                Rc::new(move |cmds| {
                    if let Some(p) = c.state.borrow_mut().config.presets.get_mut(&id)
                        && let Some(h) = p.hooks.as_mut()
                    {
                        h.on_end = cmds;
                    }
                    c.mark_dirty();
                })
            },
            {
                let c = ctrl.clone();
                Rc::new(move || c.rebuild_current_view())
            },
        ));
    }

    page.add(&hooks_group);

    // 5. Custom Additions for Preset
    let custom_group = adw::PreferencesGroup::builder()
        .title("Preset Custom Additions")
        .build();

    custom_group.add(&build_env_map_expander(
        "Custom Environment Variables",
        "Exported whenever this preset is active",
        &preset.custom_env,
        {
            let c = ctrl.clone();
            let id = pid.clone();
            Rc::new(move |m| {
                if let Some(p) = c.state.borrow_mut().config.presets.get_mut(&id) {
                    p.custom_env = m;
                }
                c.mark_dirty();
            })
        },
        {
            let c = ctrl.clone();
            Rc::new(move || c.rebuild_current_view())
        },
    ));

    custom_group.add(&build_token_list_expander(
        "Custom Outer Wrappers",
        "Slot 1: before /usr/bin/env",
        "wrapper-bin",
        &preset.custom_outer_wrappers,
        {
            let c = ctrl.clone();
            let id = pid.clone();
            Rc::new(move |v| {
                if let Some(p) = c.state.borrow_mut().config.presets.get_mut(&id) {
                    p.custom_outer_wrappers = v;
                }
                c.mark_dirty();
            })
        },
        {
            let c = ctrl.clone();
            Rc::new(move || c.rebuild_current_view())
        },
    ));

    custom_group.add(&build_token_list_expander(
        "Custom Inner Wrappers",
        "Slot 4: after /usr/bin/env",
        "inner-wrapper",
        &preset.custom_inner_wrappers,
        {
            let c = ctrl.clone();
            let id = pid.clone();
            Rc::new(move |v| {
                if let Some(p) = c.state.borrow_mut().config.presets.get_mut(&id) {
                    p.custom_inner_wrappers = v;
                }
                c.mark_dirty();
            })
        },
        {
            let c = ctrl.clone();
            Rc::new(move || c.rebuild_current_view())
        },
    ));

    custom_group.add(&build_token_list_expander(
        "Custom Game Arguments",
        "Slot 5: appended after game command",
        "--flag",
        &preset.custom_game_args,
        {
            let c = ctrl.clone();
            let id = pid.clone();
            Rc::new(move |v| {
                if let Some(p) = c.state.borrow_mut().config.presets.get_mut(&id) {
                    p.custom_game_args = v;
                }
                c.mark_dirty();
            })
        },
        {
            let c = ctrl.clone();
            Rc::new(move || c.rebuild_current_view())
        },
    ));

    page.add(&custom_group);
    page.upcast()
}

fn show_new_preset_dialog(ctrl: &Rc<AppController>) {
    let dialog = adw::Dialog::builder()
        .title("New Preset")
        .content_width(420)
        .build();

    let toolbar = adw::ToolbarView::new();
    let header = adw::HeaderBar::builder()
        .show_start_title_buttons(false)
        .show_end_title_buttons(false)
        .build();
    let cancel_btn = gtk::Button::with_label("Cancel");
    let create_btn = gtk::Button::builder()
        .label("Create")
        .css_classes(["suggested-action"])
        .sensitive(false)
        .build();
    header.pack_start(&cancel_btn);
    header.pack_end(&create_btn);
    toolbar.add_top_bar(&header);

    let page = adw::PreferencesPage::new();
    let group = adw::PreferencesGroup::new();
    let name_row = adw::EntryRow::builder().title("Preset Name").build();
    let id_row = adw::EntryRow::builder().title("Preset ID (slug)").build();
    let err_lbl = gtk::Label::builder()
        .xalign(0.0)
        .visible(false)
        .margin_start(16)
        .margin_end(16)
        .margin_bottom(12)
        .css_classes(["error"])
        .build();
    group.add(&name_row);
    group.add(&id_row);
    page.add(&group);

    let wrapper = gtk::Box::new(gtk::Orientation::Vertical, 0);
    wrapper.append(&page);
    wrapper.append(&err_lbl);
    toolbar.set_content(Some(&wrapper));
    dialog.set_child(Some(&toolbar));

    let manual = Rc::new(std::cell::Cell::new(false));
    let suppress = Rc::new(std::cell::Cell::new(false));

    {
        let id_r = id_row.clone();
        let m = manual.clone();
        let sup = suppress.clone();
        let cb = create_btn.clone();
        name_row.connect_changed(move |nr| {
            if !m.get() {
                let slug = sanitize_slug(&nr.text());
                sup.set(true);
                id_r.set_text(&slug);
                sup.set(false);
                cb.set_sensitive(!slug.is_empty());
            }
        });
    }
    {
        let m = manual.clone();
        let sup = suppress.clone();
        let cb = create_btn.clone();
        let er = err_lbl.clone();
        id_row.connect_changed(move |ir| {
            if !sup.get() {
                m.set(true);
            }
            cb.set_sensitive(!sanitize_slug(&ir.text()).is_empty());
            er.set_visible(false);
        });
    }

    let d_c = dialog.clone();
    cancel_btn.connect_clicked(move |_| {
        d_c.close();
    });

    let c = ctrl.clone();
    let d_s = dialog.clone();
    let nr_c = name_row.clone();
    let ir_c = id_row.clone();
    let er_c = err_lbl.clone();
    create_btn.connect_clicked(move |_| {
        let slug = sanitize_slug(&ir_c.text());
        if slug.is_empty() {
            er_c.set_label("Preset ID cannot be empty.");
            er_c.set_visible(true);
            return;
        }
        {
            let mut st = c.state.borrow_mut();
            if st.config.presets.contains_key(&slug) {
                er_c.set_label(&format!("Preset '{slug}' already exists."));
                er_c.set_visible(true);
                return;
            }
            let name = nr_c.text().trim().to_string();
            st.config.presets.insert(
                slug.clone(),
                PresetConfig {
                    name: if name.is_empty() { slug.clone() } else { name },
                    ..Default::default()
                },
            );
            st.selected_preset_id = Some(slug.clone());
        }
        d_s.close();
        c.mark_dirty();
        c.rebuild_current_view();
        c.toast(&format!("Created preset '{slug}'"));
    });

    dialog.present(Some(&ctrl.window));
}
