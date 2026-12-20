use std::cell::RefCell;
use std::rc::Rc;

use adw::prelude::*;
use gamerun_core::config::{
    ChoiceDef, Config, InjectArgs, OptionDef, OptionKind, OverrideValue, Slot,
};
use gtk::glib;
use gtk4 as gtk;
use libadwaita as adw;

use crate::sidebar;
use crate::state::AppController;
use crate::style::{
    WidePreferencesPage, build_clean_combo_row, build_env_map_expander, build_token_list_expander,
    esc, make_icon_label_button, make_pill,
};

pub fn build(ctrl: &Rc<AppController>) -> gtk::Widget {
    let page = WidePreferencesPage::new();

    // Header action group with prominent "+ New Option" button
    let top_group = adw::PreferencesGroup::builder()
        .title("Option Catalog")
        .description(
            "Define toggles, choices, wrappers, environment variables, and CLI flags. Use ↑ / ↓ to reorder launch execution within each group.",
        )
        .build();

    let new_btn = make_icon_label_button("list-add-symbolic", "New Option");
    new_btn.add_css_class("suggested-action");
    new_btn.set_valign(gtk::Align::Center);
    {
        let c = ctrl.clone();
        new_btn.connect_clicked(move |_| {
            let new_opt = {
                let st = c.state.borrow();
                let mut idx = st.config.options.len() + 1;
                let mut id = format!("option-{idx}");
                while st.config.find_option(&id).is_some() {
                    idx += 1;
                    id = format!("option-{idx}");
                }
                OptionDef::new_toggle(&id, "New Option", "General")
            };
            show_option_editor_dialog(&c, new_opt, true);
        });
    }
    top_group.set_header_suffix(Some(&new_btn));

    let grouped = ctrl.state.borrow().grouped_options();

    if grouped.is_empty() {
        let empty_row = adw::ActionRow::builder()
            .title("No options defined yet")
            .subtitle(
                "Click \"New Option\" to add your first wrapper, toggle, choice, or environment flag.",
            )
            .build();
        empty_row.set_sensitive(false);
        top_group.add(&empty_row);
        page.add(&top_group);
        return page.upcast();
    }

    page.add(&top_group);

    for (group_name, opts) in grouped {
        let group = adw::PreferencesGroup::builder()
            .title(esc(&group_name))
            .build();

        let group_len = opts.len();
        for (pos_in_group, (_, opt)) in opts.into_iter().enumerate() {
            let title_markup = format!(
                "{}  <span size=\"small\" alpha=\"55%\">{}</span>",
                esc(&opt.name),
                esc(&opt.id)
            );

            let row = adw::ActionRow::builder()
                .title(title_markup)
                .title_lines(2)
                .subtitle_lines(2)
                .activatable(true)
                .build();
            if let Some(desc) = opt.description.as_deref().filter(|s| !s.trim().is_empty()) {
                row.set_subtitle(&esc(desc));
            }

            if !opt.when_session.is_empty() {
                row.add_suffix(&make_pill(&opt.when_session.join(", "), None));
            }

            let kind_str = match opt.kind {
                OptionKind::Toggle => "Toggle",
                OptionKind::Choice => "Choice",
            };
            row.add_suffix(&make_pill(kind_str, Some("gamerun-pill-accent")));

            let display_slot = opt
                .slot
                .or_else(|| {
                    opt.choices
                        .iter()
                        .find_map(|c| c.slot.filter(|s| *s != Slot::Env))
                })
                .unwrap_or(Slot::Env);
            row.add_suffix(&make_pill(display_slot.label(), None));

            // Physical Up/Down reorder buttons when group has multiple options
            if group_len > 1 {
                let up_btn = gtk::Button::builder()
                    .icon_name("go-up-symbolic")
                    .tooltip_text("Move earlier")
                    .valign(gtk::Align::Center)
                    .css_classes(["flat"])
                    .sensitive(pos_in_group > 0)
                    .build();
                {
                    let c = ctrl.clone();
                    let gname = group_name.clone();
                    let oid = opt.id.clone();
                    up_btn.connect_clicked(move |_| {
                        if move_option_in_group(&mut c.state.borrow_mut().config, &gname, &oid, -1)
                        {
                            c.mark_dirty();
                            let c2 = c.clone();
                            glib::idle_add_local_once(move || c2.rebuild_current_view());
                        }
                    });
                }

                let down_btn = gtk::Button::builder()
                    .icon_name("go-down-symbolic")
                    .tooltip_text("Move later")
                    .valign(gtk::Align::Center)
                    .css_classes(["flat"])
                    .sensitive(pos_in_group + 1 < group_len)
                    .build();
                {
                    let c = ctrl.clone();
                    let gname = group_name.clone();
                    let oid = opt.id.clone();
                    down_btn.connect_clicked(move |_| {
                        if move_option_in_group(&mut c.state.borrow_mut().config, &gname, &oid, 1) {
                            c.mark_dirty();
                            let c2 = c.clone();
                            glib::idle_add_local_once(move || c2.rebuild_current_view());
                        }
                    });
                }

                row.add_suffix(&up_btn);
                row.add_suffix(&down_btn);
            }

            let edit_btn = gtk::Button::builder()
                .icon_name("document-edit-symbolic")
                .tooltip_text("Edit option")
                .valign(gtk::Align::Center)
                .css_classes(["flat"])
                .build();
            let del_btn = gtk::Button::builder()
                .icon_name("user-trash-symbolic")
                .tooltip_text("Delete option")
                .valign(gtk::Align::Center)
                .css_classes(["flat"])
                .build();

            {
                let c = ctrl.clone();
                let o = opt.clone();
                edit_btn.connect_clicked(move |_| show_option_editor_dialog(&c, o.clone(), false));
            }
            {
                let c = ctrl.clone();
                let o = opt.clone();
                row.connect_activated(move |_| show_option_editor_dialog(&c, o.clone(), false));
            }
            {
                let c = ctrl.clone();
                let oid = opt.id.clone();
                let oname = opt.name.clone();
                del_btn.connect_clicked(move |_| show_delete_option_alert(&c, &oid, &oname));
            }

            row.add_suffix(&edit_btn);
            row.add_suffix(&del_btn);
            group.add(&row);
        }

        page.add(&group);
    }

    page.upcast()
}

