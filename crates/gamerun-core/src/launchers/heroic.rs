use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};

use serde_json::Value;

use crate::config::home_dir_fallback;
use crate::error::Result;
use crate::launchers::{DiscoveredGame, LauncherKind, LauncherProvider};

pub fn detect_heroic_config(override_path: Option<&Path>) -> Option<PathBuf> {
    if let Some(p) = override_path
        && p.exists()
    {
        return Some(p.to_path_buf());
    }
    let home = home_dir_fallback();
    let candidates = [
        home.join(".config/heroic"),
        home.join(".var/app/com.heroicgameslauncher.hgl/config/heroic"),
    ];
    candidates.into_iter().find(|p| p.is_dir())
}

pub struct HeroicProvider {
    pub config_dir: PathBuf,
}

impl HeroicProvider {
    pub fn new(config_dir: PathBuf) -> Self {
        Self { config_dir }
    }
}

impl LauncherProvider for HeroicProvider {
    fn kind(&self) -> LauncherKind {
        LauncherKind::Heroic
    }

    fn discover_games(&self) -> Result<Vec<DiscoveredGame>> {
        let mut games = Vec::new();
        let mut seen: HashSet<String> = HashSet::new();

        // 1. Epic / Legendary
        self.discover_legendary(&mut games, &mut seen);
        // 2. GOG
        self.discover_gog(&mut games, &mut seen);
        // 3. Amazon / Nile
        self.discover_nile(&mut games, &mut seen);
        // 4. Sideloaded apps
        self.discover_sideload(&mut games, &mut seen);

        games.sort_by(|a, b| {
            a.name
                .to_ascii_lowercase()
                .cmp(&b.name.to_ascii_lowercase())
        });
        Ok(games)
    }
}

impl HeroicProvider {
    fn discover_legendary(&self, out: &mut Vec<DiscoveredGame>, seen: &mut HashSet<String>) {
        let path = self
            .config_dir
            .join("legendaryConfig/legendary/installed.json");
        let Some(val) = read_json_optional(&path) else {
            return;
        };
        let Some(map) = val.as_object() else {
            return;
        };
        for (app_name, entry) in map {
            if entry.get("is_dlc").and_then(Value::as_bool) == Some(true) {
                continue;
            }
            let key = format!("heroic:{app_name}");
            if !seen.insert(key.clone()) {
                continue;
            }
            let install_dir = entry
                .get("install_path")
                .and_then(Value::as_str)
                .filter(|s| !s.is_empty())
                .map(PathBuf::from);
            let name = entry
                .get("title")
                .and_then(Value::as_str)
                .filter(|s| !s.is_empty())
                .map(ToOwned::to_owned)
                .or_else(|| folder_name(install_dir.as_deref()))
                .unwrap_or_else(|| app_name.clone());
            let size_on_disk = parse_json_u64(entry.get("install_size"));

            out.push(DiscoveredGame {
                key,
                launcher: LauncherKind::Heroic,
                raw_id: app_name.clone(),
                name,
                install_dir,
                size_on_disk,
                cover_art_path: None,
                is_tool: false,
                existing_launch_options: None,
                has_gamerun_launch_option: false,
                runner_tag: Some("Epic".to_string()),
            });
        }
    }

    fn discover_gog(&self, out: &mut Vec<DiscoveredGame>, seen: &mut HashSet<String>) {
        let installed_path = self.config_dir.join("gog_store/installed.json");
        let Some(val) = read_json_optional(&installed_path) else {
            return;
        };
        let titles = self.load_library_titles("store_cache/gog_library.json");
        let items = val
            .get("installed")
            .and_then(Value::as_array)
            .or_else(|| val.as_array());
        let Some(items) = items else {
            return;
        };

        for entry in items {
            if entry.get("is_dlc").and_then(Value::as_bool) == Some(true) {
                continue;
            }
            let Some(app_name) = entry
                .get("appName")
                .or_else(|| entry.get("app_name"))
                .and_then(Value::as_str)
                .filter(|s| !s.is_empty())
            else {
                continue;
            };
            let key = format!("heroic:{app_name}");
            if !seen.insert(key.clone()) {
                continue;
            }
            let install_dir = entry
                .get("install_path")
                .and_then(Value::as_str)
                .filter(|s| !s.is_empty())
                .map(PathBuf::from);
            let name = titles
                .get(app_name)
                .cloned()
                .or_else(|| {
                    entry
                        .get("title")
                        .and_then(Value::as_str)
                        .filter(|s| !s.is_empty())
                        .map(ToOwned::to_owned)
                })
                .or_else(|| folder_name(install_dir.as_deref()))
                .unwrap_or_else(|| app_name.to_string());
            let size_on_disk = parse_json_u64(entry.get("install_size"));

            out.push(DiscoveredGame {
                key,
                launcher: LauncherKind::Heroic,
                raw_id: app_name.to_string(),
                name,
                install_dir,
                size_on_disk,
                cover_art_path: None,
                is_tool: false,
                existing_launch_options: None,
                has_gamerun_launch_option: false,
                runner_tag: Some("GOG".to_string()),
            });
        }
    }

