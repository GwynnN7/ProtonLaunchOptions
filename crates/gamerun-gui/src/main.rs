mod dialogs;
mod preview;
mod sidebar;
mod state;
mod style;
mod views;

use std::cell::{Cell, RefCell};
use std::process::Command;
use std::rc::Rc;

use gtk::gio;
use gtk::glib;
use gtk::prelude::*;
use gtk4 as gtk;
use libadwaita as adw;

use state::{ActiveView, AppController, AppState};

pub const APP_ID: &str = "io.github.gwynnn7.ProtonLaunchOptions";

struct ErrorDialogArgs {
    title: String,
    summary: String,
    details: String,
    game_key: Option<String>,
}

enum LaunchMode {
    Normal { initial_game: Option<String> },
    ErrorDialog(ErrorDialogArgs),
}

fn parse_launch_mode() -> LaunchMode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut is_error = false;
    let mut title = "Game Launch Failed".to_string();
    let mut summary = "An error occurred while preparing the game launch.".to_string();
    let mut details = String::new();
    let mut game_key: Option<String> = None;

    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--error-dialog" => {
                is_error = true;
                i += 1;
            }
            "--title" => {
                if let Some(v) = args.get(i + 1) {
                    title = v.clone();
                    i += 2;
                } else {
                    i += 1;
                }
            }
            "--summary" => {
                if let Some(v) = args.get(i + 1) {
                    summary = v.clone();
                    i += 2;
                } else {
                    i += 1;
                }
            }
            "--details" => {
                if let Some(v) = args.get(i + 1) {
                    details = v.clone();
                    i += 2;
                } else {
                    i += 1;
                }
            }
            "--game" => {
                if let Some(v) = args.get(i + 1) {
                    game_key = Some(v.clone());
                    i += 2;
                } else {
                    i += 1;
                }
            }
            _ => {
                i += 1;
            }
        }
    }

    if is_error {
        LaunchMode::ErrorDialog(ErrorDialogArgs {
            title,
            summary,
            details,
            game_key,
        })
    } else {
        LaunchMode::Normal {
            initial_game: game_key,
        }
    }
}

fn main() -> glib::ExitCode {
    match parse_launch_mode() {
        LaunchMode::Normal { initial_game } => {
            let app = adw::Application::builder()
                .application_id(APP_ID)
                .flags(gio::ApplicationFlags::HANDLES_COMMAND_LINE)
                .build();

            app.connect_startup(|_| {
                adw::StyleManager::default().set_color_scheme(adw::ColorScheme::PreferDark);
                style::install_css();
            });

            let initial_game_cell = Rc::new(RefCell::new(initial_game));
            let ig_act = initial_game_cell.clone();
            app.connect_activate(move |app| {
                let target = ig_act.borrow_mut().take();
                build_ui(app, target);
            });
            app.connect_command_line(move |app, _cmd| {
                app.activate();
                glib::ExitCode::SUCCESS
            });
            app.run()
        }
        LaunchMode::ErrorDialog(err_args) => run_error_dialog(err_args),
    }
}

