use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};

use chrono::Local;

use crate::config::{atomic_write, home_dir_fallback};
use crate::error::{GamerunError, Result};
use crate::launchers::vdf::{
    VdfValue, find_steam_apps_obj, parse_vdf, patch_localconfig_launch_options,
};
use crate::launchers::{DiscoveredGame, LauncherKind, LauncherProvider};

pub const GAMERUN_STEAM_LAUNCH_OPTION: &str = "gamerun %command%";

pub fn detect_steam_root(override_path: Option<&Path>) -> Option<PathBuf> {
    if let Some(p) = override_path
        && p.exists()
    {
        return Some(p.to_path_buf());
    }
    let home = home_dir_fallback();
    let candidates = [
        home.join(".local/share/Steam"),
        home.join(".steam/steam"),
        home.join(".var/app/com.valvesoftware.Steam/.local/share/Steam"),
    ];
    candidates
        .into_iter()
        .find(|p| p.join("steamapps").exists() || p.join("userdata").exists())
}

pub fn list_steam_user_ids(steam_root: &Path) -> Vec<String> {
    let userdata = steam_root.join("userdata");
    let Ok(entries) = fs::read_dir(&userdata) else {
        return Vec::new();
    };
    let mut users: Vec<(std::time::SystemTime, String)> = Vec::new();
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        if !name.chars().all(|c| c.is_ascii_digit()) || name == "0" {
            continue;
        }
        let localconfig = entry.path().join("config/localconfig.vdf");
        if localconfig.is_file() {
            let mtime = fs::metadata(&localconfig)
                .and_then(|m| m.modified())
                .unwrap_or(std::time::SystemTime::UNIX_EPOCH);
            users.push((mtime, name));
        }
    }
    // Most recently modified user first.
    users.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
    users.into_iter().map(|(_, id)| id).collect()
}

pub fn localconfig_path(steam_root: &Path, user_id: &str) -> PathBuf {
    steam_root
        .join("userdata")
        .join(user_id)
        .join("config")
        .join("localconfig.vdf")
}

pub fn parse_library_folders(steam_root: &Path) -> Vec<PathBuf> {
    let mut folders: Vec<PathBuf> = Vec::new();
    let mut seen: HashSet<PathBuf> = HashSet::new();

    let mut push_folder = |p: PathBuf| {
        let canonical = fs::canonicalize(&p).unwrap_or_else(|_| p.clone());
        if seen.insert(canonical) {
            folders.push(p);
        }
    };

    push_folder(steam_root.to_path_buf());

    let vdf_path = steam_root.join("steamapps/libraryfolders.vdf");
    if let Ok(content) = fs::read_to_string(&vdf_path)
        && let Ok(root) = parse_vdf(&content)
        && let Some(lf) = root
            .get_obj_ci("libraryfolders")
            .or_else(|| root.get_obj_ci("LibraryFolders"))
    {
        for entry in &lf.entries {
            if !entry.key.chars().all(|c| c.is_ascii_digit()) {
                continue;
            }
            match &entry.value {
                VdfValue::Str { value, .. } => {
                    if !value.is_empty() {
                        push_folder(PathBuf::from(value));
                    }
                }
                VdfValue::Obj(obj) => {
                    if let Some(p) = obj.get_str_ci("path")
                        && !p.is_empty()
                    {
                        push_folder(PathBuf::from(p));
                    }
                }
            }
        }
    }

    folders
}

pub fn read_launch_options(steam_root: &Path, user_id: &str) -> Result<BTreeMap<String, String>> {
    let path = localconfig_path(steam_root, user_id);
    if !path.is_file() {
        return Err(GamerunError::SteamConfigNotFound(
            path.to_string_lossy().into_owned(),
        ));
    }
    let content = fs::read_to_string(&path).map_err(|source| GamerunError::Io {
        path: path.clone(),
        source,
    })?;
    parse_launch_options_from_vdf(&content)
}

