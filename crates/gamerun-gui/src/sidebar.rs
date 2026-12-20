use std::rc::Rc;

use gamerun_core::launchers::LauncherKind;
use gtk::pango;
use gtk::prelude::*;
use gtk4 as gtk;
use libadwaita as adw;

use crate::dialogs;
use crate::state::{ActiveView, AppController, LauncherFilterChip};
use crate::style::make_pill;

pub struct SidebarWidgets {
    pub page: adw::NavigationPage,
    pub nav_list: gtk::ListBox,
    pub games_list: gtk::ListBox,
    pub steam_tools_box: gtk::Box,
    pub search_entry: gtk::SearchEntry,
    pub refresh_btn: gtk::Button,
    pub add_custom_btn: gtk::Button,
    pub filter_all: gtk::ToggleButton,
    pub filter_steam: gtk::ToggleButton,
    pub filter_heroic: gtk::ToggleButton,
    pub filter_custom: gtk::ToggleButton,
    pub filter_overrides: gtk::ToggleButton,
    pub hide_tools_btn: gtk::ToggleButton,
}

pub fn create_sidebar() -> SidebarWidgets {
    let toolbar_view = adw::ToolbarView::new();

    let header = adw::HeaderBar::builder()
        .show_end_title_buttons(false)
        .title_widget(&adw::WindowTitle::new("ProtonLaunchOptions", ""))
        .build();

    let refresh_btn = gtk::Button::builder()
        .icon_name("view-refresh-symbolic")
        .tooltip_text("Refresh Libraries (Ctrl+R)")
        .build();
    let add_custom_btn = gtk::Button::builder()
        .icon_name("list-add-symbolic")
        .tooltip_text("Add Custom Game")
        .build();
    header.pack_start(&refresh_btn);
    header.pack_end(&add_custom_btn);
    toolbar_view.add_top_bar(&header);

    let root_box = gtk::Box::new(gtk::Orientation::Vertical, 0);

    // Top Navigation section
    let nav_list = gtk::ListBox::builder()
        .selection_mode(gtk::SelectionMode::Single)
        .css_classes(["navigation-sidebar"])
        .build();

    for (icon, title) in [
        ("emblem-system-symbolic", "Global Defaults"),
        ("starred-symbolic", "Presets"),
        ("preferences-other-symbolic", "Manage Options"),
        ("video-display-symbolic", "Session Rules"),
        ("system-run-symbolic", "Lifecycle Hooks"),
    ] {
        let row_box = gtk::Box::new(gtk::Orientation::Horizontal, 10);
        row_box.set_margin_top(6);
        row_box.set_margin_bottom(6);
        row_box.set_margin_start(6);
        row_box.set_margin_end(6);

        let img = gtk::Image::from_icon_name(icon);
        let lbl = gtk::Label::builder()
            .label(title)
            .xalign(0.0)
            .hexpand(true)
            .build();
        row_box.append(&img);
        row_box.append(&lbl);

        let row = gtk::ListBoxRow::builder().child(&row_box).build();
        nav_list.append(&row);
    }
    root_box.append(&nav_list);

    let sep = gtk::Separator::new(gtk::Orientation::Horizontal);
    sep.set_margin_top(6);
    sep.set_margin_bottom(6);
    root_box.append(&sep);

    // Library header + controls
    let lib_controls = gtk::Box::new(gtk::Orientation::Vertical, 6);
    lib_controls.set_margin_start(10);
    lib_controls.set_margin_end(10);
    lib_controls.set_margin_bottom(6);

    let lib_header = gtk::Box::new(gtk::Orientation::Horizontal, 6);
    let lib_title = gtk::Label::builder()
        .label("LIBRARY")
        .xalign(0.0)
        .hexpand(true)
        .css_classes(["gamerun-sidebar-title"])
        .build();
    let hide_tools_btn = gtk::ToggleButton::builder()
        .icon_name("applications-utilities-symbolic")
        .active(true)
        .tooltip_text("Hide non-games (Steam tools, runtimes, soundtracks)")
        .css_classes(["flat", "gamerun-filter-btn"])
        .build();
    lib_header.append(&lib_title);
    lib_header.append(&hide_tools_btn);
    lib_controls.append(&lib_header);

    let search_entry = gtk::SearchEntry::builder()
        .placeholder_text("Filter games...")
        .hexpand(true)
        .build();
    lib_controls.append(&search_entry);

    // Compact launcher filter bar
    let filter_row = gtk::Box::new(gtk::Orientation::Horizontal, 4);
    let linked = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    linked.add_css_class("linked");
    linked.set_hexpand(true);

    let filter_all = gtk::ToggleButton::builder()
        .label("All")
        .active(true)
        .hexpand(true)
        .css_classes(["gamerun-filter-btn"])
        .build();
    let filter_steam = gtk::ToggleButton::builder()
        .label("Steam")
        .group(&filter_all)
        .hexpand(true)
        .css_classes(["gamerun-filter-btn"])
        .build();
    let filter_heroic = gtk::ToggleButton::builder()
        .label("Heroic")
        .group(&filter_all)
        .hexpand(true)
        .css_classes(["gamerun-filter-btn"])
        .build();
    let filter_custom = gtk::ToggleButton::builder()
        .label("Custom")
        .group(&filter_all)
        .hexpand(true)
        .css_classes(["gamerun-filter-btn"])
        .build();

    linked.append(&filter_all);
    linked.append(&filter_steam);
    linked.append(&filter_heroic);
    linked.append(&filter_custom);

    let filter_overrides = gtk::ToggleButton::builder()
        .icon_name("funnel-symbolic")
        .tooltip_text("Overrides Only")
        .css_classes(["gamerun-filter-btn"])
        .build();

    filter_row.append(&linked);
    filter_row.append(&filter_overrides);
    lib_controls.append(&filter_row);

    // Dynamic Steam tools strip (Steam user selector + bulk apply when Steam detected)
    let steam_tools_box = gtk::Box::new(gtk::Orientation::Horizontal, 6);
    steam_tools_box.set_visible(false);
    lib_controls.append(&steam_tools_box);

    root_box.append(&lib_controls);

    // Scrollable game list
    let games_list = gtk::ListBox::builder()
        .selection_mode(gtk::SelectionMode::Single)
        .css_classes(["navigation-sidebar"])
        .build();

    let scroll = gtk::ScrolledWindow::builder()
        .hscrollbar_policy(gtk::PolicyType::Never)
        .vexpand(true)
        .child(&games_list)
        .build();
    root_box.append(&scroll);

    toolbar_view.set_content(Some(&root_box));

    let page = adw::NavigationPage::builder()
        .title("ProtonLaunchOptions")
        .child(&toolbar_view)
        .build();

    SidebarWidgets {
        page,
        nav_list,
        games_list,
        steam_tools_box,
        search_entry,
        refresh_btn,
        add_custom_btn,
        filter_all,
        filter_steam,
        filter_heroic,
        filter_custom,
        filter_overrides,
        hide_tools_btn,
    }
}

