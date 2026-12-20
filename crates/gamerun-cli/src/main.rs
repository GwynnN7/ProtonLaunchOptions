use std::os::unix::process::CommandExt;
use std::path::PathBuf;
use std::process::{Command, ExitCode};

use gamerun_core::config::{
    Config, OptionKind, OverrideValue, default_config_path, default_state_dir, last_launch_log_path,
};
use gamerun_core::hooks::{ActiveSessionGuard, run_shell_hooks};
use gamerun_core::resolve::{
    ResolveRequest, RuntimeContext, append_launch_error_log, append_launch_log,
    extract_config_path_from_args, parse_cli_args, resolve_command, validate_executables,
};

struct LaunchFailure {
    title: String,
    summary: String,
    details: String,
    game_key: Option<String>,
    show_dialog: bool,
}

impl LaunchFailure {
    fn new(
        title: impl Into<String>,
        summary: impl Into<String>,
        details: impl Into<String>,
        game_key: Option<String>,
        show_dialog: bool,
    ) -> Self {
        Self {
            title: title.into(),
            summary: summary.into(),
            details: details.into(),
            game_key,
            show_dialog,
        }
    }
}

fn main() -> ExitCode {
    match run() {
        Ok(code) => code,
        Err(failure) => {
            eprintln!("gamerun: {}: {}", failure.title, failure.summary);
            if !failure.details.trim().is_empty() {
                eprintln!("{}", failure.details);
            }

            let log_path = last_launch_log_path();
            let _ = append_launch_error_log(
                &log_path,
                &format!("{} — {}", failure.title, failure.summary),
                &failure.details,
            );

            if failure.show_dialog {
                show_error_window(&failure);
            }
            ExitCode::FAILURE
        }
    }
}

fn run() -> Result<ExitCode, LaunchFailure> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let is_dry_run_flag = args.iter().any(|a| a == "--dry-run");

    // Pre-scan for `--config <path>` before loading config so dynamic flags come from that file.
    let explicit_cfg = extract_config_path_from_args(&args);
    let config_path = explicit_cfg.clone().unwrap_or_else(default_config_path);

    let is_help_or_version = args
        .first()
        .is_some_and(|a| matches!(a.as_str(), "-h" | "--help" | "-V" | "--version"));

    let config = if explicit_cfg.is_some() {
        Config::load(&config_path).map_err(|e| {
            LaunchFailure::new(
                "Configuration Error",
                format!("Could not load config at {}", config_path.display()),
                e.to_string(),
                None,
                !is_dry_run_flag,
            )
        })?
    } else if is_help_or_version {
        Config::load_or_empty_in_memory(&config_path).unwrap_or_else(|_| Config::empty())
    } else {
        Config::load_or_init(&config_path).map_err(|e| {
            LaunchFailure::new(
                "Configuration Error",
                format!("Could not load or initialize {}", config_path.display()),
                e.to_string(),
                None,
                !is_dry_run_flag,
            )
        })?
    };

    let parsed = parse_cli_args(&args, &config).map_err(|e| {
        LaunchFailure::new(
            "Invalid Launch Arguments",
            e.to_string(),
            format!("Arguments: {}", args.join(" ")),
            None,
            !is_dry_run_flag,
        )
    })?;

    if parsed.show_version {
        println!("gamerun {}", env!("CARGO_PKG_VERSION"));
        return Ok(ExitCode::SUCCESS);
    }

    if parsed.show_help {
        print_help(&config);
        return Ok(ExitCode::SUCCESS);
    }

    if parsed.list_options {
        print_options(&config);
        return Ok(ExitCode::SUCCESS);
    }

    if parsed.list_presets {
        print_presets(&config);
        return Ok(ExitCode::SUCCESS);
    }

    let ctx = RuntimeContext::from_system_env();
    let req = ResolveRequest::from(&parsed);
    let resolved = resolve_command(&config, &req, &ctx);

    if parsed.dry_run {
        print!("{}", resolved.format_summary());
        return Ok(ExitCode::SUCCESS);
    }

    if resolved.argv.is_empty() {
        return Err(LaunchFailure::new(
            "No Game Command Specified",
            "gamerun was invoked without a game command to run.",
            "Usage:\n  Steam:  gamerun %command%\n  Heroic: gamerun (in Wrapper field)\n  Manual: gamerun [FLAGS] [--] <command...>",
            resolved.game_key.clone(),
            false,
        ));
    }

    // Pre-flight check every active wrapper executable before `exec()` so missing wrappers
    // (even nested behind `app2unit` or `game-performance`) produce a clear error dialog.
    let exec_errors = validate_executables(&resolved);
    if !exec_errors.is_empty() {
        let bullet_list = exec_errors
            .iter()
            .map(|e| format!("• {}", e.format_human()))
            .collect::<Vec<_>>()
            .join("\n");
        let details = format!(
            "{bullet_list}\n\nResolved command:\n{}",
            resolved.format_shell_preview()
        );
        let summary = if exec_errors.len() == 1 {
            format!(
                "A required launch wrapper could not be executed ({}). Disable or fix it in ProtonLaunchOptions.",
                exec_errors[0].binary
            )
        } else {
            format!(
                "{} launch wrappers could not be executed. Disable or fix them in ProtonLaunchOptions.",
                exec_errors.len()
            )
        };
        return Err(LaunchFailure::new(
            "Missing or Invalid Wrapper",
            summary,
            details,
            resolved.game_key.clone(),
            true,
        ));
    }

    let log_path = last_launch_log_path();
    if let Err(err) = append_launch_log(&log_path, &resolved) {
        eprintln!(
            "gamerun: warning: failed to write launch log to {}: {err}",
            log_path.display()
        );
    }

    let mut cmd = Command::new(&resolved.argv[0]);
    cmd.args(&resolved.argv[1..]);
    if !resolved.uses_env_wrapper && !resolved.process_env.is_empty() {
        cmd.envs(&resolved.process_env);
    }

    // If no `on_end` hooks are active, run any `on_start` hooks and directly `exec()`
    // so `gamerun` stays zero-overhead during gameplay.
    if resolved.hooks.is_empty() || resolved.hooks.on_end.is_empty() {
        if !resolved.hooks.is_empty() && !resolved.hooks.on_start.is_empty() {
            run_shell_hooks(
                "on_start",
                &resolved.hooks.on_start,
                std::time::Duration::from_millis(resolved.hooks.command_timeout_ms),
            );
        }
        let exec_err = cmd.exec();
        return Err(LaunchFailure::new(
            "Failed to Launch Game",
            format!("Could not execute '{}': {exec_err}", resolved.argv[0]),
            format!("Resolved command:\n{}", resolved.format_shell_preview()),
            resolved.game_key.clone(),
            true,
        ));
    }

    // Lifecycle hooks with `on_end`: track active game PIDs via file lock, spawn child,
    // wait for exit, then run `on_end` once the last active game finishes.
    let guard = ActiveSessionGuard::acquire(default_state_dir(), resolved.hooks.clone());
    let mut child = match cmd.spawn() {
        Ok(c) => c,
        Err(spawn_err) => {
            guard.finish();
            return Err(LaunchFailure::new(
                "Failed to Launch Game",
                format!("Could not execute '{}': {spawn_err}", resolved.argv[0]),
                format!("Resolved command:\n{}", resolved.format_shell_preview()),
                resolved.game_key.clone(),
                true,
            ));
        }
    };

    let status = child.wait();
    guard.finish();

    match status {
        Ok(s) => {
            let code = s.code().unwrap_or(1).clamp(0, 255) as u8;
            Ok(ExitCode::from(code))
        }
        Err(wait_err) => Err(LaunchFailure::new(
            "Game Process Error",
            format!(
                "Failed while waiting for '{}': {wait_err}",
                resolved.argv[0]
            ),
            format!("Resolved command:\n{}", resolved.format_shell_preview()),
            resolved.game_key.clone(),
            true,
        )),
    }
}

