use std::cell::Cell;
use std::path::PathBuf;
use std::rc::Rc;

use adw::prelude::*;
use gamerun_core::config::{Config, GameConfig, backups_dir, sanitize_slug};
use gamerun_core::launchers::steam::{apply_gamerun_launch_options, is_steam_running};
use gamerun_core::launchers::{LauncherKind, discover_all_games};
use gtk::gio;
use gtk::glib;
use gtk4 as gtk;
use libadwaita as adw;

use crate::preview;
use crate::sidebar;
use crate::state::{ActiveView, AppController};
use crate::style::esc;

pub fn show_add_custom_game_dialog(ctrl: &Rc<AppController>) {
    let dialog = adw::Dialog::builder()
        .title("Add Custom Game")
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
    let group = adw::PreferencesGroup::builder()
        .description(
            "Create a custom:<slug> profile for Lutris, Bottles, emulators, or native binaries.",
        )
        .build();

    let name_row = adw::EntryRow::builder().title("Display Name").build();
    let slug_row = adw::EntryRow::builder()
        .title("Slug (custom:<slug>)")
        .build();
    let error_lbl = gtk::Label::builder()
        .xalign(0.0)
        .visible(false)
        .margin_top(6)
        .css_classes(["error"])
        .build();

    group.add(&name_row);
    group.add(&slug_row);
    page.add(&group);

    let wrapper = gtk::Box::new(gtk::Orientation::Vertical, 0);
    wrapper.append(&page);
    error_lbl.set_margin_start(16);
    error_lbl.set_margin_end(16);
    error_lbl.set_margin_bottom(12);
    wrapper.append(&error_lbl);

    toolbar.set_content(Some(&wrapper));
    dialog.set_child(Some(&toolbar));

    let slug_manual = Rc::new(Cell::new(false));
    let suppress_slug = Rc::new(Cell::new(false));

    {
        let slug_row = slug_row.clone();
        let slug_manual = slug_manual.clone();
        let suppress_slug = suppress_slug.clone();
        let create_btn = create_btn.clone();
        name_row.connect_changed(move |nr| {
            if !slug_manual.get() {
                let s = sanitize_slug(&nr.text());
                suppress_slug.set(true);
                slug_row.set_text(&s);
                suppress_slug.set(false);
                create_btn.set_sensitive(!s.is_empty());
            }
        });
    }
    {
        let slug_manual = slug_manual.clone();
        let suppress_slug = suppress_slug.clone();
        let create_btn = create_btn.clone();
        let error_lbl = error_lbl.clone();
        slug_row.connect_changed(move |sr| {
            if !suppress_slug.get() {
                slug_manual.set(true);
            }
            let s = sanitize_slug(&sr.text());
            create_btn.set_sensitive(!s.is_empty());
            error_lbl.set_visible(false);
        });
    }

    let d_cancel = dialog.clone();
    cancel_btn.connect_clicked(move |_| {
        d_cancel.close();
    });

    let c = ctrl.clone();
    let d_create = dialog.clone();
    let name_c = name_row.clone();
    let slug_c = slug_row.clone();
    let err_c = error_lbl.clone();
    create_btn.connect_clicked(move |_| {
        let slug = sanitize_slug(&slug_c.text());
        if slug.is_empty() {
            err_c.set_label("Slug must contain at least one letter or digit.");
            err_c.set_visible(true);
            return;
        }
        let key = format!("custom:{slug}");
        {
            let mut st = c.state.borrow_mut();
            if st.config.games.contains_key(&key) {
                err_c.set_label(&format!("Entry '{key}' already exists."));
                err_c.set_visible(true);
                return;
            }
            let display_name = name_c.text().trim().to_string();
            let mut gc = GameConfig::default();
            if !display_name.is_empty() {
                gc.name = Some(display_name);
            }
            st.config.games.insert(key.clone(), gc);
        }
        d_create.close();
        c.mark_dirty();
        c.refresh_libraries(false);
        c.navigate_to(ActiveView::Game(key.clone()));
        c.toast(&format!("Created {key}"));
    });

    dialog.present(Some(&ctrl.window));
}