pub fn parse_launch_options_from_vdf(vdf_text: &str) -> Result<BTreeMap<String, String>> {
    let root = parse_vdf(vdf_text)?;
    let mut map = BTreeMap::new();
    if let Some(apps) = find_steam_apps_obj(&root) {
        for entry in &apps.entries {
            if let VdfValue::Obj(app_obj) = &entry.value
                && let Some(lo) = app_obj.get_str_ci("LaunchOptions")
            {
                map.insert(entry.key.clone(), lo.to_string());
            }
        }
    }
    Ok(map)
}

pub fn is_steam_running() -> bool {
    let Ok(entries) = fs::read_dir("/proc") else {
        return false;
    };
    for entry in entries.flatten() {
        let name = entry.file_name();
        let Some(name_str) = name.to_str() else {
            continue;
        };
        if !name_str.chars().all(|c| c.is_ascii_digit()) {
            continue;
        }
        if let Ok(comm) = fs::read_to_string(entry.path().join("comm"))
            && comm.trim() == "steam"
        {
            return true;
        }
    }
    false
}

#[derive(Debug, Clone)]
pub struct SteamPatchResult {
    pub backup_path: PathBuf,
    pub patched_count: usize,
}

/// Applies `gamerun %command%` to the specified Steam `app_ids` in `localconfig.vdf`.
/// Refuses if Steam is running, always writes a timestamped backup first, and saves atomically.
pub fn apply_gamerun_launch_options(
    steam_root: &Path,
    user_id: &str,
    app_ids: &[String],
    backups_dir: &Path,
) -> Result<SteamPatchResult> {
    if is_steam_running() {
        return Err(GamerunError::SteamRunning);
    }
    apply_gamerun_launch_options_unchecked(steam_root, user_id, app_ids, backups_dir)
}

/// Same as `apply_gamerun_launch_options` without checking `/proc` (useful for unit tests).
pub fn apply_gamerun_launch_options_unchecked(
    steam_root: &Path,
    user_id: &str,
    app_ids: &[String],
    backups_dir: &Path,
) -> Result<SteamPatchResult> {
    let vdf_path = localconfig_path(steam_root, user_id);
    if !vdf_path.is_file() {
        return Err(GamerunError::SteamConfigNotFound(
            vdf_path.to_string_lossy().into_owned(),
        ));
    }

    let original = fs::read_to_string(&vdf_path).map_err(|source| GamerunError::Io {
        path: vdf_path.clone(),
        source,
    })?;

    // Save timestamped backup before modifying anything.
    let timestamp = Local::now().format("%Y%m%d_%H%M%S");
    let backup_path = backups_dir.join(format!("localconfig_{user_id}_{timestamp}.vdf"));
    atomic_write(&backup_path, original.as_bytes())?;

    let updates: Vec<(String, String)> = app_ids
        .iter()
        .map(|id| (id.clone(), GAMERUN_STEAM_LAUNCH_OPTION.to_string()))
        .collect();
    let patched = patch_localconfig_launch_options(&original, &updates)?;
    atomic_write(&vdf_path, patched.as_bytes())?;

    Ok(SteamPatchResult {
        backup_path,
        patched_count: app_ids.len(),
    })
}

