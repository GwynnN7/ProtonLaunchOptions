use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::rc::Rc;

use adw::prelude::*;
use gamerun_core::config::{
    Config, GameConfig, OptionDef, default_config_path, last_launch_log_path,
};
use gamerun_core::launchers::{DiscoveredGame, DiscoveryReport, discover_all_games};
use gamerun_core::resolve::{ResolveRequest, ResolvedCommand, RuntimeContext, resolve_command};
use gtk::gio;
use gtk4 as gtk;
use libadwaita as adw;

use crate::{preview, sidebar, views};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ActiveView {
    GlobalDefaults,
    Presets,
    ManageOptions,
    SessionRules,
    LifecycleHooks,
    Game(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LauncherFilterChip {
    All,
    Steam,
    Heroic,
    Custom,
}

pub struct AppState {
    pub config_path: PathBuf,
    pub config: Config,
    pub saved_snapshot: String,
    pub auto_save: bool,

    pub discovery: DiscoveryReport,
    pub active_view: ActiveView,

    pub launcher_filter: LauncherFilterChip,
    pub overrides_only: bool,
    pub hide_steam_tools: bool,
    pub search_query: String,

    pub preview_session: String,
    pub selected_preset_id: Option<String>,
    pub heroic_banner_dismissed: bool,
}

impl AppState {
    pub fn load_initial() -> (Self, Option<String>) {
        let config_path = default_config_path();
        let (config, err_msg) = match Config::load_or_init(&config_path) {
            Ok(cfg) => (cfg, None),
            Err(err) => (
                Config::empty(),
                Some(format!("Failed to load config ({err}); using empty config")),
            ),
        };
        let saved_snapshot = config.to_toml_pretty().unwrap_or_default();
        let discovery = discover_all_games(&config, None);
        let preview_session =
            if std::env::var_os("HYPRLAND_INSTANCE_SIGNATURE").is_some_and(|v| !v.is_empty()) {
                "hyprland".to_string()
            } else {
                "steamos".to_string()
            };
        let selected_preset_id = config.presets.keys().next().cloned();

        (
            Self {
                config_path,
                config,
                saved_snapshot,
                auto_save: false,
                discovery,
                active_view: ActiveView::GlobalDefaults,
                launcher_filter: LauncherFilterChip::All,
                overrides_only: false,
                hide_steam_tools: true,
                search_query: String::new(),
                preview_session,
                selected_preset_id,
                heroic_banner_dismissed: false,
            },
            err_msg,
        )
    }

    pub fn has_unsaved_changes(&self) -> bool {
        self.config
            .to_toml_pretty()
            .map(|s| s != self.saved_snapshot)
            .unwrap_or(true)
    }

    pub fn find_discovered_game(&self, key: &str) -> Option<&DiscoveredGame> {
        self.discovery.games.iter().find(|g| g.key == key)
    }

    pub fn game_override_count(&self, key: &str) -> usize {
        self.config
            .games
            .get(key)
            .map(GameConfig::override_count)
            .unwrap_or(0)
    }

    pub fn grouped_options(&self) -> Vec<(String, Vec<(usize, OptionDef)>)> {
        let mut by_group: BTreeMap<String, Vec<(usize, OptionDef)>> = BTreeMap::new();
        for (idx, opt) in self.config.options.iter().enumerate() {
            let group = if opt.group.trim().is_empty() {
                "General".to_string()
            } else {
                opt.group.clone()
            };
            by_group.entry(group).or_default().push((idx, opt.clone()));
        }
        for opts in by_group.values_mut() {
            opts.sort_by_key(|(idx, opt)| (opt.priority, *idx));
        }
        by_group.into_iter().collect()
    }

    pub fn existing_groups(&self) -> Vec<String> {
        let mut groups: BTreeSet<String> = BTreeSet::new();
        for opt in &self.config.options {
            let g = opt.group.trim();
            if !g.is_empty() {
                groups.insert(g.to_string());
            }
        }
        groups.into_iter().collect()
    }

    pub fn available_preview_sessions(&self) -> Vec<String> {
        let mut sessions: BTreeSet<String> = BTreeSet::new();
        sessions.insert("hyprland".to_string());
        sessions.insert("steamos".to_string());
        for s in self.config.session_rules.keys() {
            sessions.insert(s.clone());
        }
        for opt in &self.config.options {
            for s in &opt.when_session {
                if !s.trim().is_empty() {
                    sessions.insert(s.clone());
                }
            }
        }
        sessions.into_iter().collect()
    }

    pub fn current_invocation_command(&self) -> (String, &'static str) {
        match &self.active_view {
            ActiveView::Game(key) => (
                format!("gamerun --game {key} -- %command%"),
                "Game override",
            ),
            ActiveView::Presets => match &self.selected_preset_id {
                Some(pid) => (
                    format!("gamerun --preset {pid} -- %command%"),
                    "Preset override",
                ),
                None => ("gamerun %command%".to_string(), "Generic command"),
            },
            ActiveView::GlobalDefaults
            | ActiveView::ManageOptions
            | ActiveView::SessionRules
            | ActiveView::LifecycleHooks => ("gamerun %command%".to_string(), "Generic command"),
        }
    }

    pub fn compute_live_preview(&self) -> ResolvedCommand {
        let mut req = ResolveRequest {
            session_override: Some(self.preview_session.clone()),
            game_cmd: vec!["%command%".to_string()],
            ..Default::default()
        };

        match &self.active_view {
            ActiveView::Game(key) => {
                req.game_override = Some(key.clone());
            }
            ActiveView::Presets => {
                if let Some(pid) = &self.selected_preset_id {
                    req.preset_override = Some(pid.clone());
                }
            }
            ActiveView::GlobalDefaults
            | ActiveView::ManageOptions
            | ActiveView::SessionRules
            | ActiveView::LifecycleHooks => {}
        }

        let ctx = RuntimeContext::from_system_env();
        resolve_command(&self.config, &req, &ctx)
    }
}

pub struct AppController {
    pub state: RefCell<AppState>,
    pub window: adw::ApplicationWindow,
    pub toast_overlay: adw::ToastOverlay,
    pub content_title: adw::WindowTitle,
    pub content_bin: adw::Bin,
    pub unsaved_pill: gtk::Label,
    pub save_btn: gtk::Button,

    pub sidebar_nav_list: gtk::ListBox,
    pub sidebar_games_list: gtk::ListBox,
    pub sidebar_steam_tools_box: gtk::Box,
    pub search_entry: gtk::SearchEntry,

    pub preview_session_box: gtk::Box,
    pub preview_scope_pill: gtk::Label,
    pub preview_current_hint: gtk::Label,
    pub preview_current_cmd_label: gtk::Label,
    pub preview_env_label: gtk::Label,
    pub preview_cmd_label: gtk::Label,

    pub suppress_sidebar_select: Cell<bool>,
}

impl AppController {
    pub fn toast(&self, msg: &str) {
        let toast = adw::Toast::builder().title(msg).timeout(3).build();
        self.toast_overlay.add_toast(toast);
    }

    pub fn copy_to_clipboard(&self, text: &str, toast_msg: &str) {
        let clipboard = self.window.clipboard();
        clipboard.set_text(text);
        self.toast(toast_msg);
    }

    pub fn update_header_dirty_state(&self) {
        let dirty = self.state.borrow().has_unsaved_changes();
        self.unsaved_pill.set_visible(dirty);
        self.save_btn.set_sensitive(dirty);
    }

    pub fn save_config(&self) {
        let result = {
            let st = self.state.borrow();
            st.config
                .save_atomic(&st.config_path)
                .map(|()| st.config.to_toml_pretty().unwrap_or_default())
        };
        match result {
            Ok(snapshot) => {
                self.state.borrow_mut().saved_snapshot = snapshot;
                self.update_header_dirty_state();
                self.toast("Configuration saved");
            }
            Err(err) => {
                self.toast(&format!("Save failed: {err}"));
            }
        }
    }

    pub fn mark_dirty(self: &Rc<Self>) {
        let auto_save = self.state.borrow().auto_save;
        if auto_save {
            self.save_config();
        } else {
            self.update_header_dirty_state();
        }
        preview::refresh_preview(self);
    }

    pub fn refresh_libraries(self: &Rc<Self>, show_toast: bool) {
        let count = {
            let mut st = self.state.borrow_mut();
            let preferred_uid = st.discovery.selected_steam_user_id.clone();
            st.discovery = discover_all_games(&st.config, preferred_uid.as_deref());
            st.discovery.games.len()
        };
        sidebar::rebuild_steam_toolbar(self);
        sidebar::rebuild_games_list(self);
        self.rebuild_current_view();
        if show_toast {
            self.toast(&format!("Discovered {count} games"));
        }
    }

    pub fn navigate_to(self: &Rc<Self>, view: ActiveView) {
        self.state.borrow_mut().active_view = view;
        self.sync_sidebar_selection();
        self.rebuild_current_view();
        preview::refresh_preview(self);
    }

    pub fn sync_sidebar_selection(&self) {
        self.suppress_sidebar_select.set(true);
        let active = self.state.borrow().active_view.clone();
        match &active {
            ActiveView::GlobalDefaults => {
                self.sidebar_games_list.unselect_all();
                if let Some(row) = self.sidebar_nav_list.row_at_index(0) {
                    self.sidebar_nav_list.select_row(Some(&row));
                }
            }
            ActiveView::Presets => {
                self.sidebar_games_list.unselect_all();
                if let Some(row) = self.sidebar_nav_list.row_at_index(1) {
                    self.sidebar_nav_list.select_row(Some(&row));
                }
            }
            ActiveView::ManageOptions => {
                self.sidebar_games_list.unselect_all();
                if let Some(row) = self.sidebar_nav_list.row_at_index(2) {
                    self.sidebar_nav_list.select_row(Some(&row));
                }
            }
            ActiveView::SessionRules => {
                self.sidebar_games_list.unselect_all();
                if let Some(row) = self.sidebar_nav_list.row_at_index(3) {
                    self.sidebar_nav_list.select_row(Some(&row));
                }
            }
            ActiveView::LifecycleHooks => {
                self.sidebar_games_list.unselect_all();
                if let Some(row) = self.sidebar_nav_list.row_at_index(4) {
                    self.sidebar_nav_list.select_row(Some(&row));
                }
            }
            ActiveView::Game(key) => {
                self.sidebar_nav_list.unselect_all();
                let mut idx = 0;
                while let Some(row) = self.sidebar_games_list.row_at_index(idx) {
                    if row.widget_name().as_str() == key.as_str() {
                        self.sidebar_games_list.select_row(Some(&row));
                        break;
                    }
                    idx += 1;
                }
            }
        }
        self.suppress_sidebar_select.set(false);
    }

    pub fn rebuild_current_view(self: &Rc<Self>) {
        let active = self.state.borrow().active_view.clone();
        match active {
            ActiveView::GlobalDefaults => {
                self.content_title.set_title("Global Defaults");
                self.content_title
                    .set_subtitle("Baseline options, preset, and environment");
                let widget = views::defaults::build(self);
                self.content_bin.set_child(Some(&widget));
            }
            ActiveView::Presets => {
                self.content_title.set_title("Presets");
                self.content_title.set_subtitle("Reusable launch profiles");
                let widget = views::presets::build(self);
                self.content_bin.set_child(Some(&widget));
            }
            ActiveView::ManageOptions => {
                self.content_title.set_title("Manage Options");
                self.content_title
                    .set_subtitle("Dynamic toggles, choices, wrappers, and CLI flags");
                let widget = views::options::build(self);
                self.content_bin.set_child(Some(&widget));
            }
            ActiveView::SessionRules => {
                self.content_title.set_title("Session Rules");
                self.content_title
                    .set_subtitle("Per-session force overrides and choice remaps");
                let widget = views::session_rules::build(self);
                self.content_bin.set_child(Some(&widget));
            }
            ActiveView::LifecycleHooks => {
                self.content_title.set_title("Lifecycle Hooks");
                self.content_title
                    .set_subtitle("Commands run when games start and stop");
                let widget = views::hooks::build(self);
                self.content_bin.set_child(Some(&widget));
            }
            ActiveView::Game(key) => {
                let title = {
                    let st = self.state.borrow();
                    st.config
                        .games
                        .get(&key)
                        .and_then(|g| g.name.as_deref())
                        .filter(|s| !s.trim().is_empty())
                        .map(ToOwned::to_owned)
                        .or_else(|| st.find_discovered_game(&key).map(|g| g.name.clone()))
                        .unwrap_or_else(|| key.clone())
                };
                self.content_title.set_title(&title);
                self.content_title.set_subtitle(&key);
                let widget = views::game::build(self, &key);
                self.content_bin.set_child(Some(&widget));
            }
        }
        preview::refresh_preview(self);
    }

    pub fn open_config_file(&self) {
        let path = self.state.borrow().config_path.clone();
        self.open_path_externally(&path, "config.toml");
    }

    pub fn open_last_launch_log(&self) {
        let path = last_launch_log_path();
        self.open_path_externally(&path, "last_launch.log");
    }

    fn open_path_externally(&self, path: &Path, label: &str) {
        if !path.exists() {
            self.toast(&format!("{label} does not exist yet"));
            return;
        }
        let file = gio::File::for_path(path);
        let launcher = gtk::FileLauncher::new(Some(&file));
        launcher.launch(Some(&self.window), gio::Cancellable::NONE, |_| {});
    }
}