    fn discover_nile(&self, out: &mut Vec<DiscoveredGame>, seen: &mut HashSet<String>) {
        let installed_path = self.config_dir.join("nile_config/nile/installed.json");
        let Some(val) = read_json_optional(&installed_path) else {
            return;
        };
        let titles = self.load_library_titles("store_cache/nile_library.json");
        let items = val
            .as_array()
            .or_else(|| val.get("installed").and_then(Value::as_array));
        let Some(items) = items else {
            return;
        };

        for entry in items {
            let Some(app_name) = entry
                .get("id")
                .or_else(|| entry.get("appName"))
                .or_else(|| entry.get("app_name"))
                .and_then(Value::as_str)
                .filter(|s| !s.is_empty())
            else {
                continue;
            };
            let key = format!("heroic:{app_name}");
            if !seen.insert(key.clone()) {
                continue;
            }
            let install_dir = entry
                .get("path")
                .or_else(|| entry.get("install_path"))
                .and_then(Value::as_str)
                .filter(|s| !s.is_empty())
                .map(PathBuf::from);
            let name = titles
                .get(app_name)
                .cloned()
                .or_else(|| {
                    entry
                        .get("title")
                        .and_then(Value::as_str)
                        .filter(|s| !s.is_empty())
                        .map(ToOwned::to_owned)
                })
                .or_else(|| folder_name(install_dir.as_deref()))
                .unwrap_or_else(|| app_name.to_string());
            let size_on_disk =
                parse_json_u64(entry.get("size").or_else(|| entry.get("install_size")));

            out.push(DiscoveredGame {
                key,
                launcher: LauncherKind::Heroic,
                raw_id: app_name.to_string(),
                name,
                install_dir,
                size_on_disk,
                cover_art_path: None,
                is_tool: false,
                existing_launch_options: None,
                has_gamerun_launch_option: false,
                runner_tag: Some("Amazon".to_string()),
            });
        }
    }

    fn discover_sideload(&self, out: &mut Vec<DiscoveredGame>, seen: &mut HashSet<String>) {
        let path = self.config_dir.join("sideload_apps/library.json");
        let Some(val) = read_json_optional(&path) else {
            return;
        };
        let items = val
            .get("games")
            .and_then(Value::as_array)
            .or_else(|| val.as_array());
        let Some(items) = items else {
            return;
        };

        for entry in items {
            let Some(app_name) = entry
                .get("app_name")
                .or_else(|| entry.get("appName"))
                .and_then(Value::as_str)
                .filter(|s| !s.is_empty())
            else {
                continue;
            };
            let key = format!("heroic:{app_name}");
            if !seen.insert(key.clone()) {
                continue;
            }
            let install_dir = entry
                .get("install")
                .and_then(|ins| ins.get("executable"))
                .and_then(Value::as_str)
                .filter(|s| !s.is_empty())
                .map(|exe| {
                    let p = PathBuf::from(exe);
                    p.parent().map(Path::to_path_buf).unwrap_or(p)
                })
                .or_else(|| {
                    entry
                        .get("folder_name")
                        .and_then(Value::as_str)
                        .filter(|s| !s.is_empty())
                        .map(PathBuf::from)
                });
            let name = entry
                .get("title")
                .and_then(Value::as_str)
                .filter(|s| !s.is_empty())
                .map(ToOwned::to_owned)
                .or_else(|| folder_name(install_dir.as_deref()))
                .unwrap_or_else(|| app_name.to_string());
            let cover_art_path = entry
                .get("art_cover")
                .or_else(|| entry.get("art_square"))
                .and_then(Value::as_str)
                .map(PathBuf::from)
                .filter(|p| p.is_file());

            out.push(DiscoveredGame {
                key,
                launcher: LauncherKind::Heroic,
                raw_id: app_name.to_string(),
                name,
                install_dir,
                size_on_disk: None,
                cover_art_path,
                is_tool: false,
                existing_launch_options: None,
                has_gamerun_launch_option: false,
                runner_tag: Some("Sideload".to_string()),
            });
        }
    }

    fn load_library_titles(&self, rel_path: &str) -> HashMap<String, String> {
        let mut map = HashMap::new();
        let path = self.config_dir.join(rel_path);
        let Some(val) = read_json_optional(&path) else {
            return map;
        };
        let items = val
            .get("games")
            .and_then(Value::as_array)
            .or_else(|| val.get("library").and_then(Value::as_array))
            .or_else(|| val.as_array());
        let Some(items) = items else {
            return map;
        };
        for item in items {
            let app_name = item
                .get("app_name")
                .or_else(|| item.get("appName"))
                .or_else(|| item.get("id"))
                .and_then(Value::as_str);
            let title = item.get("title").and_then(Value::as_str);
            if let (Some(a), Some(t)) = (app_name, title)
                && !a.is_empty()
                && !t.is_empty()
            {
                map.insert(a.to_string(), t.to_string());
            }
        }
        map
    }
}

fn read_json_optional(path: &Path) -> Option<Value> {
    let text = fs::read_to_string(path).ok()?;
    serde_json::from_str(&text).ok()
}

fn folder_name(path: Option<&Path>) -> Option<String> {
    path?.file_name()?.to_str().map(ToOwned::to_owned)
}

fn parse_json_u64(val: Option<&Value>) -> Option<u64> {
    let v = val?;
    if let Some(n) = v.as_u64() {
        return Some(n);
    }
    if let Some(s) = v.as_str() {
        return s.trim().parse::<u64>().ok();
    }
    None
}
