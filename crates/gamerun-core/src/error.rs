use std::path::PathBuf;
use thiserror::Error;

#[derive(Debug, Error)]
pub enum GamerunError {
    #[error("I/O error at {path}: {source}")]
    Io {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },

    #[error("Failed to parse config TOML at {path}: {source}")]
    TomlDeserialize {
        path: PathBuf,
        #[source]
        source: toml::de::Error,
    },

    #[error("Failed to serialize config TOML: {0}")]
    TomlSerialize(#[from] toml::ser::Error),

    #[error("Unsupported config schema_version {0} (expected {expected})", expected = crate::config::SCHEMA_VERSION)]
    UnsupportedSchemaVersion(u32),

    #[error("CLI parse error: {0}")]
    CliParse(String),

    #[error("VDF parse error: {0}")]
    VdfParse(String),

    #[error("Steam is currently running; close Steam completely before modifying localconfig.vdf")]
    SteamRunning,

    #[error("Steam userdata or localconfig.vdf not found: {0}")]
    SteamConfigNotFound(String),

    #[error("JSON parse error at {path}: {source}")]
    JsonParse {
        path: PathBuf,
        #[source]
        source: serde_json::Error,
    },
}

pub type Result<T> = std::result::Result<T, GamerunError>;
