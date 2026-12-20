# ProtonLaunchOptions

A standalone, fully data-driven Linux game launch wrapper (`gamerun`) and native desktop GUI (`gamerun-gui`) built in Rust.

**Zero hard-coded options:** every wrapper binary, toggle, choice, environment variable, dynamic CLI flag, preset, and session rule lives in `~/.config/gamerun/config.toml` and is editable directly from `gamerun-gui`.

## Workspace Layout

- `crates/gamerun-core` — TOML config schema (`schema_version = 1`) & atomic persistence, option/preset/override/session-rule resolution engine, 5-slot command pipeline, placeholder expansion (`{home}`, `{monitor_hz}`, `{injected_args}`), dynamic CLI flag parser, and Steam / Heroic / Custom library discovery (plus safe `localconfig.vdf` patching).
- `crates/gamerun-cli` (`gamerun`) — Fast launcher wrapper linking zero GUI libraries; resolves the command, writes `~/.local/state/gamerun/last_launch.log`, and replaces itself via `exec()`.
- `crates/gamerun-gui` (`gamerun-gui`) — Native Linux desktop GUI built with **GTK4 + Libadwaita** (`io.github.gwynnn7.ProtonLaunchOptions`).
- `assets/` — FreeDesktop launcher entry (`gamerun-gui.desktop`) and scalable SVG app icon (`gamerun-gui.svg`).

## Installation

```bash
./install.sh
```

This compiles both release binaries, installs `gamerun` and `gamerun-gui` to `~/.local/bin/`, installs the SVG icon to `~/.local/share/icons/hicolor/scalable/apps/gamerun-gui.svg`, and creates `~/.local/share/applications/gamerun-gui.desktop`.

Ensure `~/.local/bin` is in your `PATH` (including for graphical sessions started by your display manager or Steam/Heroic).

## Launcher Setup

### Steam

1. **Per-game (manual):** Right-click a game -> **Properties** -> **General** -> **Launch Options**:
   ```text
   gamerun %command%
   ```
2. **Per-game or bulk (via GUI):** Close Steam completely, open `gamerun-gui`, and click **Apply `gamerun %command%` in Steam** (on a game) or **Steam Bulk Apply** (in the sidebar). `gamerun-gui` refuses to patch while Steam is running and always saves a timestamped backup of `localconfig.vdf` to `~/.local/state/gamerun/backups/` first.

`gamerun` automatically detects Steam games via `SteamAppId` (falling back to `SteamGameId`) as `steam:<appid>`.

### Heroic Games Launcher

Set `gamerun` **once** globally in Heroic:

- Open Heroic -> **Settings** -> **Game Defaults** -> **Advanced** -> **Wrapper** -> set to `gamerun`.

Heroic exports `HEROIC_APP_NAME` automatically and appends the game command, so `gamerun` resolves `heroic:<app_name>` profiles across Epic/Legendary, GOG, Amazon/Nile, and Sideloaded apps without per-game wrapper edits.

### Lutris, Bottles, Emulators & Manual CLI

Create a `custom:<slug>` entry in `gamerun-gui` (**+ Add Custom Game**) or invoke a reusable preset directly:

```bash
gamerun --game custom:my-emu -- /usr/bin/my-emu /path/to/rom
gamerun --preset low-latency -- ./my-game --fullscreen
```

Any option or choice in `config.toml` with a `cli_flag` automatically becomes a CLI flag (`--<flag>`, plus `--no-<flag>` for toggles). Flag parsing stops at `--` or the first non-flag game executable token:

```bash
gamerun --my-wrapper --no-other-flag --env CUSTOM_VAR=1 /path/to/game --game-arg
```

## Testing with `--dry-run`

Inspect the detected session, game profile, active preset, resolved options, environment variables, and exact final `argv` without launching anything:

```bash
# List dynamically configured options and presets from config.toml
gamerun --list-options
gamerun --list-presets

# Dry-run a Steam game in a specific session
SteamAppId=123456 gamerun --dry-run --session hyprland -- /bin/true

# Dry-run a preset with an alternate config file
gamerun --config /path/to/config.toml --dry-run --preset low-latency -- ./game
```

Every real launch also records its resolved summary to `~/.local/state/gamerun/last_launch.log` (keeping the last 20 launches).
