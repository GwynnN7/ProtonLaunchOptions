use std::collections::BTreeMap;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::error::{GamerunError, Result};

pub const SCHEMA_VERSION: u32 = 1;

fn default_schema_version() -> u32 {
    SCHEMA_VERSION
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum OverrideValue {
    Bool(bool),
    Choice(String),
}

impl Default for OverrideValue {
    fn default() -> Self {
        Self::Bool(false)
    }
}

impl OverrideValue {
    pub fn as_bool(&self) -> Option<bool> {
        match self {
            Self::Bool(b) => Some(*b),
            Self::Choice(_) => None,
        }
    }

    pub fn as_choice(&self) -> Option<&str> {
        match self {
            Self::Choice(s) => Some(s.as_str()),
            Self::Bool(_) => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum OptionKind {
    #[default]
    Toggle,
    Choice,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Slot {
    OuterWrapper,
    PreEnvWrapper,
    Env,
    InnerWrapper,
    GameArgs,
}

impl Slot {
    pub const ALL: [Slot; 5] = [
        Slot::OuterWrapper,
        Slot::PreEnvWrapper,
        Slot::Env,
        Slot::InnerWrapper,
        Slot::GameArgs,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Slot::OuterWrapper => "outer_wrapper",
            Slot::PreEnvWrapper => "pre_env_wrapper",
            Slot::Env => "env",
            Slot::InnerWrapper => "inner_wrapper",
            Slot::GameArgs => "game_args",
        }
    }

    pub fn display_name(self) -> &'static str {
        match self {
            Slot::OuterWrapper => "Outer Wrapper",
            Slot::PreEnvWrapper => "Pre-Env Wrapper",
            Slot::Env => "Environment Variables",
            Slot::InnerWrapper => "Inner Wrapper",
            Slot::GameArgs => "Game Arguments",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct InjectArgs {
    pub target: String,
    #[serde(default)]
    pub args: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct ChoiceDef {
    pub id: String,
    pub label: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cli_flag: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub slot: Option<Slot>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub args: Vec<String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub env: BTreeMap<String, String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub inject_args: Option<InjectArgs>,
}

/// Dynamic option definition.
/// Note: scalar & array fields MUST precede table/map/array-of-table fields
/// so `toml::to_string_pretty` never fails with `ValueAfterTable`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OptionDef {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub group: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    pub kind: OptionKind,
    #[serde(default)]
    pub priority: i32,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub when_session: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cli_flag: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub slot: Option<Slot>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub on_args: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub off_args: Vec<String>,
    #[serde(default)]
    pub global_default: OverrideValue,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub on_env: BTreeMap<String, String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub off_env: BTreeMap<String, String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub inject_args: Option<InjectArgs>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub choices: Vec<ChoiceDef>,
}

impl OptionDef {
    pub fn matches_session(&self, session: &str) -> bool {
        self.when_session.is_empty() || self.when_session.iter().any(|s| s == session)
    }

    pub fn new_toggle(
        id: impl Into<String>,
        name: impl Into<String>,
        group: impl Into<String>,
    ) -> Self {
        Self {
            id: id.into(),
            name: name.into(),
            group: group.into(),
            description: None,
            kind: OptionKind::Toggle,
            priority: 10,
            when_session: Vec::new(),
            cli_flag: None,
            slot: None,
            on_args: Vec::new(),
            off_args: Vec::new(),
            global_default: OverrideValue::Bool(false),
            on_env: BTreeMap::new(),
            off_env: BTreeMap::new(),
            inject_args: None,
            choices: Vec::new(),
        }
    }

    pub fn new_choice(
        id: impl Into<String>,
        name: impl Into<String>,
        group: impl Into<String>,
    ) -> Self {
        Self {
            id: id.into(),
            name: name.into(),
            group: group.into(),
            description: None,
            kind: OptionKind::Choice,
            priority: 10,
            when_session: Vec::new(),
            cli_flag: None,
            slot: None,
            on_args: Vec::new(),
            off_args: Vec::new(),
            global_default: OverrideValue::Choice("off".to_string()),
            on_env: BTreeMap::new(),
            off_env: BTreeMap::new(),
            inject_args: None,
            choices: vec![ChoiceDef {
                id: "off".to_string(),
                label: "Disabled".to_string(),
                ..Default::default()
            }],
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct PathsConfig {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub steam_root: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub heroic_config: Option<String>,
}

impl PathsConfig {
    pub fn is_empty(&self) -> bool {
        self.steam_root
            .as_deref()
            .is_none_or(|s| s.trim().is_empty())
            && self
                .heroic_config
                .as_deref()
                .is_none_or(|s| s.trim().is_empty())
    }

    pub fn steam_root_override(&self) -> Option<PathBuf> {
        self.steam_root
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(PathBuf::from)
    }

    pub fn heroic_config_override(&self) -> Option<PathBuf> {
        self.heroic_config
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(PathBuf::from)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct DefaultsConfig {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub preset: Option<String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub base_env: BTreeMap<String, String>,
}

impl DefaultsConfig {
    pub fn effective_preset(&self) -> Option<&str> {
        self.preset
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
    }
}

pub const DEFAULT_HOOK_TIMEOUT_MS: u64 = 5_000;

fn default_true() -> bool {
    true
}

fn default_hook_timeout_ms() -> u64 {
    DEFAULT_HOOK_TIMEOUT_MS
}

fn is_default_hook_timeout(v: &u64) -> bool {
    *v == DEFAULT_HOOK_TIMEOUT_MS
}

fn is_zero(v: &u64) -> bool {
    *v == 0
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HooksConfig {
    #[serde(default = "default_true")]
    pub enabled: bool,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub end_delay_ms: u64,
    #[serde(
        default = "default_hook_timeout_ms",
        skip_serializing_if = "is_default_hook_timeout"
    )]
    pub command_timeout_ms: u64,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub on_start: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub on_end: Vec<String>,
}

impl Default for HooksConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            end_delay_ms: 0,
            command_timeout_ms: DEFAULT_HOOK_TIMEOUT_MS,
            on_start: Vec::new(),
            on_end: Vec::new(),
        }
    }
}

impl HooksConfig {
    pub fn is_empty(&self) -> bool {
        self.enabled
            && self.end_delay_ms == 0
            && self.command_timeout_ms == DEFAULT_HOOK_TIMEOUT_MS
            && self.on_start.is_empty()
            && self.on_end.is_empty()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum HookOverrideMode {
    #[default]
    Append,
    Replace,
}

impl HookOverrideMode {
    pub fn is_append(&self) -> bool {
        *self == Self::Append
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct HooksOverride {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub enabled: Option<bool>,
    #[serde(default, skip_serializing_if = "HookOverrideMode::is_append")]
    pub mode: HookOverrideMode,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub end_delay_ms: Option<u64>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub on_start: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub on_end: Vec<String>,
}

pub type SessionHooksOverride = HooksOverride;

impl HooksOverride {
    pub fn is_empty(&self) -> bool {
        self.enabled.is_none()
            && self.mode == HookOverrideMode::Append
            && self.end_delay_ms.is_none()
            && self.on_start.is_empty()
            && self.on_end.is_empty()
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct SessionRule {
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub force: BTreeMap<String, OverrideValue>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub remap: BTreeMap<String, BTreeMap<String, String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hooks: Option<SessionHooksOverride>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct PresetConfig {
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(default)]
    pub custom_outer_wrappers: Vec<String>,
    #[serde(default)]
    pub custom_inner_wrappers: Vec<String>,
    #[serde(default)]
    pub custom_game_args: Vec<String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub overrides: BTreeMap<String, OverrideValue>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub custom_env: BTreeMap<String, String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hooks: Option<HooksOverride>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct GameConfig {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub preset: Option<String>,
    #[serde(default)]
    pub custom_outer_wrappers: Vec<String>,
    #[serde(default)]
    pub custom_inner_wrappers: Vec<String>,
    #[serde(default)]
    pub custom_game_args: Vec<String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub overrides: BTreeMap<String, OverrideValue>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub custom_env: BTreeMap<String, String>,
}

impl GameConfig {
    pub fn effective_preset(&self) -> Option<&str> {
        self.preset
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
    }

    pub fn is_empty(&self) -> bool {
        self.name.as_deref().is_none_or(|s| s.trim().is_empty())
            && self.effective_preset().is_none()
            && self.custom_outer_wrappers.is_empty()
            && self.custom_inner_wrappers.is_empty()
            && self.custom_game_args.is_empty()
            && self.overrides.is_empty()
            && self.custom_env.is_empty()
    }

    pub fn override_count(&self) -> usize {
        self.overrides.len()
            + usize::from(self.effective_preset().is_some())
            + self.custom_env.len()
            + self.custom_outer_wrappers.len()
            + self.custom_inner_wrappers.len()
            + self.custom_game_args.len()
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Config {
    #[serde(default = "default_schema_version")]
    pub schema_version: u32,
    #[serde(default, skip_serializing_if = "PathsConfig::is_empty")]
    pub paths: PathsConfig,
    #[serde(default)]
    pub defaults: DefaultsConfig,
    #[serde(default, skip_serializing_if = "HooksConfig::is_empty")]
    pub hooks: HooksConfig,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub session_rules: BTreeMap<String, SessionRule>,
    #[serde(default)]
    pub options: Vec<OptionDef>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub presets: BTreeMap<String, PresetConfig>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub games: BTreeMap<String, GameConfig>,
}

impl Default for Config {
    fn default() -> Self {
        Self::empty()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct OptionReferenceCounts {
    pub presets: usize,
    pub games: usize,
    pub session_rules: usize,
    pub inject_targets: usize,
}

impl OptionReferenceCounts {
    pub fn total(&self) -> usize {
        self.presets + self.games + self.session_rules + self.inject_targets
    }
}

impl Config {
    /// Clean empty valid config (`schema_version = 1`, zero hard-coded options/presets/games).
    pub fn empty() -> Self {
        Self {
            schema_version: SCHEMA_VERSION,
            paths: PathsConfig::default(),
            defaults: DefaultsConfig::default(),
            hooks: HooksConfig::default(),
            session_rules: BTreeMap::new(),
            options: Vec::new(),
            presets: BTreeMap::new(),
            games: BTreeMap::new(),
        }
    }

    pub fn from_toml_str(content: &str, path: &Path) -> Result<Self> {
        let cfg: Config =
            toml::from_str(content).map_err(|source| GamerunError::TomlDeserialize {
                path: path.to_path_buf(),
                source,
            })?;
        if cfg.schema_version != SCHEMA_VERSION {
            return Err(GamerunError::UnsupportedSchemaVersion(cfg.schema_version));
        }
        Ok(cfg)
    }

    pub fn to_toml_pretty(&self) -> Result<String> {
        Ok(toml::to_string_pretty(self)?)
    }

    /// Loads config from `path`. If the file does not exist, initializes an empty valid config
    /// and writes it atomically to `path`.
    pub fn load_or_init(path: &Path) -> Result<Self> {
        if !path.exists() {
            let empty = Self::empty();
            empty.save_atomic(path)?;
            return Ok(empty);
        }
        Self::load(path)
    }

    /// Loads config from `path`, returning an error if missing.
    pub fn load(path: &Path) -> Result<Self> {
        let content = fs::read_to_string(path).map_err(|source| GamerunError::Io {
            path: path.to_path_buf(),
            source,
        })?;
        Self::from_toml_str(&content, path)
    }

    /// Loads config from `path` if it exists, or returns an empty in-memory config without writing.
    pub fn load_or_empty_in_memory(path: &Path) -> Result<Self> {
        if !path.exists() {
            return Ok(Self::empty());
        }
        Self::load(path)
    }

    /// Atomically saves config to `path` (write temp file in same directory, sync, rename).
    pub fn save_atomic(&self, path: &Path) -> Result<()> {
        let content = self.to_toml_pretty()?;
        atomic_write(path, content.as_bytes())
    }

    pub fn find_option(&self, id: &str) -> Option<&OptionDef> {
        self.options.iter().find(|opt| opt.id == id)
    }

    pub fn find_option_mut(&mut self, id: &str) -> Option<&mut OptionDef> {
        self.options.iter_mut().find(|opt| opt.id == id)
    }

    /// Counts how many presets, games, session rules, and other options' `inject_args` reference `option_id`.
    pub fn count_option_references(&self, option_id: &str) -> OptionReferenceCounts {
        let presets = self
            .presets
            .values()
            .filter(|p| p.overrides.contains_key(option_id))
            .count();
        let games = self
            .games
            .values()
            .filter(|g| g.overrides.contains_key(option_id))
            .count();
        let session_rules = self
            .session_rules
            .values()
            .filter(|r| r.force.contains_key(option_id) || r.remap.contains_key(option_id))
            .count();
        let inject_targets = self
            .options
            .iter()
            .filter(|opt| opt.id != option_id)
            .filter(|opt| {
                opt.inject_args
                    .as_ref()
                    .is_some_and(|inj| inj.target == option_id)
                    || opt.choices.iter().any(|c| {
                        c.inject_args
                            .as_ref()
                            .is_some_and(|inj| inj.target == option_id)
                    })
            })
            .count();

        OptionReferenceCounts {
            presets,
            games,
            session_rules,
            inject_targets,
        }
    }

    /// Removes `option_id` from `options` and cleans up orphan overrides, session rules, and inject targets.
    pub fn delete_option_and_cleanup(&mut self, option_id: &str) -> bool {
        let before = self.options.len();
        self.options.retain(|opt| opt.id != option_id);
        if self.options.len() == before {
            return false;
        }
        for preset in self.presets.values_mut() {
            preset.overrides.remove(option_id);
        }
        for game in self.games.values_mut() {
            game.overrides.remove(option_id);
        }
        for rule in self.session_rules.values_mut() {
            rule.force.remove(option_id);
            rule.remap.remove(option_id);
        }
        for opt in &mut self.options {
            if opt
                .inject_args
                .as_ref()
                .is_some_and(|inj| inj.target == option_id)
            {
                opt.inject_args = None;
            }
            for choice in &mut opt.choices {
                if choice
                    .inject_args
                    .as_ref()
                    .is_some_and(|inj| inj.target == option_id)
                {
                    choice.inject_args = None;
                }
            }
        }
        true
    }

    /// Renames an option ID everywhere (presets, games, session rules, inject_args targets).
    pub fn rename_option_id(&mut self, old_id: &str, new_id: &str) -> bool {
        if old_id == new_id || new_id.is_empty() || self.find_option(new_id).is_some() {
            return false;
        }
        let Some(opt) = self.find_option_mut(old_id) else {
            return false;
        };
        opt.id = new_id.to_string();

        for preset in self.presets.values_mut() {
            if let Some(val) = preset.overrides.remove(old_id) {
                preset.overrides.insert(new_id.to_string(), val);
            }
        }
        for game in self.games.values_mut() {
            if let Some(val) = game.overrides.remove(old_id) {
                game.overrides.insert(new_id.to_string(), val);
            }
        }
        for rule in self.session_rules.values_mut() {
            if let Some(val) = rule.force.remove(old_id) {
                rule.force.insert(new_id.to_string(), val);
            }
            if let Some(val) = rule.remap.remove(old_id) {
                rule.remap.insert(new_id.to_string(), val);
            }
        }
        for opt in &mut self.options {
            if let Some(inj) = opt.inject_args.as_mut()
                && inj.target == old_id
            {
                inj.target = new_id.to_string();
            }
            for choice in &mut opt.choices {
                if let Some(inj) = choice.inject_args.as_mut()
                    && inj.target == old_id
                {
                    inj.target = new_id.to_string();
                }
            }
        }
        true
    }

    /// Removes a preset and clears any references to it from `[defaults]` and `[games]`.
    pub fn delete_preset_and_cleanup(&mut self, preset_id: &str) -> bool {
        if self.presets.remove(preset_id).is_none() {
            return false;
        }
        if self.defaults.effective_preset() == Some(preset_id) {
            self.defaults.preset = None;
        }
        for game in self.games.values_mut() {
            if game.effective_preset() == Some(preset_id) {
                game.preset = None;
            }
        }
        true
    }
}

pub fn default_config_path() -> PathBuf {
    if let Some(cfg) = dirs::config_dir() {
        return cfg.join("gamerun").join("config.toml");
    }
    home_dir_fallback()
        .join(".config")
        .join("gamerun")
        .join("config.toml")
}

pub fn default_state_dir() -> PathBuf {
    if let Some(state) = dirs::state_dir() {
        return state.join("gamerun");
    }
    home_dir_fallback()
        .join(".local")
        .join("state")
        .join("gamerun")
}

pub fn last_launch_log_path() -> PathBuf {
    default_state_dir().join("last_launch.log")
}

pub fn backups_dir() -> PathBuf {
    default_state_dir().join("backups")
}

pub fn home_dir_fallback() -> PathBuf {
    dirs::home_dir()
        .or_else(|| std::env::var_os("HOME").map(PathBuf::from))
        .unwrap_or_else(|| PathBuf::from("/tmp"))
}

pub fn sanitize_slug(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut prev_dash = false;
    for ch in input.trim().chars() {
        if ch.is_ascii_alphanumeric() {
            out.push(ch.to_ascii_lowercase());
            prev_dash = false;
        } else if (ch == '-' || ch == '_' || ch.is_whitespace()) && !prev_dash && !out.is_empty() {
            out.push('-');
            prev_dash = true;
        }
    }
    while out.ends_with('-') {
        out.pop();
    }
    out
}

pub fn atomic_write(path: &Path, bytes: &[u8]) -> Result<()> {
    let parent = path.parent().unwrap_or_else(|| Path::new("."));
    fs::create_dir_all(parent).map_err(|source| GamerunError::Io {
        path: parent.to_path_buf(),
        source,
    })?;

    let file_name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("gamerun");
    let pid = std::process::id();
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let tmp_path = parent.join(format!(".{file_name}.{pid}.{nanos}.tmp"));

    let mut file = fs::File::create(&tmp_path).map_err(|source| GamerunError::Io {
        path: tmp_path.clone(),
        source,
    })?;
    if let Err(source) = file.write_all(bytes).and_then(|()| file.sync_all()) {
        let _ = fs::remove_file(&tmp_path);
        return Err(GamerunError::Io {
            path: tmp_path,
            source,
        });
    }
    drop(file);

    fs::rename(&tmp_path, path).map_err(|source| {
        let _ = fs::remove_file(&tmp_path);
        GamerunError::Io {
            path: path.to_path_buf(),
            source,
        }
    })
}