pub fn show_steam_running_alert(ctrl: &Rc<AppController>) {
    let alert = adw::AlertDialog::builder()
        .heading("Steam Is Running")
        .body("Close Steam completely before modifying localconfig.vdf, otherwise Steam will overwrite your changes when it exits.")
        .default_response("ok")
        .close_response("ok")
        .build();
    alert.add_response("ok", "Got It");
    alert.present(Some(&ctrl.window));
}

pub fn apply_steam_single(ctrl: &Rc<AppController>, app_id: &str) {
    if is_steam_running() {
        show_steam_running_alert(ctrl);
        return;
    }

    let (steam_root, uid) = {
        let st = ctrl.state.borrow();
        (
            st.discovery.steam_root.clone(),
            st.discovery.selected_steam_user_id.clone(),
        )
    };

    let Some(steam_root) = steam_root else {
        ctrl.toast("Steam root not detected");
        return;
    };
    let Some(uid) = uid else {
        ctrl.toast("No Steam user ID found in userdata/");
        return;
    };

    match apply_gamerun_launch_options(&steam_root, &uid, &[app_id.to_string()], &backups_dir()) {
        Ok(res) => {
            ctrl.refresh_libraries(false);
            ctrl.toast(&format!(
                "Applied gamerun %command% (backup: {})",
                res.backup_path
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or("saved")
            ));
        }
        Err(err) => {
            ctrl.toast(&err.to_string());
        }
    }
}

pub fn show_steam_bulk_apply_dialog(ctrl: &Rc<AppController>) {
    if is_steam_running() {
        show_steam_running_alert(ctrl);
        return;
    }

    let (steam_root, uid, targets) = {
        let st = ctrl.state.borrow();
        let targets: Vec<(String, String)> = st
            .discovery
            .games
            .iter()
            .filter(|g| g.launcher == LauncherKind::Steam && !g.is_tool)
            .filter(|g| {
                g.existing_launch_options
                    .as_deref()
                    .is_none_or(|lo| lo.trim().is_empty())
            })
            .map(|g| (g.raw_id.clone(), g.name.clone()))
            .collect();
        (
            st.discovery.steam_root.clone(),
            st.discovery.selected_steam_user_id.clone(),
            targets,
        )
    };

    let (Some(steam_root), Some(uid)) = (steam_root, uid) else {
        ctrl.toast("Steam installation or userdata/ not found");
        return;
    };

    if targets.is_empty() {
        let alert = adw::AlertDialog::builder()
            .heading("All Steam Games Configured")
            .body("Every installed Steam game already has LaunchOptions set.")
            .default_response("ok")
            .close_response("ok")
            .build();
        alert.add_response("ok", "OK");
        alert.present(Some(&ctrl.window));
        return;
    }

    let dialog = adw::Dialog::builder()
        .title("Apply to Unconfigured Steam Games")
        .content_width(480)
        .content_height(420)
        .build();

    let toolbar = adw::ToolbarView::new();
    let header = adw::HeaderBar::builder()
        .show_start_title_buttons(false)
        .show_end_title_buttons(false)
        .build();
    let cancel_btn = gtk::Button::with_label("Cancel");
    let apply_btn = gtk::Button::builder()
        .label(format!("Apply to {} Games", targets.len()))
        .css_classes(["suggested-action"])
        .build();
    header.pack_start(&cancel_btn);
    header.pack_end(&apply_btn);
    toolbar.add_top_bar(&header);

    let page = adw::PreferencesPage::new();
    let group = adw::PreferencesGroup::builder()
        .title(format!("Steam User {uid}"))
        .description(esc(&format!(
            "Sets LaunchOptions to `gamerun %command%` for {} game(s) with empty LaunchOptions. A timestamped backup will be saved to {} first.",
            targets.len(),
            backups_dir().display()
        )))
        .build();

    for (app_id, name) in &targets {
        let row = adw::ActionRow::builder()
            .title(esc(name))
            .subtitle(format!("steam:{app_id}"))
            .build();
        group.add(&row);
    }
    page.add(&group);
    toolbar.set_content(Some(&page));
    dialog.set_child(Some(&toolbar));

    let d_cancel = dialog.clone();
    cancel_btn.connect_clicked(move |_| {
        d_cancel.close();
    });

    let c = ctrl.clone();
    let d_apply = dialog.clone();
    apply_btn.connect_clicked(move |_| {
        if is_steam_running() {
            d_apply.close();
            show_steam_running_alert(&c);
            return;
        }
        let app_ids: Vec<String> = targets.iter().map(|(id, _)| id.clone()).collect();
        match apply_gamerun_launch_options(&steam_root, &uid, &app_ids, &backups_dir()) {
            Ok(res) => {
                d_apply.close();
                c.refresh_libraries(false);
                sidebar::rebuild_games_list(&c);
                c.toast(&format!(
                    "Updated {} Steam games (backup saved)",
                    res.patched_count
                ));
            }
            Err(err) => {
                d_apply.close();
                c.toast(&err.to_string());
            }
        }
    });

    dialog.present(Some(&ctrl.window));
}