fn run_error_dialog(err_args: ErrorDialogArgs) -> glib::ExitCode {
    let app = adw::Application::builder()
        .application_id(format!("{APP_ID}.ErrorDialog"))
        .flags(gio::ApplicationFlags::NON_UNIQUE)
        .build();

    app.connect_startup(|_| {
        adw::StyleManager::default().set_color_scheme(adw::ColorScheme::PreferDark);
        style::install_css();
    });

    let args_rc = Rc::new(err_args);
    app.connect_activate(move |app| {
        let a = args_rc.clone();
        let toolbar = adw::ToolbarView::new();
        let header = adw::HeaderBar::builder()
            .title_widget(&adw::WindowTitle::new(
                "ProtonLaunchOptions",
                "Launch Failed",
            ))
            .build();
        toolbar.add_top_bar(&header);

        let body = gtk::Box::new(gtk::Orientation::Vertical, 14);
        body.set_margin_top(18);
        body.set_margin_bottom(18);
        body.set_margin_start(20);
        body.set_margin_end(20);

        let top_row = gtk::Box::new(gtk::Orientation::Horizontal, 14);
        let icon = gtk::Image::builder()
            .icon_name("dialog-error-symbolic")
            .pixel_size(44)
            .valign(gtk::Align::Start)
            .css_classes(["error"])
            .build();
        let text_col = gtk::Box::new(gtk::Orientation::Vertical, 6);
        text_col.set_hexpand(true);

        let heading = gtk::Label::builder()
            .label(&a.title)
            .xalign(0.0)
            .wrap(true)
            .css_classes(["title-3"])
            .build();
        let summary = gtk::Label::builder()
            .label(&a.summary)
            .xalign(0.0)
            .wrap(true)
            .selectable(true)
            .build();
        text_col.append(&heading);
        text_col.append(&summary);
        top_row.append(&icon);
        top_row.append(&text_col);
        body.append(&top_row);

        if !a.details.trim().is_empty() {
            let details_lbl = gtk::Label::builder()
                .label(&a.details)
                .xalign(0.0)
                .yalign(0.0)
                .wrap(true)
                .wrap_mode(gtk::pango::WrapMode::WordChar)
                .selectable(true)
                .css_classes(["monospace", "caption"])
                .build();
            let details_box = gtk::Box::new(gtk::Orientation::Vertical, 0);
            details_box.add_css_class("gamerun-preview-box");
            details_box.append(&details_lbl);

            let scroll = gtk::ScrolledWindow::builder()
                .hscrollbar_policy(gtk::PolicyType::Never)
                .min_content_height(90)
                .max_content_height(220)
                .propagate_natural_height(true)
                .child(&details_box)
                .build();
            body.append(&scroll);
        }

        let btn_row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        btn_row.set_margin_top(4);

        let copy_btn = style::make_icon_label_button("edit-copy-symbolic", "Copy Details");
        let spacer = gtk::Box::new(gtk::Orientation::Horizontal, 0);
        spacer.set_hexpand(true);
        let open_gui_btn = gtk::Button::builder()
            .label("Open ProtonLaunchOptions")
            .css_classes(["suggested-action"])
            .build();
        let close_btn = gtk::Button::with_label("Close");

        btn_row.append(&copy_btn);
        btn_row.append(&spacer);
        btn_row.append(&open_gui_btn);
        btn_row.append(&close_btn);
        body.append(&btn_row);

        toolbar.set_content(Some(&body));

        let win = adw::ApplicationWindow::builder()
            .application(app)
            .title("ProtonLaunchOptions — Launch Failed")
            .default_width(520)
            .resizable(true)
            .content(&toolbar)
            .build();

        {
            let w_copy = win.clone();
            let text = if a.details.trim().is_empty() {
                format!("{}\n{}", a.title, a.summary)
            } else {
                format!("{}\n{}\n\n{}", a.title, a.summary, a.details)
            };
            copy_btn.connect_clicked(move |_| {
                w_copy.clipboard().set_text(&text);
            });
        }

        {
            let w_open = win.clone();
            let gkey = a.game_key.clone();
            open_gui_btn.connect_clicked(move |_| {
                if let Ok(exe) = std::env::current_exe() {
                    let mut cmd = Command::new(exe);
                    if let Some(ref k) = gkey {
                        cmd.args(["--game", k]);
                    }
                    let _ = cmd.spawn();
                }
                w_open.close();
            });
        }

        {
            let w_close = win.clone();
            close_btn.connect_clicked(move |_| w_close.close());
        }

        // Escape closes the dialog immediately.
        let esc_action = gio::SimpleAction::new("close-dialog", None);
        {
            let w_esc = win.clone();
            esc_action.connect_activate(move |_, _| w_esc.close());
        }
        win.add_action(&esc_action);
        app.set_accels_for_action("win.close-dialog", &["Escape"]);

        win.present();
    });

    app.run_with_args::<&str>(&[])
}