fn norm_group(g: &str) -> &str {
    if g.trim().is_empty() { "General" } else { g }
}

/// Moves `option_id` up (`delta = -1`) or down (`delta = 1`) within `group_name`,
/// rewriting clean sequential `priority` values (`0, 10, 20, ...`) and keeping `config.options`
/// in matching order so the launch pipeline immediately reflects the visual order.
fn move_option_in_group(
    config: &mut Config,
    group_name: &str,
    option_id: &str,
    delta: isize,
) -> bool {
    // Collect indices in `config.options` belonging to this group, sorted by current display order.
    let mut group_entries: Vec<(usize, i32, String)> = config
        .options
        .iter()
        .enumerate()
        .filter(|(_, o)| norm_group(&o.group) == group_name)
        .map(|(idx, o)| (idx, o.priority, o.id.clone()))
        .collect();
    group_entries.sort_by_key(|(idx, prio, _)| (*prio, *idx));

    let Some(cur_pos) = group_entries.iter().position(|(_, _, id)| id == option_id) else {
        return false;
    };
    let target_pos = cur_pos as isize + delta;
    if target_pos < 0 || (target_pos as usize) >= group_entries.len() {
        return false;
    }
    let target_pos = target_pos as usize;

    // Swap in display order and extract the new ordered IDs.
    group_entries.swap(cur_pos, target_pos);
    let ordered_ids: Vec<String> = group_entries.into_iter().map(|(_, _, id)| id).collect();

    // Update priorities sequentially (0, 10, 20, ...) and place the group's options into their
    // existing slots in `config.options` in the new order.
    let slot_indices: Vec<usize> = config
        .options
        .iter()
        .enumerate()
        .filter(|(_, o)| norm_group(&o.group) == group_name)
        .map(|(idx, _)| idx)
        .collect();

    let mut reordered_opts: Vec<OptionDef> = Vec::with_capacity(ordered_ids.len());
    for (rank, id) in ordered_ids.iter().enumerate() {
        if let Some(mut opt) = config.find_option(id).cloned() {
            opt.priority = (rank as i32) * 10;
            reordered_opts.push(opt);
        }
    }

    if slot_indices.len() == reordered_opts.len() {
        for (slot_idx, opt) in slot_indices.into_iter().zip(reordered_opts) {
            config.options[slot_idx] = opt;
        }
        true
    } else {
        false
    }
}

fn next_priority_for_group(config: &Config, group: &str) -> i32 {
    let target = if group.trim().is_empty() {
        "General"
    } else {
        group.trim()
    };
    config
        .options
        .iter()
        .filter(|o| {
            let g = if o.group.trim().is_empty() {
                "General"
            } else {
                o.group.trim()
            };
            g == target
        })
        .map(|o| o.priority)
        .max()
        .map(|m| m + 10)
        .unwrap_or(0)
}