fn has_graphical_display() -> bool {
    let suppressed =
        std::env::var_os("GAMERUN_NO_ERROR_DIALOG").is_some_and(|v| !v.is_empty() && v != "0");
    if suppressed {
        return false;
    }
    let has_wayland = std::env::var_os("WAYLAND_DISPLAY").is_some_and(|v| !v.is_empty());
    let has_x11 = std::env::var_os("DISPLAY").is_some_and(|v| !v.is_empty());
    let has_broadway = std::env::var_os("BROADWAY_DISPLAY").is_some_and(|v| !v.is_empty());
    has_wayland || has_x11 || has_broadway
}

fn find_gamerun_gui_bin() -> PathBuf {
    if let Ok(cur) = std::env::current_exe()
        && let Some(dir) = cur.parent()
    {
        let sibling = dir.join("gamerun-gui");
        if sibling.is_file() {
            return sibling;
        }
    }
    PathBuf::from("gamerun-gui")
}

fn show_error_window(failure: &LaunchFailure) {
    if !has_graphical_display() {
        return;
    }

    // 1. Primary: native Libadwaita error window via `gamerun-gui --error-dialog`.
    let gui_bin = find_gamerun_gui_bin();
    let mut cmd = Command::new(gui_bin);
    cmd.arg("--error-dialog")
        .arg("--title")
        .arg(&failure.title)
        .arg("--summary")
        .arg(&failure.summary)
        .arg("--details")
        .arg(&failure.details);
    if let Some(ref gkey) = failure.game_key {
        cmd.arg("--game").arg(gkey);
    }
    if let Ok(status) = cmd.status()
        && status.success()
    {
        return;
    }

    // 2. Fallback: zenity / kdialog / notify-send
    let plain_text = if failure.details.trim().is_empty() {
        format!("{}\n\n{}", failure.title, failure.summary)
    } else {
        format!(
            "{}\n\n{}\n\n{}",
            failure.title, failure.summary, failure.details
        )
    };

    if Command::new("zenity")
        .args([
            "--error",
            "--title=ProtonLaunchOptions — Launch Failed",
            &format!("--text={plain_text}"),
        ])
        .status()
        .is_ok_and(|s| s.success())
    {
        return;
    }

    if Command::new("kdialog")
        .args([
            "--title",
            "ProtonLaunchOptions — Launch Failed",
            "--error",
            &plain_text,
        ])
        .status()
        .is_ok_and(|s| s.success())
    {
        return;
    }

    let _ = Command::new("notify-send")
        .args([
            "-u",
            "critical",
            &format!("ProtonLaunchOptions: {}", failure.title),
            &failure.summary,
        ])
        .status();
}