pub fn wire_sidebar_signals(ctrl: &Rc<AppController>, w: &SidebarWidgets) {
    // Nav list selection
    let c = ctrl.clone();
    w.nav_list.connect_row_selected(move |_, row| {
        if c.suppress_sidebar_select.get() {
            return;
        }
        let Some(row) = row else { return };
        let view = match row.index() {
            0 => ActiveView::GlobalDefaults,
            1 => ActiveView::Presets,
            2 => ActiveView::ManageOptions,
            3 => ActiveView::SessionRules,
            4 => ActiveView::LifecycleHooks,
            _ => return,
        };
        c.navigate_to(view);
    });

    // Game list selection
    let c = ctrl.clone();
    w.games_list.connect_row_selected(move |_, row| {
        if c.suppress_sidebar_select.get() {
            return;
        }
        let Some(row) = row else { return };
        let key = row.widget_name().to_string();
        if key.is_empty() || key == "__empty__" {
            return;
        }
        c.navigate_to(ActiveView::Game(key));
    });

    // Refresh & Add Custom Game
    let c = ctrl.clone();
    w.refresh_btn
        .connect_clicked(move |_| c.refresh_libraries(true));

    let c = ctrl.clone();
    w.add_custom_btn
        .connect_clicked(move |_| dialogs::show_add_custom_game_dialog(&c));

    // Search entry
    let c = ctrl.clone();
    w.search_entry.connect_search_changed(move |entry| {
        c.state.borrow_mut().search_query = entry.text().to_string();
        rebuild_games_list(&c);
    });

    // Launcher filter buttons
    for (btn, chip) in [
        (&w.filter_all, LauncherFilterChip::All),
        (&w.filter_steam, LauncherFilterChip::Steam),
        (&w.filter_heroic, LauncherFilterChip::Heroic),
        (&w.filter_custom, LauncherFilterChip::Custom),
    ] {
        let c = ctrl.clone();
        btn.connect_toggled(move |b| {
            if b.is_active() {
                c.state.borrow_mut().launcher_filter = chip;
                rebuild_games_list(&c);
            }
        });
    }

    // Overrides Only toggle
    let c = ctrl.clone();
    w.filter_overrides.connect_toggled(move |b| {
        c.state.borrow_mut().overrides_only = b.is_active();
        rebuild_games_list(&c);
    });

    // Hide Steam tools toggle
    let c = ctrl.clone();
    w.hide_tools_btn.connect_toggled(move |b| {
        c.state.borrow_mut().hide_steam_tools = b.is_active();
        rebuild_games_list(&c);
    });
}