pub fn find_cover_art(steam_root: &Path, app_id: &str) -> Option<PathBuf> {
    let cache = steam_root.join("appcache/librarycache");
    let direct_candidates = [
        cache.join(format!("{app_id}_header.jpg")),
        cache.join(app_id).join("header.jpg"),
        cache.join(format!("{app_id}_library_600x900.jpg")),
        cache.join(app_id).join("library_600x900.jpg"),
    ];
    for c in direct_candidates {
        if c.is_file() {
            return Some(c);
        }
    }
    // Newer Steam client sometimes nests cover art inside `appcache/librarycache/<appid>/<hash>/header.jpg`.
    let app_dir = cache.join(app_id);
    if let Ok(entries) = fs::read_dir(&app_dir) {
        for entry in entries.flatten() {
            let candidate = entry.path().join("header.jpg");
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }
    None
}

pub fn is_steam_runtime_or_tool(app_id: &str, name: &str) -> bool {
    if app_id == "228980" {
        return true; // Steamworks Common Redistributables
    }
    let lower = name.trim().to_ascii_lowercase();
    lower == "proton"
        || lower.starts_with("proton ")
        || lower.starts_with("proton-")
        || lower.starts_with("steam linux runtime")
        || lower.contains("steamworks common redistributables")
        || lower.contains("proton battleye runtime")
        || lower.contains("proton easyanticheat runtime")
        || lower.contains("original soundtrack")
        || lower.ends_with(" soundtrack")
        || lower.ends_with("- soundtrack")
        || lower.ends_with("(soundtrack)")
        || lower.ends_with(" ost")
        || lower.ends_with("(ost)")
        || lower.ends_with(" dedicated server")
}

/// Reads `appcache/appinfo.vdf` (binary VDF v27, v28, and v29 with string table)
/// and returns a map of `appid -> common.type` (lowercased, e.g. `"game"`, `"music"`, `"tool"`, `"dlc"`).
/// Only decodes entries matching `wanted_app_ids`, skipping all other records in O(1).
pub fn read_appinfo_types(
    steam_root: &Path,
    wanted_app_ids: &HashSet<u32>,
) -> HashMap<u32, String> {
    if wanted_app_ids.is_empty() {
        return HashMap::new();
    }
    let path = steam_root.join("appcache/appinfo.vdf");
    let Ok(bytes) = fs::read(&path) else {
        return HashMap::new();
    };
    parse_appinfo_vdf_types(&bytes, wanted_app_ids)
}

pub fn parse_appinfo_vdf_types(
    bytes: &[u8],
    wanted_app_ids: &HashSet<u32>,
) -> HashMap<u32, String> {
    const MAGIC_V27: u32 = 0x0756_4427;
    const MAGIC_V28: u32 = 0x0756_4428;
    const MAGIC_V29: u32 = 0x0756_4429;

    let mut out = HashMap::new();
    if bytes.len() < 8 {
        return out;
    }

    let magic = u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]);
    let (mut pos, per_app_header_len, string_table) = match magic {
        MAGIC_V27 => (8usize, 40usize, None),
        MAGIC_V28 => (8usize, 60usize, None),
        MAGIC_V29 => {
            if bytes.len() < 16 {
                return out;
            }
            let st_off = u64::from_le_bytes([
                bytes[8], bytes[9], bytes[10], bytes[11], bytes[12], bytes[13], bytes[14],
                bytes[15],
            ]) as usize;
            let Some(table) = parse_v29_string_table(bytes, st_off) else {
                return out;
            };
            (16usize, 60usize, Some(table))
        }
        _ => return out,
    };

    while pos + 8 <= bytes.len() {
        let app_id =
            u32::from_le_bytes([bytes[pos], bytes[pos + 1], bytes[pos + 2], bytes[pos + 3]]);
        if app_id == 0 {
            break;
        }
        let size = u32::from_le_bytes([
            bytes[pos + 4],
            bytes[pos + 5],
            bytes[pos + 6],
            bytes[pos + 7],
        ]) as usize;
        let record_start = pos + 8;
        let Some(record_end) = record_start.checked_add(size) else {
            break;
        };
        if record_end > bytes.len() {
            break;
        }

        if wanted_app_ids.contains(&app_id)
            && let Some(vdf_start) = record_start.checked_add(per_app_header_len)
            && vdf_start < record_end
            && let Some(app_type) = extract_common_type_from_bvdf(
                &bytes[vdf_start..record_end],
                string_table.as_deref(),
            )
        {
            out.insert(app_id, app_type.to_ascii_lowercase());
            if out.len() == wanted_app_ids.len() {
                break;
            }
        }

        pos = record_end;
    }

    out
}