fn print_help(config: &Config) {
    println!(
        "gamerun {} — data-driven game launch wrapper",
        env!("CARGO_PKG_VERSION")
    );
    println!();
    println!("USAGE:");
    println!("  Steam:    gamerun %command%");
    println!("  Heroic:   gamerun   (in Wrapper field)");
    println!("  Manual:   gamerun [FLAGS] [--] <command...>");
    println!();
    println!("BUILT-IN FLAGS:");
    println!(
        "  --dry-run                       Print resolved session, env, and argv without executing"
    );
    println!("  --preset <id>                   Use a named preset from config.toml");
    println!(
        "  --game <key>                    Explicit game key (steam:<id>, heroic:<name>, custom:<slug>)"
    );
    println!("  --launcher <steam|heroic|custom> Restrict launcher auto-detection");
    println!(
        "  --session <name>                Override detected session (default: hyprland or steamos)"
    );
    println!("  --no-session-rules              Skip [session_rules.<session>] force/remap rules");
    println!("  --no-hooks                      Skip on_start and on_end lifecycle hooks");
    println!("  --config <path>                 Use an alternate config.toml path");
    println!("  --env <KEY=VALUE>               Set an environment variable (repeatable)");
    println!(
        "  --list-options                  List dynamic options and CLI flags from config.toml"
    );
    println!("  --list-presets                  List presets from config.toml");
    println!("  -h, --help                      Show this help message");
    println!("  -V, --version                   Show version");
    println!();
    println!(
        "DYNAMIC FLAGS (from config.toml): {} option(s) configured. Run `--list-options` to inspect.",
        config.options.len()
    );
}

fn print_options(config: &Config) {
    if config.options.is_empty() {
        println!("No options configured in config.toml.");
        return;
    }

    for opt in &config.options {
        let default_str = match &opt.global_default {
            OverrideValue::Bool(b) => b.to_string(),
            OverrideValue::Choice(c) => c.clone(),
        };
        let slot_str = opt.slot.map(|s| s.label()).unwrap_or("-");
        println!(
            "{} ({}) [group={}, slot={}, priority={}, default={}]",
            opt.id,
            opt.name,
            if opt.group.is_empty() {
                "-"
            } else {
                &opt.group
            },
            slot_str,
            opt.priority,
            default_str
        );
        if let Some(desc) = opt.description.as_deref().filter(|s| !s.is_empty()) {
            println!("  {desc}");
        }
        if !opt.when_session.is_empty() {
            println!("  when_session: {}", opt.when_session.join(", "));
        }
        match opt.kind {
            OptionKind::Toggle => {
                if let Some(flag) = opt.cli_flag.as_deref().filter(|s| !s.is_empty()) {
                    let clean = flag.trim_start_matches('-');
                    println!("  flags: --{clean}, --no-{clean}");
                }
            }
            OptionKind::Choice => {
                if let Some(flag) = opt.cli_flag.as_deref().filter(|s| !s.is_empty()) {
                    let clean = flag.trim_start_matches('-');
                    println!("  flag: --{clean} <choice_id>");
                }
                for choice in &opt.choices {
                    let cflag = choice
                        .cli_flag
                        .as_deref()
                        .filter(|s| !s.is_empty())
                        .map(|f| format!(" (--{})", f.trim_start_matches('-')))
                        .unwrap_or_default();
                    println!("  choice: {} ({}){}", choice.id, choice.label, cflag);
                }
            }
        }
    }
}

fn print_presets(config: &Config) {
    if config.presets.is_empty() {
        println!("No presets configured in config.toml.");
        return;
    }

    for (id, preset) in &config.presets {
        println!("{id} — {}", preset.name);
        if let Some(desc) = preset.description.as_deref().filter(|s| !s.is_empty()) {
            println!("  {desc}");
        }
        if !preset.overrides.is_empty() {
            let pairs: Vec<String> = preset
                .overrides
                .iter()
                .map(|(k, v)| match v {
                    OverrideValue::Bool(b) => format!("{k}={b}"),
                    OverrideValue::Choice(c) => format!("{k}={c}"),
                })
                .collect();
            println!("  overrides: {}", pairs.join(", "));
        }
        if !preset.custom_env.is_empty() {
            let pairs: Vec<String> = preset
                .custom_env
                .iter()
                .map(|(k, v)| format!("{k}={v}"))
                .collect();
            println!("  custom_env: {}", pairs.join(", "));
        }
    }
}