pub fn rebuild_steam_toolbar(ctrl: &Rc<AppController>) {
    let container = &ctrl.sidebar_steam_tools_box;
    while let Some(child) = container.first_child() {
        container.remove(&child);
    }

    let (has_steam, user_ids, selected_uid) = {
        let st = ctrl.state.borrow();
        (
            st.discovery.steam_root.is_some(),
            st.discovery.steam_user_ids.clone(),
            st.discovery.selected_steam_user_id.clone(),
        )
    };

    if !has_steam {
        container.set_visible(false);
        return;
    }

    container.set_visible(true);

    if user_ids.len() > 1 {
        let str_refs: Vec<&str> = user_ids.iter().map(String::as_str).collect();
        let model = gtk::StringList::new(&str_refs);
        let dropdown = gtk::DropDown::new(Some(model), gtk::Expression::NONE);
        dropdown.set_tooltip_text(Some("Steam User ID"));
        if let Some(sel) = selected_uid.as_deref()
            && let Some(pos) = user_ids.iter().position(|u| u == sel)
        {
            dropdown.set_selected(pos as u32);
        }
        let c = ctrl.clone();
        let uids = user_ids.clone();
        dropdown.connect_selected_notify(move |dd| {
            let idx = dd.selected() as usize;
            if let Some(uid) = uids.get(idx).cloned() {
                let changed = c.state.borrow().discovery.selected_steam_user_id.as_deref()
                    != Some(uid.as_str());
                if changed {
                    c.state.borrow_mut().discovery.selected_steam_user_id = Some(uid);
                    c.refresh_libraries(false);
                }
            }
        });
        container.append(&dropdown);
    }

    let bulk_btn = gtk::Button::builder()
        .label("Apply to Steam")
        .tooltip_text("Set `gamerun %command%` for all unconfigured Steam games")
        .hexpand(true)
        .css_classes(["flat", "gamerun-filter-btn"])
        .build();
    let c = ctrl.clone();
    bulk_btn.connect_clicked(move |_| dialogs::show_steam_bulk_apply_dialog(&c));
    container.append(&bulk_btn);
}

