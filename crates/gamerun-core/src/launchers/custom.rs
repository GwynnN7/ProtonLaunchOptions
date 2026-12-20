use crate::config::Config;
use crate::error::Result;
use crate::launchers::{DiscoveredGame, LauncherKind, LauncherProvider};

pub struct CustomProvider<'a> {
    config: &'a Config,
}

impl<'a> CustomProvider<'a> {
    pub fn new(config: &'a Config) -> Self {
        Self { config }
    }
}

impl LauncherProvider for CustomProvider<'_> {
    fn kind(&self) -> LauncherKind {
        LauncherKind::Custom
    }

    fn discover_games(&self) -> Result<Vec<DiscoveredGame>> {
        let mut games = Vec::new();
        for (key, cfg) in &self.config.games {
            let Some(slug) = key.strip_prefix("custom:") else {
                continue;
            };
            let name = cfg
                .name
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(ToOwned::to_owned)
                .unwrap_or_else(|| slug.to_string());
            games.push(DiscoveredGame {
                key: key.clone(),
                launcher: LauncherKind::Custom,
                raw_id: slug.to_string(),
                name,
                install_dir: None,
                size_on_disk: None,
                cover_art_path: None,
                is_tool: false,
                existing_launch_options: None,
                has_gamerun_launch_option: false,
                runner_tag: None,
            });
        }
        games.sort_by(|a, b| {
            a.name
                .to_ascii_lowercase()
                .cmp(&b.name.to_ascii_lowercase())
        });
        Ok(games)
    }
}