fn show_delete_option_alert(ctrl: &Rc<AppController>, option_id: &str, option_name: &str) {
    let refs = ctrl
        .state
        .borrow()
        .config
        .count_option_references(option_id);
    let body = if refs.total() > 0 {
        format!(
            "\"{option_name}\" ({option_id}) is referenced by {} preset(s), {} game(s), {} session rule(s), and {} inject target(s).\n\nDeleting it will clean up all orphan references.",
            refs.presets, refs.games, refs.session_rules, refs.inject_targets
        )
    } else {
        format!("Delete option \"{option_name}\" ({option_id})? No presets or games reference it.")
    };

    let alert = adw::AlertDialog::builder()
        .heading("Delete Option?")
        .body(&body)
        .default_response("cancel")
        .close_response("cancel")
        .build();
    alert.add_response("cancel", "Cancel");
    alert.add_response("delete", "Delete & Clean Up");
    alert.set_response_appearance("delete", adw::ResponseAppearance::Destructive);

    let c = ctrl.clone();
    let oid = option_id.to_string();
    alert.connect_response(None, move |_, resp| {
        if resp == "delete" {
            c.state.borrow_mut().config.delete_option_and_cleanup(&oid);
            c.mark_dirty();
            sidebar::rebuild_games_list(&c);
            c.rebuild_current_view();
            c.toast(&format!("Deleted option '{oid}'"));
        }
    });
    alert.present(Some(&ctrl.window));
}

fn show_option_editor_dialog(ctrl: &Rc<AppController>, initial: OptionDef, is_new: bool) {
    let dialog = adw::Dialog::builder()
        .title(if is_new { "New Option" } else { "Edit Option" })
        .content_width(640)
        .content_height(680)
        .build();

    let toolbar = adw::ToolbarView::new();
    let header = adw::HeaderBar::builder()
        .show_start_title_buttons(false)
        .show_end_title_buttons(false)
        .build();
    let cancel_btn = gtk::Button::with_label("Cancel");
    let save_btn = gtk::Button::builder()
        .label(if is_new {
            "Create Option"
        } else {
            "Save Option"
        })
        .css_classes(["suggested-action"])
        .build();
    header.pack_start(&cancel_btn);
    header.pack_end(&save_btn);
    toolbar.add_top_bar(&header);

    let original_id = initial.id.clone();
    let draft = Rc::new(RefCell::new(initial));
    let content_bin = adw::Bin::new();
    let error_banner = adw::Banner::builder().revealed(false).build();

    let wrapper = gtk::Box::new(gtk::Orientation::Vertical, 0);
    wrapper.append(&error_banner);
    content_bin.set_vexpand(true);
    wrapper.append(&content_bin);
    toolbar.set_content(Some(&wrapper));
    dialog.set_child(Some(&toolbar));

    let (existing_groups, all_option_ids) = {
        let st = ctrl.state.borrow();
        (
            st.existing_groups(),
            st.config
                .options
                .iter()
                .map(|o| o.id.clone())
                .collect::<Vec<_>>(),
        )
    };

    type RebuildCallback = Rc<RefCell<Option<Rc<dyn Fn()>>>>;
    let rebuild_fn: RebuildCallback = Rc::new(RefCell::new(None));
    {
        let rebuild_cell = rebuild_fn.clone();
        let draft_rc = draft.clone();
        let bin_rc = content_bin.clone();
        let groups_rc = Rc::new(existing_groups);
        let all_ids_rc = Rc::new(all_option_ids);

        let func: Rc<dyn Fn()> = Rc::new(move || {
            let trigger_rebuild: Rc<dyn Fn()> = {
                let rc = rebuild_cell.clone();
                Rc::new(move || {
                    let rc2 = rc.clone();
                    glib::idle_add_local_once(move || {
                        if let Some(f) = rc2.borrow().as_ref().cloned() {
                            f();
                        }
                    });
                })
            };

            let page =
                build_option_editor_page(&draft_rc, &groups_rc, &all_ids_rc, trigger_rebuild);
            bin_rc.set_child(Some(&page));
        });

        *rebuild_fn.borrow_mut() = Some(func.clone());
        func();
    }

    let d_cancel = dialog.clone();
    cancel_btn.connect_clicked(move |_| {
        d_cancel.close();
    });

    let c = ctrl.clone();
    let d_save = dialog.clone();
    let draft_save = draft.clone();
    let err_b = error_banner.clone();
    save_btn.connect_clicked(move |_| {
        let mut opt = draft_save.borrow().clone();
        opt.id = opt.id.trim().to_string();
        opt.name = opt.name.trim().to_string();
        opt.group = opt.group.trim().to_string();

        if opt.id.is_empty() {
            err_b.set_title("Option ID cannot be empty.");
            err_b.set_revealed(true);
            return;
        }
        if opt.name.is_empty() {
            opt.name = opt.id.clone();
        }
        if opt.kind == OptionKind::Choice {
            if opt.choices.is_empty() {
                err_b.set_title("Choice options must have at least one choice.");
                err_b.set_revealed(true);
                return;
            }
            for ch in &mut opt.choices {
                ch.id = ch.id.trim().to_string();
                ch.label = ch.label.trim().to_string();
                if ch.id.is_empty() {
                    err_b.set_title("Choice ID cannot be empty.");
                    err_b.set_revealed(true);
                    return;
                }
                if ch.label.is_empty() {
                    ch.label = ch.id.clone();
                }
            }
            let valid_default = opt
                .global_default
                .as_choice()
                .is_some_and(|cid| opt.choices.iter().any(|c| c.id == cid));
            if !valid_default {
                opt.global_default = OverrideValue::Choice(opt.choices[0].id.clone());
            }
        }

        {
            let mut st = c.state.borrow_mut();
            if is_new {
                if st.config.find_option(&opt.id).is_some() {
                    err_b.set_title(&format!("Option ID '{}' already exists.", opt.id));
                    err_b.set_revealed(true);
                    return;
                }
                opt.priority = next_priority_for_group(&st.config, &opt.group);
                st.config.options.push(opt.clone());
            } else {
                if opt.id != original_id {
                    if st.config.find_option(&opt.id).is_some() {
                        err_b.set_title(&format!("Option ID '{}' already exists.", opt.id));
                        err_b.set_revealed(true);
                        return;
                    }
                    st.config.rename_option_id(&original_id, &opt.id);
                }
                if let Some(existing) = st.config.find_option_mut(&opt.id) {
                    *existing = opt.clone();
                }
            }
        }

        d_save.close();
        c.mark_dirty();
        c.rebuild_current_view();
        c.toast(if is_new {
            "Created option"
        } else {
            "Updated option"
        });
    });

    dialog.present(Some(&ctrl.window));
}