fn parse_v29_string_table(bytes: &[u8], offset: usize) -> Option<Vec<String>> {
    if offset + 4 > bytes.len() {
        return None;
    }
    let count = u32::from_le_bytes([
        bytes[offset],
        bytes[offset + 1],
        bytes[offset + 2],
        bytes[offset + 3],
    ]) as usize;
    let mut pos = offset + 4;
    let mut table = Vec::with_capacity(count.min(65536));
    for _ in 0..count {
        let end = bytes.get(pos..)?.iter().position(|&b| b == 0)?;
        let s = String::from_utf8_lossy(&bytes[pos..pos + end]).into_owned();
        table.push(s);
        pos += end + 1;
    }
    Some(table)
}

fn extract_common_type_from_bvdf(data: &[u8], string_table: Option<&[String]>) -> Option<String> {
    let mut pos = 0usize;
    let mut found = None;
    walk_bvdf_obj(data, &mut pos, string_table, 0, false, false, &mut found);
    found
}

fn read_bvdf_key<'a>(
    data: &'a [u8],
    pos: &mut usize,
    string_table: Option<&'a [String]>,
) -> Option<&'a str> {
    if let Some(table) = string_table {
        if *pos + 4 > data.len() {
            return None;
        }
        let idx = u32::from_le_bytes([data[*pos], data[*pos + 1], data[*pos + 2], data[*pos + 3]])
            as usize;
        *pos += 4;
        table.get(idx).map(String::as_str)
    } else {
        let nul = data.get(*pos..)?.iter().position(|&b| b == 0)?;
        let slice = &data[*pos..*pos + nul];
        *pos += nul + 1;
        std::str::from_utf8(slice).ok()
    }
}

fn walk_bvdf_obj(
    data: &[u8],
    pos: &mut usize,
    string_table: Option<&[String]>,
    depth: usize,
    in_appinfo: bool,
    in_common: bool,
    found: &mut Option<String>,
) {
    while *pos < data.len() && found.is_none() {
        let tag = data[*pos];
        *pos += 1;
        if tag == 0x08 {
            return;
        }
        let Some(key) = read_bvdf_key(data, pos, string_table) else {
            return;
        };
        match tag {
            0x00 => {
                let next_appinfo =
                    in_appinfo || (depth == 0 && key.eq_ignore_ascii_case("appinfo"));
                let next_common =
                    in_common || (next_appinfo && depth == 1 && key.eq_ignore_ascii_case("common"));
                walk_bvdf_obj(
                    data,
                    pos,
                    string_table,
                    depth + 1,
                    next_appinfo,
                    next_common,
                    found,
                );
            }
            0x01 => {
                let Some(nul) = data
                    .get(*pos..)
                    .and_then(|s| s.iter().position(|&b| b == 0))
                else {
                    return;
                };
                if in_common && depth == 2 && key.eq_ignore_ascii_case("type") {
                    *found = Some(String::from_utf8_lossy(&data[*pos..*pos + nul]).into_owned());
                }
                *pos += nul + 1;
            }
            0x02..=0x04 | 0x06 => {
                if *pos + 4 > data.len() {
                    return;
                }
                *pos += 4;
            }
            0x05 => {
                // UTF-16LE null-terminated string
                while *pos + 2 <= data.len() {
                    let lo = data[*pos];
                    let hi = data[*pos + 1];
                    *pos += 2;
                    if lo == 0 && hi == 0 {
                        break;
                    }
                }
            }
            0x07 | 0x0A => {
                if *pos + 8 > data.len() {
                    return;
                }
                *pos += 8;
            }
            _ => return,
        }
    }
}

pub struct SteamProvider {
    pub steam_root: PathBuf,
    pub user_id: Option<String>,
}

impl SteamProvider {
    pub fn new(steam_root: PathBuf, user_id: Option<String>) -> Self {
        Self {
            steam_root,
            user_id,
        }
    }
}

