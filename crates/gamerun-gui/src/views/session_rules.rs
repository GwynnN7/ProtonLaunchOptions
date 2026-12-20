use std::rc::Rc;

use adw::prelude::*;
use gamerun_core::config::{OptionDef, OptionKind, OverrideValue};
use gtk::glib;
use gtk4 as gtk;
use libadwaita as adw;

use crate::state::AppController;
use crate::style::{
    WidePreferencesPage, build_clean_combo_row, choice_display_labels, esc, make_icon_label_button,
    make_pill,
};

pub fn build(ctrl: &Rc<AppController>) -> gtk::Widget {
    let page = WidePreferencesPage::new();

    let (rules, options) = {
        let st = ctrl.state.borrow();
        (st.config.session_rules.clone(), st.config.options.clone())
    };

    // 1. Header group with "+ Add Session" dialog button
    let top_group = adw::PreferencesGroup::builder()
        .title("Session Rules")
        .description(
            "Automatically force toggle/choice values or remap choices based on the active desktop session.",
        )
        .build();

    let add_sess_btn = make_icon_label_button("list-add-symbolic", "Add Session");
    add_sess_btn.add_css_class("suggested-action");
    add_sess_btn.set_valign(gtk::Align::Center);
    {
        let c = ctrl.clone();
        add_sess_btn.connect_clicked(move |_| show_add_session_dialog(&c));
    }
    top_group.set_header_suffix(Some(&add_sess_btn));

    if rules.is_empty() {
        let empty = adw::ActionRow::builder()
            .title("No session rules configured")
            .subtitle(
                "Click \"Add Session\" above to create rules for sessions like `steamos` or `hyprland`.",
            )
            .build();
        empty.set_sensitive(false);
        top_group.add(&empty);
        page.add(&top_group);
        return page.upcast();
    }

    page.add(&top_group);

    let choice_options: Vec<OptionDef> = options
        .iter()
        .filter(|o| o.kind == OptionKind::Choice && !o.choices.is_empty())
        .cloned()
        .collect();

    // 2. One PreferencesGroup per session containing ONLY active rules
    for (session_name, rule) in rules {
        let group = adw::PreferencesGroup::builder()
            .title(esc(&format!("Session: {session_name}")))
            .build();

        let header_actions = gtk::Box::new(gtk::Orientation::Horizontal, 4);
        header_actions.set_valign(gtk::Align::Center);

        let unforced: Vec<OptionDef> = options
            .iter()
            .filter(|o| !rule.force.contains_key(&o.id))
            .cloned()
            .collect();

        let add_force_btn = make_icon_label_button("list-add-symbolic", "Force");
        add_force_btn.set_tooltip_text(Some("Add a force rule for this session"));
        add_force_btn.add_css_class("flat");
        add_force_btn.set_sensitive(!unforced.is_empty());
        {
            let c = ctrl.clone();
            let sname = session_name.clone();
            let unforced_c = unforced.clone();
            add_force_btn.connect_clicked(move |_| {
                show_add_force_rule_dialog(&c, &sname, &unforced_c);
            });
        }

        let add_remap_btn = make_icon_label_button("list-add-symbolic", "Remap");
        add_remap_btn.set_tooltip_text(Some("Add a choice remap rule for this session"));
        add_remap_btn.add_css_class("flat");
        add_remap_btn.set_sensitive(!choice_options.is_empty());
        {
            let c = ctrl.clone();
            let sname = session_name.clone();
            let choices_c = choice_options.clone();
            add_remap_btn.connect_clicked(move |_| {
                show_remap_rule_dialog(&c, &sname, &choices_c, None);
            });
        }

        let rename_sess_btn = gtk::Button::builder()
            .icon_name("document-edit-symbolic")
            .tooltip_text("Rename session")
            .css_classes(["flat"])
            .build();
        {
            let c = ctrl.clone();
            let sname = session_name.clone();
            rename_sess_btn.connect_clicked(move |_| show_rename_session_dialog(&c, &sname));
        }

        let remove_sess_btn = gtk::Button::builder()
            .icon_name("user-trash-symbolic")
            .tooltip_text("Remove session")
            .css_classes(["flat"])
            .build();
        {
            let c = ctrl.clone();
            let sname = session_name.clone();
            let has_hooks_override = rule.hooks.as_ref().is_some_and(|h| !h.is_empty());
            let has_rules = !rule.force.is_empty() || !rule.remap.is_empty() || has_hooks_override;
            remove_sess_btn.connect_clicked(move |_| {
                if has_rules {
                    let alert = adw::AlertDialog::builder()
                        .heading(format!("Remove Session '{sname}'?"))
                        .body("This will remove all force and remap rules configured for this session.")
                        .default_response("cancel")
                        .close_response("cancel")
                        .build();
                    alert.add_response("cancel", "Cancel");
                    alert.add_response("remove", "Remove");
                    alert.set_response_appearance("remove", adw::ResponseAppearance::Destructive);
                    let c_in = c.clone();
                    let s_in = sname.clone();
                    alert.connect_response(None, move |_, resp| {
                        if resp == "remove" {
                            c_in.state.borrow_mut().config.session_rules.remove(&s_in);
                            c_in.mark_dirty();
                            c_in.rebuild_current_view();
                            c_in.toast(&format!("Removed session '{s_in}'"));
                        }
                    });
                    alert.present(Some(&c.window));
                } else {
                    c.state.borrow_mut().config.session_rules.remove(&sname);
                    c.mark_dirty();
                    let c2 = c.clone();
                    glib::idle_add_local_once(move || c2.rebuild_current_view());
                    c.toast(&format!("Removed session '{sname}'"));
                }
            });
        }

        header_actions.append(&add_force_btn);
        header_actions.append(&add_remap_btn);
        header_actions.append(&rename_sess_btn);
        header_actions.append(&remove_sess_btn);
        group.set_header_suffix(Some(&header_actions));

        let total_rules = rule.force.len()
            + rule
                .remap
                .values()
                .map(std::collections::BTreeMap::len)
                .sum::<usize>();

        if total_rules == 0 {
            let empty_row = adw::ActionRow::builder()
                .title("No rules added for this session")
                .subtitle("Click \"+ Force\" or \"+ Remap\" above to add a rule.")
                .build();
            empty_row.set_sensitive(false);
            group.add(&empty_row);
        }

        // Active Force rules
        for (opt_id, forced_val) in &rule.force {
            let opt_def = options.iter().find(|o| &o.id == opt_id);
            let del_btn = gtk::Button::builder()
                .icon_name("user-trash-symbolic")
                .tooltip_text("Remove force rule")
                .valign(gtk::Align::Center)
                .css_classes(["flat"])
                .build();
            {
                let c = ctrl.clone();
                let sname = session_name.clone();
                let oid = opt_id.clone();
                del_btn.connect_clicked(move |_| {
                    if let Some(r) = c.state.borrow_mut().config.session_rules.get_mut(&sname) {
                        r.force.remove(&oid);
                    }
                    c.mark_dirty();
                    let c2 = c.clone();
                    glib::idle_add_local_once(move || c2.rebuild_current_view());
                });
            }

            let title = opt_def.map(|o| o.name.as_str()).unwrap_or(opt_id.as_str());
            match opt_def.map(|o| o.kind) {
                Some(OptionKind::Toggle) => {
                    let row = adw::SwitchRow::builder()
                        .title(esc(title))
                        .subtitle(esc(&format!("Force `{opt_id}`")))
                        .active(forced_val.as_bool().unwrap_or(false))
                        .build();
                    row.add_suffix(&make_pill("Force", Some("gamerun-pill-warning")));
                    row.add_suffix(&del_btn);
                    let c = ctrl.clone();
                    let sname = session_name.clone();
                    let oid = opt_id.clone();
                    row.connect_active_notify(move |sw| {
                        if let Some(r) = c.state.borrow_mut().config.session_rules.get_mut(&sname) {
                            r.force
                                .insert(oid.clone(), OverrideValue::Bool(sw.is_active()));
                        }
                        c.mark_dirty();
                    });
                    group.add(&row);
                }
                Some(OptionKind::Choice) => {
                    let od = opt_def.unwrap();
                    let cids: Vec<String> = od.choices.iter().map(|c| c.id.clone()).collect();
                    let clabels = choice_display_labels(&od.choices);
                    let cur = forced_val.as_choice().unwrap_or("");
                    let sel = cids.iter().position(|id| id == cur).unwrap_or(0);
                    let row = build_clean_combo_row(
                        title,
                        Some(&format!("Force `{opt_id}`")),
                        &clabels,
                        sel as u32,
                    );
                    row.add_suffix(&make_pill("Force", Some("gamerun-pill-warning")));
                    row.add_suffix(&del_btn);
                    let c = ctrl.clone();
                    let sname = session_name.clone();
                    let oid = opt_id.clone();
                    row.connect_selected_notify(move |combo| {
                        let idx = combo.selected() as usize;
                        if let Some(cid) = cids.get(idx) {
                            if let Some(r) =
                                c.state.borrow_mut().config.session_rules.get_mut(&sname)
                            {
                                r.force
                                    .insert(oid.clone(), OverrideValue::Choice(cid.clone()));
                            }
                            c.mark_dirty();
                        }
                    });
                    group.add(&row);
                }
                None => {
                    let row = adw::ActionRow::builder()
                        .title(esc(opt_id))
                        .subtitle(esc(&format!("Force = {forced_val:?} (unknown option)")))
                        .build();
                    row.add_suffix(&make_pill("Force", Some("gamerun-pill-warning")));
                    row.add_suffix(&del_btn);
                    group.add(&row);
                }
            }
        }

        // Active Choice Remap rules
        for (opt_id, remap_map) in &rule.remap {
            let opt_def = options.iter().find(|o| &o.id == opt_id);
            for (from_id, to_id) in remap_map {
                let title = opt_def.map(|o| o.name.as_str()).unwrap_or(opt_id.as_str());
                let can_edit = !choice_options.is_empty();
                let row = adw::ActionRow::builder()
                    .title(esc(title))
                    .subtitle(esc(&format!("Remap `{opt_id}`: {from_id} → {to_id}")))
                    .activatable(can_edit)
                    .build();
                row.add_suffix(&make_pill("Remap", Some("gamerun-pill-accent")));

                if can_edit {
                    let edit_btn = gtk::Button::builder()
                        .icon_name("document-edit-symbolic")
                        .tooltip_text("Edit remap rule")
                        .valign(gtk::Align::Center)
                        .css_classes(["flat"])
                        .build();
                    {
                        let c = ctrl.clone();
                        let sname = session_name.clone();
                        let choices_c = choice_options.clone();
                        let existing = (opt_id.clone(), from_id.clone(), to_id.clone());
                        edit_btn.connect_clicked(move |_| {
                            show_remap_rule_dialog(&c, &sname, &choices_c, Some(existing.clone()));
                        });
                    }
                    {
                        let c = ctrl.clone();
                        let sname = session_name.clone();
                        let choices_c = choice_options.clone();
                        let existing = (opt_id.clone(), from_id.clone(), to_id.clone());
                        row.connect_activated(move |_| {
                            show_remap_rule_dialog(&c, &sname, &choices_c, Some(existing.clone()));
                        });
                    }
                    row.add_suffix(&edit_btn);
                }

                let del_btn = gtk::Button::builder()
                    .icon_name("user-trash-symbolic")
                    .tooltip_text("Remove remap rule")
                    .valign(gtk::Align::Center)
                    .css_classes(["flat"])
                    .build();
                {
                    let c = ctrl.clone();
                    let sname = session_name.clone();
                    let oid = opt_id.clone();
                    let fid = from_id.clone();
                    del_btn.connect_clicked(move |_| {
                        if let Some(r) = c.state.borrow_mut().config.session_rules.get_mut(&sname) {
                            let empty_after = if let Some(m) = r.remap.get_mut(&oid) {
                                m.remove(&fid);
                                m.is_empty()
                            } else {
                                false
                            };
                            if empty_after {
                                r.remap.remove(&oid);
                            }
                        }
                        c.mark_dirty();
                        let c2 = c.clone();
                        glib::idle_add_local_once(move || c2.rebuild_current_view());
                    });
                }
                row.add_suffix(&del_btn);
                group.add(&row);
            }
        }

        page.add(&group);
    }

    page.upcast()
}