fn build_option_editor_page(
    draft: &Rc<RefCell<OptionDef>>,
    existing_groups: &[String],
    all_option_ids: &[String],
    trigger_rebuild: Rc<dyn Fn()>,
) -> adw::PreferencesPage {
    let snap = draft.borrow().clone();
    let page = adw::PreferencesPage::new();

    // 1. Identity & Metadata
    let meta_group = adw::PreferencesGroup::builder().title("General").build();

    let id_row = adw::EntryRow::builder()
        .title("Option ID")
        .text(&snap.id)
        .build();
    {
        let d = draft.clone();
        id_row.connect_changed(move |e| d.borrow_mut().id = e.text().to_string());
    }
    meta_group.add(&id_row);

    let name_row = adw::EntryRow::builder()
        .title("Display Name")
        .text(&snap.name)
        .build();
    {
        let d = draft.clone();
        name_row.connect_changed(move |e| d.borrow_mut().name = e.text().to_string());
    }
    meta_group.add(&name_row);

    let group_row = adw::EntryRow::builder()
        .title("Group")
        .text(&snap.group)
        .build();
    if !existing_groups.is_empty() {
        let mut group_items = vec!["Pick group...".to_string()];
        group_items.extend(existing_groups.iter().cloned());
        let refs: Vec<&str> = group_items.iter().map(String::as_str).collect();
        let dd = gtk::DropDown::new(Some(gtk::StringList::new(&refs)), gtk::Expression::NONE);
        dd.set_valign(gtk::Align::Center);
        let gr_clone = group_row.clone();
        let items_c = group_items.clone();
        dd.connect_selected_notify(move |drop_down| {
            let idx = drop_down.selected() as usize;
            if idx > 0
                && let Some(g) = items_c.get(idx)
            {
                gr_clone.set_text(g);
            }
        });
        group_row.add_suffix(&dd);
    }
    {
        let d = draft.clone();
        group_row.connect_changed(move |e| d.borrow_mut().group = e.text().to_string());
    }
    meta_group.add(&group_row);

    let desc_row = adw::EntryRow::builder()
        .title("Description")
        .text(snap.description.as_deref().unwrap_or(""))
        .build();
    {
        let d = draft.clone();
        desc_row.connect_changed(move |e| {
            let t = e.text().to_string();
            d.borrow_mut().description = if t.trim().is_empty() { None } else { Some(t) };
        });
    }
    meta_group.add(&desc_row);
    page.add(&meta_group);

    // 2. Pipeline & Behavior
    let beh_group = adw::PreferencesGroup::builder()
        .title("Pipeline & CLI")
        .build();

    let kind_model = gtk::StringList::new(&["Toggle", "Choice"]);
    let kind_row = adw::ComboRow::builder()
        .title("Kind")
        .model(&kind_model)
        .selected(match snap.kind {
            OptionKind::Toggle => 0,
            OptionKind::Choice => 1,
        })
        .build();
    {
        let d = draft.clone();
        let reb = trigger_rebuild.clone();
        kind_row.connect_selected_notify(move |combo| {
            let new_kind = if combo.selected() == 0 {
                OptionKind::Toggle
            } else {
                OptionKind::Choice
            };
            let changed = {
                let mut opt = d.borrow_mut();
                if opt.kind == new_kind {
                    false
                } else {
                    opt.kind = new_kind;
                    match new_kind {
                        OptionKind::Toggle => {
                            opt.global_default = OverrideValue::Bool(false);
                        }
                        OptionKind::Choice => {
                            if opt.choices.is_empty() {
                                opt.choices.push(ChoiceDef {
                                    id: "off".to_string(),
                                    label: "Disabled".to_string(),
                                    ..Default::default()
                                });
                            }
                            let first = opt.choices[0].id.clone();
                            opt.global_default = OverrideValue::Choice(first);
                        }
                    }
                    true
                }
            };
            if changed {
                reb();
            }
        });
    }
    beh_group.add(&kind_row);

    let session_row = adw::EntryRow::builder()
        .title("Active Sessions (blank = all)")
        .text(snap.when_session.join(", "))
        .build();
    {
        let d = draft.clone();
        session_row.connect_changed(move |e| {
            d.borrow_mut().when_session = e
                .text()
                .split(',')
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(ToOwned::to_owned)
                .collect();
        });
    }
    beh_group.add(&session_row);

    let flag_row = adw::EntryRow::builder()
        .title("CLI Flag")
        .text(snap.cli_flag.as_deref().unwrap_or(""))
        .build();
    {
        let d = draft.clone();
        flag_row.connect_changed(move |e| {
            let clean = e.text().trim().trim_start_matches('-').to_string();
            d.borrow_mut().cli_flag = if clean.is_empty() { None } else { Some(clean) };
        });
    }
    beh_group.add(&flag_row);

    let slot_row = make_option_slot_combo_row("Execution Slot", snap.slot.unwrap_or(Slot::Env), {
        let d = draft.clone();
        Rc::new(move |s| d.borrow_mut().slot = Some(s))
    });
    beh_group.add(&slot_row);

    // Global default control
    match snap.kind {
        OptionKind::Toggle => {
            let def_row = adw::SwitchRow::builder()
                .title("Global Default")
                .active(snap.global_default.as_bool().unwrap_or(false))
                .build();
            let d = draft.clone();
            def_row.connect_active_notify(move |sw| {
                d.borrow_mut().global_default = OverrideValue::Bool(sw.is_active());
            });
            beh_group.add(&def_row);
        }
        OptionKind::Choice => {
            let cids: Vec<String> = snap.choices.iter().map(|c| c.id.clone()).collect();
            let clabels: Vec<String> = snap
                .choices
                .iter()
                .map(|c| format!("{} ({})", c.label, c.id))
                .collect();
            let refs: Vec<&str> = clabels.iter().map(String::as_str).collect();
            let model = gtk::StringList::new(&refs);
            let cur = snap.global_default.as_choice().unwrap_or("");
            let sel = cids.iter().position(|id| id == cur).unwrap_or(0);
            let def_row = adw::ComboRow::builder()
                .title("Global Default Choice")
                .model(&model)
                .selected(sel as u32)
                .build();
            let d = draft.clone();
            def_row.connect_selected_notify(move |combo| {
                let idx = combo.selected() as usize;
                if let Some(cid) = cids.get(idx) {
                    d.borrow_mut().global_default = OverrideValue::Choice(cid.clone());
                }
            });
            beh_group.add(&def_row);
        }
    }

    page.add(&beh_group);

    // 3. Kind-specific payload
    match snap.kind {
        OptionKind::Toggle => {
            let payload_group = adw::PreferencesGroup::builder()
                .title("Arguments, Environment & Injection")
                .description(
                    "Placeholders supported in arguments: {home}, {monitor_hz}, {injected_args}",
                )
                .build();

            payload_group.add(&build_token_list_expander(
                "On Arguments",
                "Tokens emitted when enabled",
                "wrapper-bin, --hz, {monitor_hz}, {injected_args}",
                &snap.on_args,
                {
                    let d = draft.clone();
                    Rc::new(move |v| d.borrow_mut().on_args = v)
                },
                trigger_rebuild.clone(),
            ));

            payload_group.add(&build_token_list_expander(
                "Off Arguments",
                "Optional tokens emitted when disabled",
                "--disable-flag",
                &snap.off_args,
                {
                    let d = draft.clone();
                    Rc::new(move |v| d.borrow_mut().off_args = v)
                },
                trigger_rebuild.clone(),
            ));

            payload_group.add(&build_env_map_expander(
                "On Environment",
                "Exported when enabled",
                &snap.on_env,
                {
                    let d = draft.clone();
                    Rc::new(move |m| d.borrow_mut().on_env = m)
                },
                trigger_rebuild.clone(),
            ));

            payload_group.add(&build_env_map_expander(
                "Off Environment",
                "Exported when disabled",
                &snap.off_env,
                {
                    let d = draft.clone();
                    Rc::new(move |m| d.borrow_mut().off_env = m)
                },
                trigger_rebuild.clone(),
            ));

            payload_group.add(&build_inject_args_expander(
                "Inject Arguments",
                &snap.inject_args,
                all_option_ids,
                &snap.id,
                {
                    let d = draft.clone();
                    Rc::new(move |inj| d.borrow_mut().inject_args = inj)
                },
                trigger_rebuild.clone(),
            ));

            page.add(&payload_group);
        }
        OptionKind::Choice => {
            let choices_group = adw::PreferencesGroup::builder()
                .title("Choices")
                .description(
                    "Define each selectable choice, its optional CLI flag, slot, arguments, environment, and injected arguments.",
                )
                .build();

            let add_choice_btn = make_icon_label_button("list-add-symbolic", "Add Choice");
            add_choice_btn.add_css_class("flat");
            add_choice_btn.set_valign(gtk::Align::Center);
            {
                let d = draft.clone();
                let reb = trigger_rebuild.clone();
                add_choice_btn.connect_clicked(move |_| {
                    {
                        let mut opt = d.borrow_mut();
                        let n = opt.choices.len() + 1;
                        opt.choices.push(ChoiceDef {
                            id: format!("choice_{n}"),
                            label: format!("Choice {n}"),
                            ..Default::default()
                        });
                    }
                    reb();
                });
            }
            choices_group.set_header_suffix(Some(&add_choice_btn));

            let clen = snap.choices.len();
            for (idx, choice) in snap.choices.iter().enumerate() {
                let mut sub = choice.id.clone();
                if let Some(cf) = choice.cli_flag.as_deref().filter(|s| !s.is_empty()) {
                    sub.push_str(&format!(" · --{}", cf.trim_start_matches('-')));
                }
                let exp = adw::ExpanderRow::builder()
                    .title(esc(&format!("#{} {}", idx + 1, choice.label)))
                    .subtitle(esc(&sub))
                    .build();

                if idx > 0 {
                    let up_btn = gtk::Button::builder()
                        .icon_name("go-up-symbolic")
                        .tooltip_text("Move choice up")
                        .valign(gtk::Align::Center)
                        .css_classes(["flat"])
                        .build();
                    let d = draft.clone();
                    let reb = trigger_rebuild.clone();
                    up_btn.connect_clicked(move |_| {
                        {
                            let mut opt = d.borrow_mut();
                            if idx < opt.choices.len() && idx > 0 {
                                opt.choices.swap(idx - 1, idx);
                            }
                        }
                        reb();
                    });
                    exp.add_suffix(&up_btn);
                }

                if idx + 1 < clen {
                    let dn_btn = gtk::Button::builder()
                        .icon_name("go-down-symbolic")
                        .tooltip_text("Move choice down")
                        .valign(gtk::Align::Center)
                        .css_classes(["flat"])
                        .build();
                    let d = draft.clone();
                    let reb = trigger_rebuild.clone();
                    dn_btn.connect_clicked(move |_| {
                        {
                            let mut opt = d.borrow_mut();
                            if idx + 1 < opt.choices.len() {
                                opt.choices.swap(idx, idx + 1);
                            }
                        }
                        reb();
                    });
                    exp.add_suffix(&dn_btn);
                }

                if clen > 1 {
                    let del_btn = gtk::Button::builder()
                        .icon_name("user-trash-symbolic")
                        .tooltip_text("Remove choice")
                        .valign(gtk::Align::Center)
                        .css_classes(["flat"])
                        .build();
                    let d = draft.clone();
                    let reb = trigger_rebuild.clone();
                    del_btn.connect_clicked(move |_| {
                        {
                            let mut opt = d.borrow_mut();
                            if idx < opt.choices.len() {
                                opt.choices.remove(idx);
                            }
                        }
                        reb();
                    });
                    exp.add_suffix(&del_btn);
                }

                let cid_row = adw::EntryRow::builder()
                    .title("Choice ID")
                    .text(&choice.id)
                    .build();
                {
                    let d = draft.clone();
                    cid_row.connect_changed(move |e| {
                        if let Some(c) = d.borrow_mut().choices.get_mut(idx) {
                            c.id = e.text().to_string();
                        }
                    });
                }
                exp.add_row(&cid_row);

                let clbl_row = adw::EntryRow::builder()
                    .title("Label")
                    .text(&choice.label)
                    .build();
                {
                    let d = draft.clone();
                    clbl_row.connect_changed(move |e| {
                        if let Some(c) = d.borrow_mut().choices.get_mut(idx) {
                            c.label = e.text().to_string();
                        }
                    });
                }
                exp.add_row(&clbl_row);

                let cflag_row = adw::EntryRow::builder()
                    .title("CLI Flag")
                    .text(choice.cli_flag.as_deref().unwrap_or(""))
                    .build();
                {
                    let d = draft.clone();
                    cflag_row.connect_changed(move |e| {
                        let clean = e.text().trim().trim_start_matches('-').to_string();
                        if let Some(c) = d.borrow_mut().choices.get_mut(idx) {
                            c.cli_flag = if clean.is_empty() { None } else { Some(clean) };
                        }
                    });
                }
                exp.add_row(&cflag_row);

                let cslot_row =
                    make_choice_slot_override_combo_row("Slot Override", choice.slot, {
                        let d = draft.clone();
                        Rc::new(move |s| {
                            if let Some(c) = d.borrow_mut().choices.get_mut(idx) {
                                c.slot = s;
                            }
                        })
                    });
                exp.add_row(&cslot_row);

                let args_row = adw::EntryRow::builder()
                    .title("Arguments (space-separated)")
                    .text(choice.args.join(" "))
                    .build();
                {
                    let d = draft.clone();
                    args_row.connect_changed(move |e| {
                        if let Some(c) = d.borrow_mut().choices.get_mut(idx) {
                            c.args = e.text().split_whitespace().map(ToOwned::to_owned).collect();
                        }
                    });
                }
                exp.add_row(&args_row);

                let env_str = choice
                    .env
                    .iter()
                    .map(|(k, v)| format!("{k}={v}"))
                    .collect::<Vec<_>>()
                    .join(", ");
                let env_row = adw::EntryRow::builder()
                    .title("Environment (KEY=VAL, comma-separated)")
                    .text(&env_str)
                    .build();
                {
                    let d = draft.clone();
                    env_row.connect_changed(move |e| {
                        let mut map = std::collections::BTreeMap::new();
                        for part in e.text().split(',') {
                            if let Some((k, v)) = part.split_once('=') {
                                let k = k.trim();
                                if !k.is_empty() {
                                    map.insert(k.to_string(), v.trim().to_string());
                                }
                            }
                        }
                        if let Some(c) = d.borrow_mut().choices.get_mut(idx) {
                            c.env = map;
                        }
                    });
                }
                exp.add_row(&env_row);

                // Inject target + args for choice
                let mut target_items = vec!["None".to_string()];
                for oid in all_option_ids {
                    if oid != &snap.id {
                        target_items.push(oid.clone());
                    }
                }
                let t_refs: Vec<&str> = target_items.iter().map(String::as_str).collect();
                let cur_target = choice
                    .inject_args
                    .as_ref()
                    .map(|i| i.target.as_str())
                    .unwrap_or("");
                let sel_t = target_items
                    .iter()
                    .position(|id| id == cur_target)
                    .unwrap_or(0);
                let inj_target_row = adw::ComboRow::builder()
                    .title("Inject Target")
                    .model(&gtk::StringList::new(&t_refs))
                    .selected(sel_t as u32)
                    .build();
                {
                    let d = draft.clone();
                    let items = target_items.clone();
                    inj_target_row.connect_selected_notify(move |combo| {
                        let sel = combo.selected() as usize;
                        if let Some(c) = d.borrow_mut().choices.get_mut(idx) {
                            if sel == 0 {
                                c.inject_args = None;
                            } else if let Some(target) = items.get(sel) {
                                let existing_args = c
                                    .inject_args
                                    .as_ref()
                                    .map(|i| i.args.clone())
                                    .unwrap_or_default();
                                c.inject_args = Some(InjectArgs {
                                    target: target.clone(),
                                    args: existing_args,
                                });
                            }
                        }
                    });
                }
                exp.add_row(&inj_target_row);

                let cur_inj_args = choice
                    .inject_args
                    .as_ref()
                    .map(|i| i.args.join(" "))
                    .unwrap_or_default();
                let inj_args_row = adw::EntryRow::builder()
                    .title("Injected Arguments (space-separated)")
                    .text(&cur_inj_args)
                    .build();
                {
                    let d = draft.clone();
                    inj_args_row.connect_changed(move |e| {
                        let toks: Vec<String> =
                            e.text().split_whitespace().map(ToOwned::to_owned).collect();
                        if let Some(c) = d.borrow_mut().choices.get_mut(idx)
                            && let Some(inj) = c.inject_args.as_mut()
                        {
                            inj.args = toks;
                        }
                    });
                }
                exp.add_row(&inj_args_row);

                choices_group.add(&exp);
            }

            page.add(&choices_group);
        }
    }

    page
}