pub fn rebuild_games_list(ctrl: &Rc<AppController>) {
    ctrl.suppress_sidebar_select.set(true);
    let list = &ctrl.sidebar_games_list;
    while let Some(child) = list.first_child() {
        list.remove(&child);
    }

    let (games, active_game_key) = {
        let st = ctrl.state.borrow();
        let query = st.search_query.trim().to_ascii_lowercase();
        let filtered: Vec<_> = st
            .discovery
            .games
            .iter()
            .filter(|g| !(st.hide_steam_tools && g.is_tool))
            .filter(|g| match st.launcher_filter {
                LauncherFilterChip::All => true,
                LauncherFilterChip::Steam => g.launcher == LauncherKind::Steam,
                LauncherFilterChip::Heroic => g.launcher == LauncherKind::Heroic,
                LauncherFilterChip::Custom => g.launcher == LauncherKind::Custom,
            })
            .filter(|g| !st.overrides_only || st.game_override_count(&g.key) > 0)
            .filter(|g| {
                query.is_empty()
                    || g.name.to_ascii_lowercase().contains(&query)
                    || g.key.to_ascii_lowercase().contains(&query)
            })
            .map(|g| (g.clone(), st.game_override_count(&g.key)))
            .collect();

        let active = match &st.active_view {
            ActiveView::Game(k) => Some(k.clone()),
            _ => None,
        };
        (filtered, active)
    };

    if games.is_empty() {
        let lbl = gtk::Label::builder()
            .label("No matching games")
            .margin_top(16)
            .margin_bottom(16)
            .css_classes(["dim-label"])
            .build();
        let row = gtk::ListBoxRow::builder()
            .name("__empty__")
            .activatable(false)
            .selectable(false)
            .child(&lbl)
            .build();
        list.append(&row);
        ctrl.suppress_sidebar_select.set(false);
        return;
    }

    for (game, ov_count) in games {
        let outer = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        outer.set_margin_top(6);
        outer.set_margin_bottom(6);
        outer.set_margin_start(6);
        outer.set_margin_end(6);

        let text_col = gtk::Box::new(gtk::Orientation::Vertical, 2);
        text_col.set_hexpand(true);

        let title_lbl = gtk::Label::builder()
            .label(&game.name)
            .xalign(0.0)
            .ellipsize(pango::EllipsizeMode::End)
            .build();

        let sub_row = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        let launcher_class = match game.launcher {
            LauncherKind::Steam => "gamerun-pill-steam",
            LauncherKind::Heroic => "gamerun-pill-heroic",
            LauncherKind::Custom => "gamerun-pill-custom",
        };
        let launcher_text = match &game.runner_tag {
            Some(tag) => format!("{} · {tag}", game.launcher.display_name()),
            None => game.launcher.display_name().to_string(),
        };
        sub_row.append(&make_pill(&launcher_text, Some(launcher_class)));

        if ov_count > 0 {
            sub_row.append(&make_pill(
                &format!("{ov_count}"),
                Some("gamerun-pill-accent"),
            ));
        }

        text_col.append(&title_lbl);
        text_col.append(&sub_row);
        outer.append(&text_col);

        if game.launcher == LauncherKind::Steam && game.has_gamerun_launch_option {
            let check = gtk::Image::builder()
                .icon_name("emblem-ok-symbolic")
                .tooltip_text("Steam LaunchOptions configured with gamerun")
                .css_classes(["success"])
                .valign(gtk::Align::Center)
                .build();
            outer.append(&check);
        }

        let row = gtk::ListBoxRow::builder()
            .name(&game.key)
            .child(&outer)
            .build();
        list.append(&row);

        if active_game_key.as_deref() == Some(game.key.as_str()) {
            list.select_row(Some(&row));
        }
    }

    ctrl.suppress_sidebar_select.set(false);
}