fn backup_timestamp() -> String {
    glib::DateTime::now_local()
        .ok()
        .and_then(|dt| dt.format("%Y%m%d-%H%M%S").ok())
        .map(|s| s.to_string())
        .unwrap_or_else(|| "backup".to_string())
}

fn make_toml_file_filters() -> (gio::ListStore, gtk::FileFilter) {
    let toml_filter = gtk::FileFilter::new();
    toml_filter.set_name(Some("TOML backup files (*.toml)"));
    toml_filter.add_suffix("toml");

    let all_filter = gtk::FileFilter::new();
    all_filter.set_name(Some("All files"));
    all_filter.add_pattern("*");

    let filters = gio::ListStore::new::<gtk::FileFilter>();
    filters.append(&toml_filter);
    filters.append(&all_filter);
    (filters, toml_filter)
}

fn show_error_alert(ctrl: &Rc<AppController>, heading: &str, body: &str) {
    let alert = adw::AlertDialog::builder()
        .heading(heading)
        .body(body)
        .default_response("ok")
        .close_response("ok")
        .build();
    alert.add_response("ok", "OK");
    alert.present(Some(&ctrl.window));
}

pub fn show_export_backup_dialog(ctrl: &Rc<AppController>) {
    let (filters, toml_filter) = make_toml_file_filters();
    let initial_name = format!("gamerun-backup-{}.toml", backup_timestamp());

    let dialog = gtk::FileDialog::builder()
        .title("Export Configuration Backup")
        .modal(true)
        .initial_name(&initial_name)
        .filters(&filters)
        .default_filter(&toml_filter)
        .build();

    let c = ctrl.clone();
    dialog.save(
        Some(&ctrl.window),
        gio::Cancellable::NONE,
        move |res| match res {
            Ok(file) => {
                let Some(path) = file.path() else {
                    show_error_alert(
                        &c,
                        "Export Failed",
                        "Selected destination is not a local file path.",
                    );
                    return;
                };
                let save_res = c.state.borrow().config.save_atomic(&path);
                match save_res {
                    Ok(()) => {
                        let name = path
                            .file_name()
                            .map(|n| n.to_string_lossy().into_owned())
                            .unwrap_or_else(|| path.display().to_string());
                        c.toast(&format!("Exported backup to {name}"));
                    }
                    Err(err) => {
                        show_error_alert(&c, "Export Failed", &err.to_string());
                    }
                }
            }
            Err(err) => {
                if !err.matches(gtk::DialogError::Dismissed) {
                    show_error_alert(&c, "Export Failed", &err.to_string());
                }
            }
        },
    );
}