fn make_option_slot_combo_row(
    title: &str,
    current: Slot,
    on_change: Rc<dyn Fn(Slot)>,
) -> adw::ComboRow {
    let labels: Vec<String> = Slot::ALL
        .iter()
        .map(|s| s.display_name().to_string())
        .collect();
    let sel = Slot::ALL.iter().position(|s| *s == current).unwrap_or(2) as u32;
    let row = build_clean_combo_row(title, None, &labels, sel);
    row.connect_selected_notify(move |combo| {
        let idx = combo.selected() as usize;
        if let Some(&slot) = Slot::ALL.get(idx) {
            on_change(slot);
        }
    });
    row
}

fn make_choice_slot_override_combo_row(
    title: &str,
    current: Option<Slot>,
    on_change: Rc<dyn Fn(Option<Slot>)>,
) -> adw::ComboRow {
    let mut labels = vec!["Inherit Option Slot".to_string()];
    labels.extend(Slot::ALL.iter().map(|s| s.display_name().to_string()));
    let sel = match current {
        None => 0,
        Some(s) => Slot::ALL
            .iter()
            .position(|x| *x == s)
            .map(|i| (i + 1) as u32)
            .unwrap_or(0),
    };
    let row = build_clean_combo_row(title, None, &labels, sel);
    row.connect_selected_notify(move |combo| {
        let idx = combo.selected() as usize;
        let slot = if idx == 0 {
            None
        } else {
            Slot::ALL.get(idx - 1).copied()
        };
        on_change(slot);
    });
    row
}