fn show_add_session_dialog(ctrl: &Rc<AppController>) {
    let dialog = adw::Dialog::builder()
        .title("Add Session")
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
            "Enter a session identifier (e.g. `steamos`, `hyprland`, or any custom `--session` name).",
        )
        .build();

    let name_row = adw::EntryRow::builder().title("Session Name").build();
    {
        let ab = add_btn.clone();
        name_row.connect_changed(move |e| ab.set_sensitive(!e.text().trim().is_empty()));
    }
    group.add(&name_row);

    // Quick-pick common sessions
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
    for preset_sess in ["steamos", "hyprland"] {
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

fn show_rename_session_dialog(ctrl: &Rc<AppController>, old_name: &str) {
    let dialog = adw::Dialog::builder()
        .title("Rename Session")
        .content_width(400)
        .build();

    let toolbar = adw::ToolbarView::new();
    let header = adw::HeaderBar::builder()
        .show_start_title_buttons(false)
        .show_end_title_buttons(false)
        .build();
    let cancel_btn = gtk::Button::with_label("Cancel");
    let save_btn = gtk::Button::builder()
        .label("Rename")
        .css_classes(["suggested-action"])
        .build();
    header.pack_start(&cancel_btn);
    header.pack_end(&save_btn);
    toolbar.add_top_bar(&header);

    let page = adw::PreferencesPage::new();
    let group = adw::PreferencesGroup::new();
    let name_row = adw::EntryRow::builder()
        .title("Session Name")
        .text(old_name)
        .build();
    let err_lbl = gtk::Label::builder()
        .xalign(0.0)
        .visible(false)
        .margin_start(16)
        .margin_end(16)
        .margin_bottom(12)
        .css_classes(["error"])
        .build();
    {
        let sb = save_btn.clone();
        let el = err_lbl.clone();
        name_row.connect_changed(move |e| {
            sb.set_sensitive(!e.text().trim().is_empty());
            el.set_visible(false);
        });
    }
    group.add(&name_row);
    page.add(&group);

    let wrapper = gtk::Box::new(gtk::Orientation::Vertical, 0);
    wrapper.append(&page);
    wrapper.append(&err_lbl);
    toolbar.set_content(Some(&wrapper));
    dialog.set_child(Some(&toolbar));

    let dc = dialog.clone();
    cancel_btn.connect_clicked(move |_| {
        dc.close();
    });

    let do_rename: Rc<dyn Fn()> = {
        let c = ctrl.clone();
        let old = old_name.to_string();
        let nr = name_row.clone();
        let el = err_lbl.clone();
        let ds = dialog.clone();
        Rc::new(move || {
            let new_name = nr.text().trim().to_string();
            if new_name.is_empty() {
                return;
            }
            if new_name == old {
                ds.close();
                return;
            }
            {
                let mut st = c.state.borrow_mut();
                if st.config.session_rules.contains_key(&new_name) {
                    el.set_label(&format!("Session '{new_name}' already exists."));
                    el.set_visible(true);
                    return;
                }
                if let Some(rule) = st.config.session_rules.remove(&old) {
                    st.config.session_rules.insert(new_name.clone(), rule);
                }
            }
            ds.close();
            c.mark_dirty();
            c.rebuild_current_view();
            c.toast(&format!("Renamed session to '{new_name}'"));
        })
    };

    let r1 = do_rename.clone();
    save_btn.connect_clicked(move |_| r1());
    let r2 = do_rename.clone();
    name_row.connect_entry_activated(move |_| r2());

    dialog.present(Some(&ctrl.window));
}

fn show_add_force_rule_dialog(
    ctrl: &Rc<AppController>,
    session_name: &str,
    unforced_options: &[OptionDef],
) {
    if unforced_options.is_empty() {
        return;
    }

    let dialog = adw::Dialog::builder()
        .title(format!("Add Force Rule — {session_name}"))
        .content_width(440)
        .build();

    let toolbar = adw::ToolbarView::new();
    let header = adw::HeaderBar::builder()
        .show_start_title_buttons(false)
        .show_end_title_buttons(false)
        .build();
    let cancel_btn = gtk::Button::with_label("Cancel");
    let add_btn = gtk::Button::builder()
        .label("Add Rule")
        .css_classes(["suggested-action"])
        .build();
    header.pack_start(&cancel_btn);
    header.pack_end(&add_btn);
    toolbar.add_top_bar(&header);

    let page = adw::PreferencesPage::new();
    let group = adw::PreferencesGroup::builder()
        .description("Force an option to a specific value whenever this session is active.")
        .build();

    let opt_labels: Vec<String> = unforced_options
        .iter()
        .map(|o| format!("{} ({})", o.name, o.id))
        .collect();
    let opt_refs: Vec<&str> = opt_labels.iter().map(String::as_str).collect();
    let opt_row = adw::ComboRow::builder()
        .title("Option")
        .model(&gtk::StringList::new(&opt_refs))
        .selected(0)
        .build();

    let toggle_val_row = adw::SwitchRow::builder()
        .title("Forced Value")
        .subtitle("Disabled")
        .active(false)
        .build();
    toggle_val_row.connect_active_notify(|sw| {
        sw.set_subtitle(if sw.is_active() {
            "Enabled"
        } else {
            "Disabled"
        });
    });

    let choice_val_row = adw::ComboRow::builder().title("Forced Choice").build();

    let sync_value_widget = {
        let opts = unforced_options.to_vec();
        let tw = toggle_val_row.clone();
        let cw = choice_val_row.clone();
        move |idx: usize| {
            let Some(opt) = opts.get(idx) else { return };
            match opt.kind {
                OptionKind::Toggle => {
                    tw.set_visible(true);
                    cw.set_visible(false);
                }
                OptionKind::Choice => {
                    tw.set_visible(false);
                    cw.set_visible(true);
                    let clabels: Vec<String> = opt
                        .choices
                        .iter()
                        .map(|c| format!("{} ({})", c.label, c.id))
                        .collect();
                    let crefs: Vec<&str> = clabels.iter().map(String::as_str).collect();
                    cw.set_model(Some(&gtk::StringList::new(&crefs)));
                    cw.set_selected(0);
                }
            }
        }
    };
    sync_value_widget(0);

    opt_row.connect_selected_notify(move |combo| {
        sync_value_widget(combo.selected() as usize);
    });

    group.add(&opt_row);
    group.add(&toggle_val_row);
    group.add(&choice_val_row);
    page.add(&group);
    toolbar.set_content(Some(&page));
    dialog.set_child(Some(&toolbar));

    let dc = dialog.clone();
    cancel_btn.connect_clicked(move |_| {
        dc.close();
    });

    let c = ctrl.clone();
    let sname = session_name.to_string();
    let opts_add = unforced_options.to_vec();
    let or_c = opt_row.clone();
    let tw_c = toggle_val_row.clone();
    let cw_c = choice_val_row.clone();
    let ds = dialog.clone();
    add_btn.connect_clicked(move |_| {
        let idx = or_c.selected() as usize;
        if let Some(opt) = opts_add.get(idx) {
            let val = match opt.kind {
                OptionKind::Toggle => OverrideValue::Bool(tw_c.is_active()),
                OptionKind::Choice => {
                    let cidx = cw_c.selected() as usize;
                    let cid = opt
                        .choices
                        .get(cidx)
                        .map(|ch| ch.id.clone())
                        .unwrap_or_default();
                    OverrideValue::Choice(cid)
                }
            };
            if let Some(r) = c.state.borrow_mut().config.session_rules.get_mut(&sname) {
                r.force.insert(opt.id.clone(), val);
            }
            ds.close();
            c.mark_dirty();
            c.rebuild_current_view();
            c.toast(&format!("Added force rule for '{}'", opt.name));
        }
    });

    dialog.present(Some(&ctrl.window));
}

/// Dialog for both adding a new choice remap (`existing = None`) and editing an existing one
/// (`existing = Some((option_id, from_id, to_id))`).
fn show_remap_rule_dialog(
    ctrl: &Rc<AppController>,
    session_name: &str,
    choice_options: &[OptionDef],
    existing: Option<(String, String, String)>,
) {
    if choice_options.is_empty() {
        return;
    }

    let is_edit = existing.is_some();
    let dialog = adw::Dialog::builder()
        .title(if is_edit {
            format!("Edit Choice Remap — {session_name}")
        } else {
            format!("Add Choice Remap — {session_name}")
        })
        .content_width(440)
        .build();

    let toolbar = adw::ToolbarView::new();
    let header = adw::HeaderBar::builder()
        .show_start_title_buttons(false)
        .show_end_title_buttons(false)
        .build();
    let cancel_btn = gtk::Button::with_label("Cancel");
    let save_btn = gtk::Button::builder()
        .label(if is_edit { "Save Remap" } else { "Add Remap" })
        .css_classes(["suggested-action"])
        .build();
    header.pack_start(&cancel_btn);
    header.pack_end(&save_btn);
    toolbar.add_top_bar(&header);

    let page = adw::PreferencesPage::new();
    let group = adw::PreferencesGroup::builder()
        .description("Remap one choice value to another whenever this session is active.")
        .build();

    let initial_opt_idx = existing
        .as_ref()
        .and_then(|(oid, _, _)| choice_options.iter().position(|o| &o.id == oid))
        .unwrap_or(0);

    let opt_labels: Vec<String> = choice_options
        .iter()
        .map(|o| format!("{} ({})", o.name, o.id))
        .collect();
    let opt_refs: Vec<&str> = opt_labels.iter().map(String::as_str).collect();
    let opt_row = adw::ComboRow::builder()
        .title("Choice Option")
        .model(&gtk::StringList::new(&opt_refs))
        .selected(initial_opt_idx as u32)
        .build();

    let from_row = adw::ComboRow::builder().title("When Choice Is").build();
    let to_row = adw::ComboRow::builder().title("Remap To").build();

    let sync_choices = {
        let opts = choice_options.to_vec();
        let fr = from_row.clone();
        let tr = to_row.clone();
        move |idx: usize, prefill: Option<(&str, &str)>| {
            let Some(opt) = opts.get(idx) else { return };
            let clabels: Vec<String> = opt
                .choices
                .iter()
                .map(|c| format!("{} ({})", c.label, c.id))
                .collect();
            let crefs: Vec<&str> = clabels.iter().map(String::as_str).collect();
            fr.set_model(Some(&gtk::StringList::new(&crefs)));
            tr.set_model(Some(&gtk::StringList::new(&crefs)));

            let from_sel = prefill
                .and_then(|(f, _)| opt.choices.iter().position(|c| c.id == f))
                .unwrap_or(0);
            let to_sel = prefill
                .and_then(|(_, t)| opt.choices.iter().position(|c| c.id == t))
                .unwrap_or(if opt.choices.len() > 1 { 1 } else { 0 });
            fr.set_selected(from_sel as u32);
            tr.set_selected(to_sel as u32);
        }
    };

    sync_choices(
        initial_opt_idx,
        existing.as_ref().map(|(_, f, t)| (f.as_str(), t.as_str())),
    );

    opt_row.connect_selected_notify(move |combo| {
        sync_choices(combo.selected() as usize, None);
    });

    group.add(&opt_row);
    group.add(&from_row);
    group.add(&to_row);
    page.add(&group);
    toolbar.set_content(Some(&page));
    dialog.set_child(Some(&toolbar));

    let dc = dialog.clone();
    cancel_btn.connect_clicked(move |_| {
        dc.close();
    });

    let c = ctrl.clone();
    let sname = session_name.to_string();
    let opts_add = choice_options.to_vec();
    let or_c = opt_row.clone();
    let fr_c = from_row.clone();
    let tr_c = to_row.clone();
    let ds = dialog.clone();
    let existing_for_save = existing;
    save_btn.connect_clicked(move |_| {
        let oidx = or_c.selected() as usize;
        let fidx = fr_c.selected() as usize;
        let tidx = tr_c.selected() as usize;
        if let Some(opt) = opts_add.get(oidx)
            && let (Some(fc), Some(tc)) = (opt.choices.get(fidx), opt.choices.get(tidx))
        {
            if let Some(r) = c.state.borrow_mut().config.session_rules.get_mut(&sname) {
                // If editing and option or from_id changed, remove the old entry cleanly.
                if let Some((old_oid, old_from, _)) = &existing_for_save
                    && (old_oid != &opt.id || old_from != &fc.id)
                {
                    let empty_after = if let Some(m) = r.remap.get_mut(old_oid) {
                        m.remove(old_from);
                        m.is_empty()
                    } else {
                        false
                    };
                    if empty_after {
                        r.remap.remove(old_oid);
                    }
                }
                r.remap
                    .entry(opt.id.clone())
                    .or_default()
                    .insert(fc.id.clone(), tc.id.clone());
            }
            ds.close();
            c.mark_dirty();
            c.rebuild_current_view();
            c.toast(&format!(
                "{} remap: {} → {}",
                if is_edit { "Updated" } else { "Added" },
                fc.id,
                tc.id
            ));
        }
    });

    dialog.present(Some(&ctrl.window));
}