pub fn show_import_backup_dialog(ctrl: &Rc<AppController>) {
    let (filters, toml_filter) = make_toml_file_filters();

    let dialog = gtk::FileDialog::builder()
        .title("Import Configuration Backup")
        .modal(true)
        .filters(&filters)
        .default_filter(&toml_filter)
        .build();

    let c = ctrl.clone();
    dialog.open(
        Some(&ctrl.window),
        gio::Cancellable::NONE,
        move |res| match res {
            Ok(file) => {
                let Some(path) = file.path() else {
                    show_error_alert(
                        &c,
                        "Import Failed",
                        "Selected file is not a local file path.",
                    );
                    return;
                };
                match Config::load(&path) {
                    Ok(imported) => {
                        show_confirm_import_dialog(&c, path, imported);
                    }
                    Err(err) => {
                        show_error_alert(
                            &c,
                            "Invalid Backup File",
                            &format!("Could not load backup from {}:\n\n{err}", path.display()),
                        );
                    }
                }
            }
            Err(err) => {
                if !err.matches(gtk::DialogError::Dismissed) {
                    show_error_alert(&c, "Import Failed", &err.to_string());
                }
            }
        },
    );
}

fn show_confirm_import_dialog(ctrl: &Rc<AppController>, path: PathBuf, imported: Config) {
    let filename = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| path.display().to_string());
    let hook_count = imported.hooks.on_start.len() + imported.hooks.on_end.len();

    let body = format!(
        "Replace your current configuration with \"{filename}\"?\n\n\
         Backup contents: {} options, {} presets, {} game profiles, {} session rules, {} lifecycle hook command(s).\n\n\
         A safety copy of your current configuration will be saved to {} before importing.",
        imported.options.len(),
        imported.presets.len(),
        imported.games.len(),
        imported.session_rules.len(),
        hook_count,
        backups_dir().display(),
    );

    let alert = adw::AlertDialog::builder()
        .heading("Import Configuration Backup?")
        .body(&body)
        .default_response("cancel")
        .close_response("cancel")
        .build();
    alert.add_response("cancel", "Cancel");
    alert.add_response("import", "Import");
    alert.set_response_appearance("import", adw::ResponseAppearance::Destructive);

    let c = ctrl.clone();
    alert.connect_response(None, move |_, resp| {
        if resp != "import" {
            return;
        }

        // Save a timestamped safety copy of the current config before overwriting.
        let safety_path =
            backups_dir().join(format!("config-pre-import-{}.toml", backup_timestamp()));
        let safety_res = c.state.borrow().config.save_atomic(&safety_path);
        if let Err(err) = safety_res {
            show_error_alert(
                &c,
                "Import Aborted",
                &format!(
                    "Could not write pre-import safety backup to {}:\n\n{err}",
                    safety_path.display()
                ),
            );
            return;
        }

        let save_res = {
            let mut st = c.state.borrow_mut();
            st.config = imported.clone();

            if st
                .selected_preset_id
                .as_ref()
                .is_none_or(|pid| !st.config.presets.contains_key(pid))
            {
                st.selected_preset_id = st.config.presets.keys().next().cloned();
            }

            if let ActiveView::Game(ref key) = st.active_view
                && key.starts_with("custom:")
                && !st.config.games.contains_key(key)
            {
                st.active_view = ActiveView::GlobalDefaults;
            }

            let preferred_uid = st.discovery.selected_steam_user_id.clone();
            st.discovery = discover_all_games(&st.config, preferred_uid.as_deref());

            st.config
                .save_atomic(&st.config_path)
                .map(|()| st.config.to_toml_pretty().unwrap_or_default())
        };

        match save_res {
            Ok(snapshot) => {
                c.state.borrow_mut().saved_snapshot = snapshot;
                c.update_header_dirty_state();
                sidebar::rebuild_steam_toolbar(&c);
                sidebar::rebuild_games_list(&c);
                c.sync_sidebar_selection();
                c.rebuild_current_view();
                preview::refresh_preview(&c);
                c.toast(&format!("Imported backup from {filename}"));
            }
            Err(err) => {
                c.update_header_dirty_state();
                sidebar::rebuild_steam_toolbar(&c);
                sidebar::rebuild_games_list(&c);
                c.sync_sidebar_selection();
                c.rebuild_current_view();
                preview::refresh_preview(&c);
                show_error_alert(
                    &c,
                    "Imported, But Save Failed",
                    &format!(
                        "The backup was loaded into memory, but saving to config.toml failed:\n\n{err}"
                    ),
                );
            }
        }
    });

    alert.present(Some(&ctrl.window));
}