impl LauncherProvider for SteamProvider {
    fn kind(&self) -> LauncherKind {
        LauncherKind::Steam
    }

    fn discover_games(&self) -> Result<Vec<DiscoveredGame>> {
        let launch_opts = self
            .user_id
            .as_deref()
            .and_then(|uid| read_launch_options(&self.steam_root, uid).ok())
            .unwrap_or_default();

        struct RawManifest {
            app_id: String,
            name: String,
            install_dir: Option<PathBuf>,
            is_music_dir: bool,
            size_on_disk: Option<u64>,
        }

        let libraries = parse_library_folders(&self.steam_root);
        let mut seen_app_ids: HashSet<String> = HashSet::new();
        let mut raw_manifests: Vec<RawManifest> = Vec::new();
        let mut numeric_ids: HashSet<u32> = HashSet::new();

        for lib in libraries {
            let steamapps = lib.join("steamapps");
            let Ok(entries) = fs::read_dir(&steamapps) else {
                continue;
            };
            for entry in entries.flatten() {
                let fname = entry.file_name().to_string_lossy().into_owned();
                if !fname.starts_with("appmanifest_") || !fname.ends_with(".acf") {
                    continue;
                }
                let Ok(content) = fs::read_to_string(entry.path()) else {
                    continue;
                };
                let Ok(root) = parse_vdf(&content) else {
                    continue;
                };
                let Some(state) = root.get_obj_ci("AppState") else {
                    continue;
                };
                let Some(app_id) = state.get_str_ci("appid") else {
                    continue;
                };
                if app_id.is_empty() || !seen_app_ids.insert(app_id.to_string()) {
                    continue;
                }
                if let Ok(id_num) = app_id.parse::<u32>() {
                    numeric_ids.insert(id_num);
                }
                let name = state
                    .get_str_ci("name")
                    .map(ToOwned::to_owned)
                    .unwrap_or_else(|| format!("Steam App {app_id}"));
                let raw_installdir = state.get_str_ci("installdir").filter(|d| !d.is_empty());
                let (install_dir, is_music_dir) = match raw_installdir {
                    Some(d) => {
                        let common = steamapps.join("common").join(d);
                        let music = steamapps.join("music").join(d);
                        if !common.exists() && music.exists() {
                            (Some(music), true)
                        } else {
                            (Some(common), false)
                        }
                    }
                    None => (None, false),
                };
                let size_on_disk = state
                    .get_str_ci("SizeOnDisk")
                    .and_then(|s| s.parse::<u64>().ok());
                raw_manifests.push(RawManifest {
                    app_id: app_id.to_string(),
                    name,
                    install_dir,
                    is_music_dir,
                    size_on_disk,
                });
            }
        }

        let appinfo_types = read_appinfo_types(&self.steam_root, &numeric_ids);
        let mut games = Vec::with_capacity(raw_manifests.len());

        for RawManifest {
            app_id,
            name,
            install_dir,
            is_music_dir,
            size_on_disk,
        } in raw_manifests
        {
            let appinfo_type = app_id
                .parse::<u32>()
                .ok()
                .and_then(|n| appinfo_types.get(&n))
                .map(String::as_str);

            let is_non_game = match appinfo_type {
                Some(t) => !matches!(t, "game" | "demo"),
                None => is_music_dir || is_steam_runtime_or_tool(&app_id, &name),
            };
            let cover_art_path = find_cover_art(&self.steam_root, &app_id);
            let existing_launch_options = launch_opts.get(&app_id).cloned();
            let has_gamerun_launch_option = existing_launch_options
                .as_deref()
                .is_some_and(|lo| lo.contains("gamerun"));

            games.push(DiscoveredGame {
                key: format!("steam:{app_id}"),
                launcher: LauncherKind::Steam,
                raw_id: app_id,
                name,
                install_dir,
                size_on_disk,
                cover_art_path,
                is_tool: is_non_game,
                existing_launch_options,
                has_gamerun_launch_option,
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
