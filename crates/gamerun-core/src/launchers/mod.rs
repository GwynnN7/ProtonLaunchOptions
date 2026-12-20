pub mod custom;
pub mod heroic;
pub mod steam;
pub mod vdf;

use std::path::PathBuf;

use crate::config::Config;
use crate::error::Result;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum LauncherKind {
    Steam,
    Heroic,
    Custom,
}

impl LauncherKind {
    pub fn prefix(self) -> &'static str {
        match self {
            Self::Steam => "steam",
            Self::Heroic => "heroic",
            Self::Custom => "custom",
        }
    }

    pub fn display_name(self) -> &'static str {
        match self {
            Self::Steam => "Steam",
            Self::Heroic => "Heroic",
            Self::Custom => "Custom",
        }
    }

    pub fn from_game_key(key: &str) -> Self {
        if key.starts_with("steam:") {
            Self::Steam
        } else if key.starts_with("heroic:") {
            Self::Heroic
        } else {
            Self::Custom
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiscoveredGame {
    pub key: String,
    pub launcher: LauncherKind,
    pub raw_id: String,
    pub name: String,
    pub install_dir: Option<PathBuf>,
    pub size_on_disk: Option<u64>,
    pub cover_art_path: Option<PathBuf>,
    pub is_tool: bool,
    pub existing_launch_options: Option<String>,
    pub has_gamerun_launch_option: bool,
    pub runner_tag: Option<String>,
}

pub trait LauncherProvider {
    fn kind(&self) -> LauncherKind;
    fn discover_games(&self) -> Result<Vec<DiscoveredGame>>;
}

#[derive(Debug, Clone, Default)]
pub struct DiscoveryReport {
    pub games: Vec<DiscoveredGame>,
    pub steam_root: Option<PathBuf>,
    pub steam_user_ids: Vec<String>,
    pub selected_steam_user_id: Option<String>,
    pub heroic_config_dir: Option<PathBuf>,
    pub warnings: Vec<String>,
}

pub fn discover_all_games(
    config: &Config,
    preferred_steam_user_id: Option<&str>,
) -> DiscoveryReport {
    let mut report = DiscoveryReport::default();

    // 1. Steam
    let steam_root = steam::detect_steam_root(config.paths.steam_root_override().as_deref());
    if let Some(root) = steam_root.clone() {
        let user_ids = steam::list_steam_user_ids(&root);
        let selected_uid = preferred_steam_user_id
            .filter(|uid| user_ids.iter().any(|u| u == uid))
            .map(ToOwned::to_owned)
            .or_else(|| user_ids.first().cloned());

        let provider = steam::SteamProvider::new(root, selected_uid.clone());
        match provider.discover_games() {
            Ok(mut games) => report.games.append(&mut games),
            Err(e) => report
                .warnings
                .push(format!("Steam discovery warning: {e}")),
        }
        report.steam_user_ids = user_ids;
        report.selected_steam_user_id = selected_uid;
    }
    report.steam_root = steam_root;

    // 2. Heroic
    let heroic_dir = heroic::detect_heroic_config(config.paths.heroic_config_override().as_deref());
    if let Some(dir) = heroic_dir.clone() {
        let provider = heroic::HeroicProvider::new(dir);
        match provider.discover_games() {
            Ok(mut games) => report.games.append(&mut games),
            Err(e) => report
                .warnings
                .push(format!("Heroic discovery warning: {e}")),
        }
    }
    report.heroic_config_dir = heroic_dir;

    // 3. Custom games from config
    let custom_provider = custom::CustomProvider::new(config);
    if let Ok(mut games) = custom_provider.discover_games() {
        report.games.append(&mut games);
    }

    // Include any configured steam:/heroic: entries that aren't currently installed on disk
    // so users can still view/edit their saved configs.
    let existing_keys: std::collections::HashSet<String> =
        report.games.iter().map(|g| g.key.clone()).collect();
    for (key, cfg) in &config.games {
        if existing_keys.contains(key) {
            continue;
        }
        let launcher = LauncherKind::from_game_key(key);
        let raw_id = key
            .split_once(':')
            .map(|(_, id)| id.to_string())
            .unwrap_or_else(|| key.clone());
        let name = cfg
            .name
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(ToOwned::to_owned)
            .unwrap_or_else(|| raw_id.clone());
        report.games.push(DiscoveredGame {
            key: key.clone(),
            launcher,
            raw_id,
            name,
            install_dir: None,
            size_on_disk: None,
            cover_art_path: None,
            is_tool: false,
            existing_launch_options: None,
            has_gamerun_launch_option: false,
            runner_tag: Some("Configured (Not Installed)".to_string()),
        });
    }

    report.games.sort_by(|a, b| {
        a.name
            .to_ascii_lowercase()
            .cmp(&b.name.to_ascii_lowercase())
            .then_with(|| a.key.cmp(&b.key))
    });

    report
}
