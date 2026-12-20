use std::rc::Rc;

use adw::prelude::*;
use gamerun_core::config::{HookOverrideMode, SessionHooksOverride};
use gtk::glib;
use gtk4 as gtk;
use libadwaita as adw;

use crate::state::AppController;
use crate::style::{
    WidePreferencesPage, build_clean_combo_row, build_command_list_expander,
    build_command_list_group, esc, make_icon_label_button, make_pill,
};

pub fn build(ctrl: &Rc<AppController>) -> gtk::Widget {
    let page = WidePreferencesPage::new();

    let (hooks_cfg, session_rules) = {
        let st = ctrl.state.borrow();
        (st.config.hooks.clone(), st.config.session_rules.clone())
    };

    // 1. General Lifecycle Hooks settings
    let global_group = adw::PreferencesGroup::builder()
        .title("General")
        .description(
            "Commands run sequentially when the first game launches and after the last active game exits. Failing or timed-out commands are skipped automatically.",
        )
        .build();

    let hooks_en_row = adw::SwitchRow::builder()
        .title("Enable Lifecycle Hooks")
        .subtitle("Run On Game Start and On Game End commands globally")
        .subtitle_lines(2)
        .active(hooks_cfg.enabled)
        .build();
    {
        let c = ctrl.clone();
        hooks_en_row.connect_active_notify(move |sw| {
            let active = sw.is_active();
            {
                let mut st = c.state.borrow_mut();
                if st.config.hooks.enabled == active {
                    return;
                }
                st.config.hooks.enabled = active;
            }
            c.mark_dirty();
        });
    }
    global_group.add(&hooks_en_row);

    let delay_adj = gtk::Adjustment::new(
        hooks_cfg.end_delay_ms as f64,
        0.0,
        60_000.0,
        500.0,
        1_000.0,
        0.0,
    );
    let delay_row = adw::SpinRow::builder()
        .title("End Delay (ms)")
        .subtitle("Grace period before running On Game End hooks in case another game starts")
        .subtitle_lines(2)
        .adjustment(&delay_adj)
        .digits(0)
        .build();
    {
        let c = ctrl.clone();
        delay_row.connect_value_notify(move |sr| {
            let val = sr.value().round().max(0.0) as u64;
            {
                let mut st = c.state.borrow_mut();
                if st.config.hooks.end_delay_ms == val {
                    return;
                }
                st.config.hooks.end_delay_ms = val;
            }
            c.mark_dirty();
        });
    }
    global_group.add(&delay_row);

    let timeout_adj = gtk::Adjustment::new(
        hooks_cfg.command_timeout_ms as f64,
        500.0,
        60_000.0,
        500.0,
        1_000.0,
        0.0,
    );
    let timeout_row = adw::SpinRow::builder()
        .title("Per-Command Timeout (ms)")
        .subtitle(
            "Max wait per command before killing and skipping (sudo prompts fail immediately)",
        )
        .subtitle_lines(2)
        .adjustment(&timeout_adj)
        .digits(0)
        .build();
    {
        let c = ctrl.clone();
        timeout_row.connect_value_notify(move |sr| {
            let val = sr.value().round().max(100.0) as u64;
            {
                let mut st = c.state.borrow_mut();
                if st.config.hooks.command_timeout_ms == val {
                    return;
                }
                st.config.hooks.command_timeout_ms = val;
            }
            c.mark_dirty();
        });
    }
    global_group.add(&timeout_row);
    page.add(&global_group);

    // 2. Global On Game Start (dedicated PreferencesGroup)
    let on_start_group = build_command_list_group(
        "On Game Start",
        Some("Run via `sh -c` in order when the first game launches."),
        "command -v lact >/dev/null 2>&1 && lact cli profile set Gaming",
        &hooks_cfg.on_start,
        {
            let c = ctrl.clone();
            Rc::new(move |cmds| {
                c.state.borrow_mut().config.hooks.on_start = cmds;
                c.mark_dirty();
            })
        },
        {
            let c = ctrl.clone();
            Rc::new(move || c.rebuild_current_view())
        },
    );
    page.add(&on_start_group);

    // 3. Global On Game End (dedicated PreferencesGroup)
    let on_end_group = build_command_list_group(
        "On Game End",
        Some("Run via `sh -c` in order after the last active game exits."),
        "command -v lact >/dev/null 2>&1 && lact cli profile set Default",
        &hooks_cfg.on_end,
        {
            let c = ctrl.clone();
            Rc::new(move |cmds| {
                c.state.borrow_mut().config.hooks.on_end = cmds;
                c.mark_dirty();
            })
        },
        {
            let c = ctrl.clone();
            Rc::new(move || c.rebuild_current_view())
        },
    );
    page.add(&on_end_group);

    // 2. Per-Session Hook Overrides
    let sessions_header = adw::PreferencesGroup::builder()
        .title("Per-Session Overrides")
        .description(
            "Disable, append to, or replace Global hooks for specific desktop sessions (e.g. disable hooks on SteamOS, add extra hooks on Hyprland).",
        )
        .build();

    let add_sess_btn = make_icon_label_button("list-add-symbolic", "Add Session");
    add_sess_btn.add_css_class("flat");
    add_sess_btn.set_valign(gtk::Align::Center);
    {
        let c = ctrl.clone();
        add_sess_btn.connect_clicked(move |_| show_add_hook_session_dialog(&c));
    }
    sessions_header.set_header_suffix(Some(&add_sess_btn));

    if session_rules.is_empty() {
        let empty = adw::ActionRow::builder()
            .title("No sessions configured yet")
            .subtitle("Click \"Add Session\" above to override or disable hooks for a session like `steamos` or `hyprland`.")
            .subtitle_lines(2)
            .build();
        empty.set_sensitive(false);
        sessions_header.add(&empty);
        page.add(&sessions_header);
        return page.upcast();
    }

    page.add(&sessions_header);

    for (session_name, rule) in session_rules {
        let hooks_ov = rule.hooks.clone();
        let (policy_idx, badge_text, badge_cls, is_custom_cmds) = match &hooks_ov {
            None => (0u32, "Inherits Global", None, false),
            Some(h) if h.enabled == Some(false) => {
                (1u32, "Disabled", Some("gamerun-pill-warning"), false)
            }
            Some(h) if h.mode == HookOverrideMode::Replace => {
                (3u32, "Replace", Some("gamerun-pill-accent"), true)
            }
            Some(_) => (2u32, "Append", Some("gamerun-pill-accent"), true),
        };

        let group = adw::PreferencesGroup::builder()
            .title(esc(&format!("Session: {session_name}")))
            .build();
        group.set_header_suffix(Some(&make_pill(badge_text, badge_cls)));

        let policy_labels = vec![
            "Inherit Global".to_string(),
            "Disable Hooks".to_string(),
            "Append to Global".to_string(),
            "Replace Global".to_string(),
        ];
        let policy_row = build_clean_combo_row(
            "Hooks Policy",
            Some("How Global lifecycle hooks behave in this session"),
            &policy_labels,
            policy_idx,
        );
        {
            let c = ctrl.clone();
            let sname = session_name.clone();
            policy_row.connect_selected_notify(move |combo| {
                let sel = combo.selected();
                if sel == policy_idx {
                    return;
                }
                {
                    let mut st = c.state.borrow_mut();
                    if let Some(r) = st.config.session_rules.get_mut(&sname) {
                        let prev = r.hooks.clone().unwrap_or_default();
                        r.hooks = match sel {
                            0 => None,
                            1 => Some(SessionHooksOverride {
                                enabled: Some(false),
                                mode: HookOverrideMode::Append,
                                end_delay_ms: None,
                                on_start: Vec::new(),
                                on_end: Vec::new(),
                            }),
                            2 => Some(SessionHooksOverride {
                                enabled: Some(true),
                                mode: HookOverrideMode::Append,
                                end_delay_ms: prev.end_delay_ms,
                                on_start: prev.on_start,
                                on_end: prev.on_end,
                            }),
                            3 => Some(SessionHooksOverride {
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
        group.add(&policy_row);

        if is_custom_cmds {
            let cur_h = hooks_ov.unwrap_or_default();

            let delay_text = cur_h
                .end_delay_ms
                .map(|d| d.to_string())
                .unwrap_or_default();
            let delay_row = adw::EntryRow::builder()
                .title("End Delay Override (ms, blank = inherit global)")
                .text(&delay_text)
                .build();
            {
                let c = ctrl.clone();
                let sname = session_name.clone();
                delay_row.connect_changed(move |entry| {
                    let t = entry.text().trim().to_string();
                    let parsed = if t.is_empty() {
                        None
                    } else {
                        t.parse::<u64>().ok()
                    };
                    if let Some(r) = c.state.borrow_mut().config.session_rules.get_mut(&sname)
                        && let Some(h) = r.hooks.as_mut()
                    {
                        if h.end_delay_ms == parsed {
                            return;
                        }
                        h.end_delay_ms = parsed;
                    }
                    c.mark_dirty();
                });
            }
            group.add(&delay_row);

            group.add(&build_command_list_expander(
                "On Game Start",
                "Session start commands",
                "command -v caelestia >/dev/null 2>&1 && caelestia shell gameMode enable",
                &cur_h.on_start,
                {
                    let c = ctrl.clone();
                    let sname = session_name.clone();
                    Rc::new(move |cmds| {
                        if let Some(r) = c.state.borrow_mut().config.session_rules.get_mut(&sname)
                            && let Some(h) = r.hooks.as_mut()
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

            group.add(&build_command_list_expander(
                "On Game End",
                "Session end commands",
                "command -v caelestia >/dev/null 2>&1 && caelestia shell gameMode disable",
                &cur_h.on_end,
                {
                    let c = ctrl.clone();
                    let sname = session_name.clone();
                    Rc::new(move |cmds| {
                        if let Some(r) = c.state.borrow_mut().config.session_rules.get_mut(&sname)
                            && let Some(h) = r.hooks.as_mut()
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

        page.add(&group);
    }

    page.upcast()
}

fn show_add_hook_session_dialog(ctrl: &Rc<AppController>) {
    let dialog = adw::Dialog::builder()
        .title("Add Session Override")
        .content_width(420)
        .build();

    let toolbar = adw::ToolbarView::new();
    let header = adw::HeaderBar::builder()
        .show_start_title_buttons(false)
        .show_end_title_buttons(false)
        .build();
    let cancel_btn = gtk::Button::with_label("Cancel");
    let add_btn = gtk::Button::builder()
        .label("Add")
        .css_classes(["suggested-action"])
        .sensitive(false)
        .build();
    header.pack_start(&cancel_btn);
    header.pack_end(&add_btn);
    toolbar.add_top_bar(&header);

    let page = adw::PreferencesPage::new();
    let group = adw::PreferencesGroup::builder()
        .description(
            "Enter a session name (e.g. `hyprland`, `steamos`, or a custom `--session` value).",
        )
        .build();

    let name_row = adw::EntryRow::builder().title("Session Name").build();
    {
        let ab = add_btn.clone();
        name_row.connect_changed(move |e| ab.set_sensitive(!e.text().trim().is_empty()));
    }
    group.add(&name_row);

    let quick_box = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    quick_box.set_margin_top(8);
    quick_box.set_margin_bottom(8);
    quick_box.set_margin_start(12);
    quick_box.set_margin_end(12);
    quick_box.append(
        &gtk::Label::builder()
            .label("Quick fill:")
            .css_classes(["dim-label", "caption"])
            .build(),
    );
    for preset_sess in ["hyprland", "steamos"] {
        let chip = gtk::Button::builder()
            .label(preset_sess)
            .css_classes(["pill", "flat"])
            .build();
        let nr = name_row.clone();
        chip.connect_clicked(move |_| nr.set_text(preset_sess));
        quick_box.append(&chip);
    }
    let quick_row = gtk::ListBoxRow::builder()
        .activatable(false)
        .selectable(false)
        .child(&quick_box)
        .build();
    group.add(&quick_row);

    page.add(&group);
    toolbar.set_content(Some(&page));
    dialog.set_child(Some(&toolbar));

    let dc = dialog.clone();
    cancel_btn.connect_clicked(move |_| {
        dc.close();
    });

    let do_add: Rc<dyn Fn()> = {
        let c = ctrl.clone();
        let nr = name_row.clone();
        let ds = dialog.clone();
        Rc::new(move || {
            let name = nr.text().trim().to_string();
            if name.is_empty() {
                return;
            }
            c.state
                .borrow_mut()
                .config
                .session_rules
                .entry(name.clone())
                .or_default();
            ds.close();
            c.mark_dirty();
            c.rebuild_current_view();
            c.toast(&format!("Added session '{name}'"));
        })
    };

    let a1 = do_add.clone();
    add_btn.connect_clicked(move |_| a1());
    let a2 = do_add.clone();
    name_row.connect_entry_activated(move |_| a2());

    dialog.present(Some(&ctrl.window));
}