fn build_ui(app: &adw::Application, initial_game: Option<String>) {
    if let Some(existing) = app.active_window() {
        existing.present();
        return;
    }
    let (initial_state, init_error) = AppState::load_initial();

    // Sidebar
    let sb = sidebar::create_sidebar();

    // Main content header bar
    let content_title = adw::WindowTitle::new("Global Defaults", "");
    let content_header = adw::HeaderBar::builder()
        .title_widget(&content_title)
        .build();

    let unsaved_pill = style::make_pill("Unsaved", Some("gamerun-pill-warning"));
    unsaved_pill.set_visible(false);

    let save_btn = gtk::Button::builder()
        .label("Save")
        .tooltip_text("Save config.toml (Ctrl+S)")
        .css_classes(["suggested-action"])
        .sensitive(false)
        .build();

    // Primary menu button (Auto-save, Steam Bulk Apply, Export/Import Backup, Open config/log)
    let menu = gio::Menu::new();
    let prefs_section = gio::Menu::new();
    prefs_section.append(Some("Auto-save"), Some("win.auto-save"));
    prefs_section.append(
        Some("Apply to All Unconfigured Steam Games"),
        Some("win.steam-bulk-apply"),
    );
    menu.append_section(None, &prefs_section);

    let backup_section = gio::Menu::new();
    backup_section.append(Some("Export Backup…"), Some("win.export-backup"));
    backup_section.append(Some("Import Backup…"), Some("win.import-backup"));
    menu.append_section(None, &backup_section);

    let files_section = gio::Menu::new();
    files_section.append(Some("Open config.toml"), Some("win.open-config"));
    files_section.append(Some("Open last_launch.log"), Some("win.open-log"));
    menu.append_section(None, &files_section);

    let menu_btn = gtk::MenuButton::builder()
        .icon_name("open-menu-symbolic")
        .tooltip_text("Menu")
        .menu_model(&menu)
        .build();

    content_header.pack_end(&menu_btn);
    content_header.pack_end(&save_btn);
    content_header.pack_end(&unsaved_pill);

    // Content area + collapsible bottom preview bar inside ToolbarView
    let content_toolbar = adw::ToolbarView::new();
    content_toolbar.add_top_bar(&content_header);

    let content_bin = adw::Bin::new();
    content_bin.set_vexpand(true);
    content_bin.set_hexpand(true);
    content_toolbar.set_content(Some(&content_bin));

    let pv = preview::create_preview_bar();
    content_toolbar.add_bottom_bar(&pv.container);

    let content_page = adw::NavigationPage::builder()
        .title("Global Defaults")
        .child(&content_toolbar)
        .build();

    // Top-level NavigationSplitView inside ToastOverlay
    let split_view = adw::NavigationSplitView::builder()
        .min_sidebar_width(275.0)
        .max_sidebar_width(340.0)
        .sidebar_width_fraction(0.25)
        .sidebar(&sb.page)
        .content(&content_page)
        .build();

    let toast_overlay = adw::ToastOverlay::new();
    toast_overlay.set_child(Some(&split_view));

    let window = adw::ApplicationWindow::builder()
        .application(app)
        .title("ProtonLaunchOptions")
        .default_width(1180)
        .default_height(780)
        .content(&toast_overlay)
        .build();

    let ctrl = Rc::new(AppController {
        state: RefCell::new(initial_state),
        window: window.clone(),
        toast_overlay,
        content_title,
        content_bin,
        unsaved_pill,
        save_btn: save_btn.clone(),
        sidebar_nav_list: sb.nav_list.clone(),
        sidebar_games_list: sb.games_list.clone(),
        sidebar_steam_tools_box: sb.steam_tools_box.clone(),
        search_entry: sb.search_entry.clone(),
        preview_session_box: pv.session_box.clone(),
        preview_scope_pill: pv.scope_pill.clone(),
        preview_current_hint: pv.current_hint.clone(),
        preview_current_cmd_label: pv.current_cmd_label.clone(),
        preview_env_label: pv.env_label.clone(),
        preview_cmd_label: pv.cmd_label.clone(),
        suppress_sidebar_select: Cell::new(false),
    });

    // Wire Save button & window actions
    {
        let c = ctrl.clone();
        save_btn.connect_clicked(move |_| c.save_config());
    }

    let save_action = gio::SimpleAction::new("save", None);
    {
        let c = ctrl.clone();
        save_action.connect_activate(move |_, _| c.save_config());
    }
    window.add_action(&save_action);

    let refresh_action = gio::SimpleAction::new("refresh", None);
    {
        let c = ctrl.clone();
        refresh_action.connect_activate(move |_, _| c.refresh_libraries(true));
    }
    window.add_action(&refresh_action);

    let search_action = gio::SimpleAction::new("focus-search", None);
    {
        let c = ctrl.clone();
        search_action.connect_activate(move |_, _| {
            c.search_entry.grab_focus();
        });
    }
    window.add_action(&search_action);

    let auto_save_action = gio::SimpleAction::new_stateful("auto-save", None, &false.to_variant());
    {
        let c = ctrl.clone();
        auto_save_action.connect_change_state(move |action, state| {
            if let Some(enabled) = state.and_then(|v| v.get::<bool>()) {
                action.set_state(&enabled.to_variant());
                c.state.borrow_mut().auto_save = enabled;
                if enabled && c.state.borrow().has_unsaved_changes() {
                    c.save_config();
                } else {
                    c.toast(if enabled {
                        "Auto-save enabled"
                    } else {
                        "Auto-save disabled"
                    });
                }
            }
        });
    }
    window.add_action(&auto_save_action);

    let bulk_steam_action = gio::SimpleAction::new("steam-bulk-apply", None);
    {
        let c = ctrl.clone();
        bulk_steam_action.connect_activate(move |_, _| dialogs::show_steam_bulk_apply_dialog(&c));
    }
    window.add_action(&bulk_steam_action);

    let export_backup_action = gio::SimpleAction::new("export-backup", None);
    {
        let c = ctrl.clone();
        export_backup_action.connect_activate(move |_, _| dialogs::show_export_backup_dialog(&c));
    }
    window.add_action(&export_backup_action);

    let import_backup_action = gio::SimpleAction::new("import-backup", None);
    {
        let c = ctrl.clone();
        import_backup_action.connect_activate(move |_, _| dialogs::show_import_backup_dialog(&c));
    }
    window.add_action(&import_backup_action);

    let open_cfg_action = gio::SimpleAction::new("open-config", None);
    {
        let c = ctrl.clone();
        open_cfg_action.connect_activate(move |_, _| c.open_config_file());
    }
    window.add_action(&open_cfg_action);

    let open_log_action = gio::SimpleAction::new("open-log", None);
    {
        let c = ctrl.clone();
        open_log_action.connect_activate(move |_, _| c.open_last_launch_log());
    }
    window.add_action(&open_log_action);

    // Keyboard shortcuts
    app.set_accels_for_action("win.save", &["<Primary>s"]);
    app.set_accels_for_action("win.refresh", &["<Primary>r"]);
    app.set_accels_for_action("win.focus-search", &["<Primary>f"]);

    // Wire sidebar & preview signals
    sidebar::wire_sidebar_signals(&ctrl, &sb);
    preview::wire_preview_signals(&ctrl, &pv);

    // Initial populate
    sidebar::rebuild_steam_toolbar(&ctrl);
    sidebar::rebuild_games_list(&ctrl);
    if let Some(gkey) = initial_game {
        ctrl.state.borrow_mut().active_view = ActiveView::Game(gkey);
    }
    ctrl.sync_sidebar_selection();
    ctrl.rebuild_current_view();
    ctrl.update_header_dirty_state();

    if let Some(err) = init_error {
        ctrl.toast(&err);
    }

    window.present();
}