fn build_inject_args_expander(
    title: &str,
    current: &Option<InjectArgs>,
    all_option_ids: &[String],
    self_id: &str,
    on_change: Rc<dyn Fn(Option<InjectArgs>)>,
    on_rebuild: Rc<dyn Fn()>,
) -> adw::ExpanderRow {
    let state = Rc::new(RefCell::new(current.clone()));
    let subtitle = match current {
        Some(inj) if !inj.target.is_empty() => format!("Injects into {}", inj.target),
        _ => "Disabled".to_string(),
    };
    let exp = adw::ExpanderRow::builder()
        .title(esc(title))
        .subtitle(esc(&subtitle))
        .expanded(current.is_some())
        .build();

    let mut target_items = vec!["Disabled".to_string()];
    for oid in all_option_ids {
        if oid != self_id {
            target_items.push(oid.clone());
        }
    }
    let refs: Vec<&str> = target_items.iter().map(String::as_str).collect();
    let cur_t = current.as_ref().map(|i| i.target.as_str()).unwrap_or("");
    let sel = target_items.iter().position(|t| t == cur_t).unwrap_or(0);

    let target_row = adw::ComboRow::builder()
        .title("Target Option")
        .model(&gtk::StringList::new(&refs))
        .selected(sel as u32)
        .build();
    {
        let st = state.clone();
        let cb = on_change.clone();
        let reb = on_rebuild.clone();
        let items = target_items.clone();
        target_row.connect_selected_notify(move |combo| {
            let idx = combo.selected() as usize;
            let next = if idx == 0 {
                None
            } else {
                let target = items.get(idx).cloned().unwrap_or_default();
                let args = st
                    .borrow()
                    .as_ref()
                    .map(|i| i.args.clone())
                    .unwrap_or_default();
                Some(InjectArgs { target, args })
            };
            *st.borrow_mut() = next.clone();
            cb(next);
            reb();
        });
    }
    exp.add_row(&target_row);

    if let Some(inj) = current {
        let args_row = adw::EntryRow::builder()
            .title("Injected Arguments (space-separated)")
            .text(inj.args.join(" "))
            .build();
        let st = state.clone();
        let cb = on_change.clone();
        args_row.connect_changed(move |e| {
            let toks: Vec<String> = e.text().split_whitespace().map(ToOwned::to_owned).collect();
            let next = {
                let mut cur = st.borrow_mut();
                if let Some(i) = cur.as_mut() {
                    i.args = toks;
                }
                cur.clone()
            };
            cb(next);
        });
        exp.add_row(&args_row);
    }

    exp
}
