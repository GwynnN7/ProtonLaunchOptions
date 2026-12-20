use std::collections::BTreeMap;
use std::fs;
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use gamerun_core::config::{
    ChoiceDef, Config, GameConfig, HookOverrideMode, HooksConfig, HooksOverride, InjectArgs,
    OptionDef, OverrideValue, PresetConfig, SCHEMA_VERSION, SessionHooksOverride, SessionRule,
    Slot,
};
use gamerun_core::hooks::{ActiveSessionGuard, run_shell_hooks};
use gamerun_core::launchers::heroic::HeroicProvider;
use gamerun_core::launchers::steam::{
    GAMERUN_STEAM_LAUNCH_OPTION, SteamProvider, apply_gamerun_launch_options_unchecked,
    is_steam_runtime_or_tool, parse_appinfo_vdf_types, read_launch_options,
};
use gamerun_core::launchers::vdf::{parse_vdf, patch_localconfig_launch_options};
use gamerun_core::launchers::{LauncherKind, LauncherProvider};
use gamerun_core::resolve::{
    ExecutableErrorKind, LauncherFilter, MAX_LOG_ENTRIES, ResolutionSource, ResolveRequest,
    RuntimeContext, append_launch_log, detect_game_key, detect_session,
    extract_config_path_from_args, parse_cli_args, parse_hyprctl_monitors_hz, resolve_command,
    validate_executables_with_path,
};
use tempfile::TempDir;

const SPEC_SCHEMA_TOML: &str = r#"
schema_version = 1

[paths]
steam_root = "/path/to/Steam"
heroic_config = "/path/to/heroic"

[defaults]
preset = ""

[defaults.base_env]
EXAMPLE_BASE_VAR = "1"

[session_rules.steamos.force]
example-wrapper = false

[session_rules.steamos.remap.example-choice]
mode_a = "mode_b"

[[options]]
id = "example-wrapper"
name = "Example Wrapper"
group = "Wrappers"
description = "Optional tooltip text"
kind = "toggle"
priority = 10
when_session = ["hyprland"]
cli_flag = "example-wrapper"
slot = "pre_env_wrapper"
on_args = ["wrapper-bin", "--hz", "{monitor_hz}", "{injected_args}", "--"]
off_args = []
on_env = { EXAMPLE_VAR = "1" }
off_env = { EXAMPLE_VAR = "0" }
global_default = false

[[options]]
id = "example-choice"
name = "Example Choice"
group = "Environment"
kind = "choice"
priority = 10
global_default = "mode_a"

  [[options.choices]]
  id = "off"
  label = "Disabled"

  [[options.choices]]
  id = "mode_a"
  label = "Mode A"
  cli_flag = "mode-a"
  slot = "inner_wrapper"
  args = ["tool-a"]
  env = { TOOL_MODE = "A" }

  [[options.choices]]
  id = "mode_b"
  label = "Mode B"
  cli_flag = "mode-b"
  inject_args = { target = "example-wrapper", args = ["--flag-b"] }

[presets.low-latency]
name = "Low Latency"
description = "Optional preset description"
custom_outer_wrappers = []
custom_inner_wrappers = []
custom_game_args = []
[presets.low-latency.overrides]
example-wrapper = true
example-choice = "mode_a"
[presets.low-latency.custom_env]
CUSTOM_VAR = "1"

[games."steam:123456"]
name = "Optional Display Name"
preset = "low-latency"
custom_outer_wrappers = []
custom_inner_wrappers = []
custom_game_args = []
[games."steam:123456".overrides]
example-choice = "mode_b"
[games."steam:123456".custom_env]
GAME_SPECIFIC = "1"
"#;

#[test]
fn toml_schema_round_trip() {
    let parsed = Config::from_toml_str(SPEC_SCHEMA_TOML, Path::new("config.toml")).unwrap();
    assert_eq!(parsed.schema_version, SCHEMA_VERSION);
    assert_eq!(parsed.options.len(), 2);
    assert_eq!(parsed.presets.len(), 1);
    assert_eq!(parsed.games.len(), 1);

    let serialized = parsed.to_toml_pretty().unwrap();
    let reparsed = Config::from_toml_str(&serialized, Path::new("roundtrip.toml")).unwrap();
    assert_eq!(parsed, reparsed);
}

#[test]
fn first_launch_initializes_clean_empty_config() {
    let dir = TempDir::new().unwrap();
    let path = dir.path().join("gamerun/config.toml");
    assert!(!path.exists());

    let cfg = Config::load_or_init(&path).unwrap();
    assert!(path.is_file());
    assert_eq!(cfg.schema_version, 1);
    assert!(cfg.options.is_empty());
    assert!(cfg.presets.is_empty());
    assert!(cfg.games.is_empty());
    assert!(cfg.defaults.base_env.is_empty());
}

#[test]
fn option_deletion_counts_and_cleans_up_orphans() {
    let mut cfg = Config::from_toml_str(SPEC_SCHEMA_TOML, Path::new("config.toml")).unwrap();
    let counts = cfg.count_option_references("example-wrapper");
    assert_eq!(counts.presets, 1);
    assert_eq!(counts.games, 0);
    assert_eq!(counts.session_rules, 1);
    assert_eq!(counts.inject_targets, 1);

    assert!(cfg.delete_option_and_cleanup("example-wrapper"));
    assert!(cfg.find_option("example-wrapper").is_none());
    assert!(
        !cfg.presets["low-latency"]
            .overrides
            .contains_key("example-wrapper")
    );
    assert!(
        !cfg.session_rules["steamos"]
            .force
            .contains_key("example-wrapper")
    );
    // Choice mode_b's inject_args pointing to example-wrapper should be cleared
    let choice_opt = cfg.find_option("example-choice").unwrap();
    assert!(choice_opt.choices[2].inject_args.is_none());
}

#[test]
fn five_slot_pipeline_env_isolation_and_placeholders() {
    let mut cfg = Config::empty();
    cfg.defaults
        .base_env
        .insert("BASE_VAR".to_string(), "base".to_string());
    cfg.defaults
        .base_env
        .insert("SHARED".to_string(), "from_base".to_string());

    // Slot 1: outer_wrapper (priority 20 and priority 5 to test sorting)
    let mut outer_late = OptionDef::new_toggle("outer-late", "Outer Late", "W");
    outer_late.priority = 20;
    outer_late.slot = Some(Slot::OuterWrapper);
    outer_late.on_args = vec!["outer2".to_string(), "{home}/cfg".to_string()];
    outer_late.global_default = OverrideValue::Bool(true);

    let mut outer_early = OptionDef::new_toggle("outer-early", "Outer Early", "W");
    outer_early.priority = 5;
    outer_early.slot = Some(Slot::OuterWrapper);
    outer_early.on_args = vec!["outer1".to_string()];
    outer_early
        .on_env
        .insert("SHARED".to_string(), "from_early".to_string());
    outer_early.global_default = OverrideValue::Bool(true);

    // Slot 2: pre_env_wrapper with {monitor_hz} and {injected_args}
    let mut pre = OptionDef::new_toggle("pre-wrap", "Pre Wrap", "W");
    pre.priority = 10;
    pre.slot = Some(Slot::PreEnvWrapper);
    pre.on_args = vec![
        "prebin".to_string(),
        "--hz".to_string(),
        "{monitor_hz}".to_string(),
        "{injected_args}".to_string(),
        "--".to_string(),
    ];
    pre.on_env
        .insert("SHARED".to_string(), "from_pre".to_string());
    pre.global_default = OverrideValue::Bool(true);

    // Injectors into pre-wrap (priority 30 and priority 10, defined out of order)
    let mut inj_b = OptionDef::new_toggle("inj-b", "Inj B", "W");
    inj_b.priority = 30;
    inj_b.inject_args = Some(InjectArgs {
        target: "pre-wrap".to_string(),
        args: vec!["--second".to_string()],
    });
    inj_b.global_default = OverrideValue::Bool(true);

    let mut inj_a = OptionDef::new_toggle("inj-a", "Inj A", "W");
    inj_a.priority = 10;
    inj_a.inject_args = Some(InjectArgs {
        target: "pre-wrap".to_string(),
        args: vec!["--first".to_string(), "{home}/x".to_string()],
    });
    inj_a.global_default = OverrideValue::Bool(true);

    // Slot 4: inner_wrapper
    let mut inner = OptionDef::new_toggle("inner", "Inner", "W");
    inner.priority = 10;
    inner.slot = Some(Slot::InnerWrapper);
    inner.on_args = vec!["innerbin".to_string()];
    inner.global_default = OverrideValue::Bool(true);

    // Slot 5: game_args
    let mut gargs = OptionDef::new_toggle("gargs", "Game Args", "G");
    gargs.priority = 10;
    gargs.slot = Some(Slot::GameArgs);
    gargs.on_args = vec!["-vulkan".to_string()];
    gargs.global_default = OverrideValue::Bool(true);

    cfg.options = vec![outer_late, outer_early, pre, inj_b, inj_a, inner, gargs];

    let hz_calls = Arc::new(AtomicUsize::new(0));
    let hz_calls_clone = hz_calls.clone();
    let mut env_map = BTreeMap::new();
    env_map.insert("HOME".to_string(), "/home/tester".to_string());
    env_map.insert("HYPRLAND_INSTANCE_SIGNATURE".to_string(), "abc".to_string());
    let ctx = RuntimeContext::with_env_and_hz_provider(env_map, move || {
        hz_calls_clone.fetch_add(1, Ordering::SeqCst);
        Some(144)
    });

    let req = ResolveRequest {
        env_overrides: vec![("CLI_ENV".to_string(), "yes".to_string())],
        game_cmd: vec!["/bin/game".to_string(), "--orig".to_string()],
        ..Default::default()
    };

    let res = resolve_command(&cfg, &req, &ctx);
    assert_eq!(
        hz_calls.load(Ordering::SeqCst),
        1,
        "monitor_hz must be queried lazily once"
    );
    assert!(res.uses_env_wrapper);
    assert!(
        res.process_env.is_empty(),
        "env vars must not leak into process_env when using /usr/bin/env"
    );
    assert_eq!(
        res.argv,
        vec![
            "outer1",
            "outer2",
            "/home/tester/cfg",
            "prebin",
            "--hz",
            "144",
            "--first",
            "/home/tester/x",
            "--second",
            "--",
            "/usr/bin/env",
            "BASE_VAR=base",
            "CLI_ENV=yes",
            "SHARED=from_pre",
            "innerbin",
            "/bin/game",
            "--orig",
            "-vulkan",
        ]
    );
}

#[test]
fn injected_args_zero_token_omission_and_lazy_monitor_hz() {
    let mut cfg = Config::empty();
    let mut pre = OptionDef::new_toggle("wrap", "Wrap", "W");
    pre.slot = Some(Slot::PreEnvWrapper);
    pre.on_args = vec![
        "wrapbin".to_string(),
        "{injected_args}".to_string(),
        "--".to_string(),
    ];
    pre.global_default = OverrideValue::Bool(true);

    // Inactive option with {monitor_hz} must NOT trigger hz query!
    let mut inactive_hz = OptionDef::new_toggle("hz-opt", "Hz Opt", "W");
    inactive_hz.slot = Some(Slot::InnerWrapper);
    inactive_hz.on_args = vec!["--fps".to_string(), "{monitor_hz}".to_string()];
    inactive_hz.global_default = OverrideValue::Bool(false);

    cfg.options = vec![pre, inactive_hz];

    let hz_calls = Arc::new(AtomicUsize::new(0));
    let hz_calls_clone = hz_calls.clone();
    let ctx = RuntimeContext::with_env_and_hz_provider(BTreeMap::new(), move || {
        hz_calls_clone.fetch_add(1, Ordering::SeqCst);
        Some(240)
    });

    let req = ResolveRequest {
        game_cmd: vec!["./game".to_string()],
        ..Default::default()
    };

    let res = resolve_command(&cfg, &req, &ctx);
    assert_eq!(
        hz_calls.load(Ordering::SeqCst),
        0,
        "monitor_hz must not be queried when unused"
    );
    assert_eq!(res.argv, vec!["wrapbin", "--", "./game"]);
    assert!(!res.argv.iter().any(String::is_empty));
}

#[test]
fn direct_process_env_when_no_outer_or_pre_env_wrapper() {
    let mut cfg = Config::empty();
    cfg.defaults
        .base_env
        .insert("FOO".to_string(), "1".to_string());

    let mut inner = OptionDef::new_toggle("inner", "Inner", "W");
    inner.slot = Some(Slot::InnerWrapper);
    inner.on_args = vec!["mangohud".to_string()];
    inner.global_default = OverrideValue::Bool(true);
    cfg.options.push(inner);

    let ctx = RuntimeContext::with_env_and_hz_provider(BTreeMap::new(), || None);
    let req = ResolveRequest {
        game_cmd: vec!["./game".to_string()],
        ..Default::default()
    };

    let res = resolve_command(&cfg, &req, &ctx);
    assert!(!res.uses_env_wrapper);
    assert_eq!(res.process_env.get("FOO").map(String::as_str), Some("1"));
    assert_eq!(res.argv, vec!["mangohud", "./game"]);
}

#[test]
fn resolution_cascade_and_session_rules() {
    let cfg = Config::from_toml_str(SPEC_SCHEMA_TOML, Path::new("config.toml")).unwrap();
    let mut env_map = BTreeMap::new();
    env_map.insert("SteamAppId".to_string(), "123456".to_string());
    // No HYPRLAND_INSTANCE_SIGNATURE -> session is "steamos"
    let ctx = RuntimeContext::with_env_and_hz_provider(env_map, || Some(120));

    // 1. In steamos, session rules force example-wrapper=false (preset had true).
    // Game override sets example-choice="mode_b".
    // CLI flag overrides example-choice="mode_a", then steamos remap turns mode_a -> mode_b!
    let mut req = ResolveRequest {
        game_cmd: vec!["game".to_string()],
        ..Default::default()
    };
    req.dynamic_overrides.insert(
        "example-choice".to_string(),
        OverrideValue::Choice("mode_a".to_string()),
    );

    let res = resolve_command(&cfg, &req, &ctx);
    assert_eq!(res.session, "steamos");
    assert_eq!(res.game_key.as_deref(), Some("steam:123456"));
    assert_eq!(res.preset_id.as_deref(), Some("low-latency"));

    let opt_w = res
        .resolved_options
        .iter()
        .find(|o| o.option_id == "example-wrapper")
        .unwrap();
    assert_eq!(opt_w.value, OverrideValue::Bool(false));
    assert_eq!(
        opt_w.source,
        ResolutionSource::SessionForce("steamos".to_string())
    );
    assert!(!opt_w.active_in_session); // when_session = ["hyprland"]

    let opt_c = res
        .resolved_options
        .iter()
        .find(|o| o.option_id == "example-choice")
        .unwrap();
    assert_eq!(opt_c.value, OverrideValue::Choice("mode_b".to_string()));
    assert_eq!(
        opt_c.source,
        ResolutionSource::SessionRemap {
            session: "steamos".to_string(),
            from: "mode_a".to_string()
        }
    );

    // 2. With --no-session-rules in steamos, CLI mode_a is NOT remapped, and example-wrapper stays true (still inactive due to when_session).
    req.no_session_rules = true;
    let res_no_rules = resolve_command(&cfg, &req, &ctx);
    let opt_c2 = res_no_rules
        .resolved_options
        .iter()
        .find(|o| o.option_id == "example-choice")
        .unwrap();
    assert_eq!(opt_c2.value, OverrideValue::Choice("mode_a".to_string()));
    assert_eq!(opt_c2.source, ResolutionSource::CliFlag);

    // 3. In hyprland, example-wrapper IS active (from preset low-latency) and example-choice is mode_b (from game override) injecting --flag-b!
    let req_hypr = ResolveRequest {
        session_override: Some("hyprland".to_string()),
        game_cmd: vec!["game".to_string()],
        ..Default::default()
    };
    let res_hypr = resolve_command(&cfg, &req_hypr, &ctx);
    assert_eq!(res_hypr.session, "hyprland");
    assert!(res_hypr.uses_env_wrapper);
    assert_eq!(
        res_hypr.argv,
        vec![
            "wrapper-bin",
            "--hz",
            "120",
            "--flag-b",
            "--",
            "/usr/bin/env",
            "CUSTOM_VAR=1",
            "EXAMPLE_BASE_VAR=1",
            "EXAMPLE_VAR=1",
            "GAME_SPECIFIC=1",
            "game",
        ]
    );
}

#[test]
fn dynamic_cli_flag_parsing() {
    let cfg = Config::from_toml_str(SPEC_SCHEMA_TOML, Path::new("config.toml")).unwrap();

    let args: Vec<String> = vec![
        "--dry-run",
        "--preset",
        "low-latency",
        "--example-wrapper",
        "--mode-b",
        "--env",
        "A=1",
        "--env=B=two=2",
        "/usr/bin/game",
        "--unknown-game-flag",
        "--no-example-wrapper",
    ]
    .into_iter()
    .map(String::from)
    .collect();

    let parsed = parse_cli_args(&args, &cfg).unwrap();
    assert!(parsed.dry_run);
    assert_eq!(parsed.preset.as_deref(), Some("low-latency"));
    assert_eq!(
        parsed.dynamic_overrides.get("example-wrapper"),
        Some(&OverrideValue::Bool(true))
    );
    assert_eq!(
        parsed.dynamic_overrides.get("example-choice"),
        Some(&OverrideValue::Choice("mode_b".to_string()))
    );
    assert_eq!(
        parsed.env_overrides,
        vec![
            ("A".to_string(), "1".to_string()),
            ("B".to_string(), "two=2".to_string())
        ]
    );
    // Parsing stopped at `/usr/bin/game`, so `--no-example-wrapper` was left in game_cmd!
    assert_eq!(
        parsed.game_cmd,
        vec![
            "/usr/bin/game",
            "--unknown-game-flag",
            "--no-example-wrapper"
        ]
    );

    // Test `--no-<flag>` and explicit `--` separator
    let args2: Vec<String> = vec![
        "--config",
        "/tmp/custom.toml",
        "--no-example-wrapper",
        "--",
        "-dash-binary",
        "--arg",
    ]
    .into_iter()
    .map(String::from)
    .collect();
    assert_eq!(
        extract_config_path_from_args(&args2).as_deref(),
        Some(Path::new("/tmp/custom.toml"))
    );
    let parsed2 = parse_cli_args(&args2, &cfg).unwrap();
    assert_eq!(
        parsed2.dynamic_overrides.get("example-wrapper"),
        Some(&OverrideValue::Bool(false))
    );
    assert_eq!(parsed2.game_cmd, vec!["-dash-binary", "--arg"]);

    // Unknown flag before game executable must error
    let bad_args = vec!["--not-a-flag".to_string(), "game".to_string()];
    assert!(parse_cli_args(&bad_args, &cfg).is_err());
}

#[test]
fn session_and_launcher_auto_detection() {
    let mut env = BTreeMap::new();
    env.insert("SteamAppId".to_string(), "0".to_string());
    env.insert("SteamGameId".to_string(), "99999".to_string());
    env.insert("HEROIC_APP_NAME".to_string(), "Sugar".to_string());

    let ctx = RuntimeContext::with_env_and_hz_provider(env, || None);
    assert_eq!(detect_session(None, &ctx), "steamos");
    assert_eq!(detect_session(Some("custom-sess"), &ctx), "custom-sess");

    // SteamAppId is "0", so fallback to SteamGameId
    assert_eq!(
        detect_game_key(None, None, &ctx).as_deref(),
        Some("steam:99999")
    );
    // Restricting launcher to Heroic skips Steam env vars
    assert_eq!(
        detect_game_key(None, Some(LauncherFilter::Heroic), &ctx).as_deref(),
        Some("heroic:Sugar")
    );
    // Explicit --game overrides everything
    assert_eq!(
        detect_game_key(Some("custom:emu"), Some(LauncherFilter::Steam), &ctx).as_deref(),
        Some("custom:emu")
    );
}

#[test]
fn hyprctl_monitors_json_parsing_and_fallback() {
    let json = r#"[
        {"id": 0, "name": "HDMI-A-1", "refreshRate": 59.94, "focused": false},
        {"id": 1, "name": "DP-1", "refreshRate": 164.96, "focused": true}
    ]"#;
    assert_eq!(parse_hyprctl_monitors_hz(json), Some(165));
    assert_eq!(parse_hyprctl_monitors_hz("invalid json"), None);
    assert_eq!(parse_hyprctl_monitors_hz("[]"), None);

    // Fallback to "60" when provider returns None
    let mut cfg = Config::empty();
    let mut opt = OptionDef::new_choice("c", "C", "G");
    opt.global_default = OverrideValue::Choice("a".to_string());
    opt.choices = vec![ChoiceDef {
        id: "a".to_string(),
        label: "A".to_string(),
        slot: Some(Slot::GameArgs),
        args: vec!["--hz={monitor_hz}".to_string()],
        ..Default::default()
    }];
    cfg.options.push(opt);
    let ctx = RuntimeContext::with_env_and_hz_provider(BTreeMap::new(), || None);
    let res = resolve_command(
        &cfg,
        &ResolveRequest {
            game_cmd: vec!["game".to_string()],
            ..Default::default()
        },
        &ctx,
    );
    assert_eq!(res.argv, vec!["game", "--hz=60"]);
}

#[test]
fn launch_log_is_bounded_to_max_entries() {
    let dir = TempDir::new().unwrap();
    let log_path = dir.path().join("last_launch.log");
    let cfg = Config::empty();
    let ctx = RuntimeContext::with_env_and_hz_provider(BTreeMap::new(), || None);

    for idx in 0..(MAX_LOG_ENTRIES + 5) {
        let res = resolve_command(
            &cfg,
            &ResolveRequest {
                game_cmd: vec![format!("game-{idx}")],
                ..Default::default()
            },
            &ctx,
        );
        append_launch_log(&log_path, &res).unwrap();
    }

    let text = fs::read_to_string(&log_path).unwrap();
    let count = text.matches("=== gamerun launch ").count();
    assert_eq!(count, MAX_LOG_ENTRIES);
    assert!(!text.contains("game-0\n"));
    assert!(text.contains(&format!("game-{}", MAX_LOG_ENTRIES + 4)));
}

#[test]
fn steam_discovery_and_safe_localconfig_patching() {
    let dir = TempDir::new().unwrap();
    let steam_root = dir.path().join("Steam");
    let second_lib = dir.path().join("SecondLib");
    fs::create_dir_all(steam_root.join("steamapps")).unwrap();
    fs::create_dir_all(second_lib.join("steamapps")).unwrap();
    fs::create_dir_all(steam_root.join("appcache/librarycache/570")).unwrap();
    fs::create_dir_all(steam_root.join("userdata/12345/config")).unwrap();

    // Cover art in both supported layouts
    fs::write(
        steam_root.join("appcache/librarycache/100_header.jpg"),
        b"jpg1",
    )
    .unwrap();
    fs::write(
        steam_root.join("appcache/librarycache/570/header.jpg"),
        b"jpg2",
    )
    .unwrap();

    // libraryfolders.vdf pointing to both roots
    let lib_vdf = format!(
        r#""libraryfolders"
{{
	"0"
	{{
		"path"		"{}"
	}}
	"1"
	{{
		"path"		"{}"
	}}
}}
"#,
        steam_root.display(),
        second_lib.display()
    );
    fs::write(steam_root.join("steamapps/libraryfolders.vdf"), lib_vdf).unwrap();

    // Manifests: 100 (normal game), 228980 (tool), 570 (in second library)
    fs::write(
        steam_root.join("steamapps/appmanifest_100.acf"),
        r#""AppState"
{
	"appid"		"100"
	"name"		"Cyber Test"
	"installdir"		"CyberTest"
	"SizeOnDisk"		"12345678"
}
"#,
    )
    .unwrap();
    fs::write(
        steam_root.join("steamapps/appmanifest_228980.acf"),
        r#""AppState"
{
	"appid"		"228980"
	"name"		"Steamworks Common Redistributables"
	"installdir"		"Steamworks Shared"
	"SizeOnDisk"		"500"
}
"#,
    )
    .unwrap();
    fs::write(
        second_lib.join("steamapps/appmanifest_570.acf"),
        r#""AppState"
{
	"appid"		"570"
	"name"		"Dota Test"
	"installdir"		"dota 2 beta"
	"SizeOnDisk"		"99999"
}
"#,
    )
    .unwrap();

    // localconfig.vdf: app 100 already has LaunchOptions, app 570 exists without LaunchOptions, app 999 does not exist
    let original_localconfig = r#""UserLocalConfigStore"
{
	// Keep this comment intact
	"Software"
	{
		"Valve"
		{
			"Steam"
			{
				"UnrelatedKey"		"keep_me_\"quoted\""
				"apps"
				{
					"100"
					{
						"LastPlayed"		"1700000000"
						"LaunchOptions"		"gamerun %command%"
					}
					"570"
					{
						"LastPlayed"		"1700000001"
					}
				}
			}
		}
	}
}
"#;
    let localconfig_file = steam_root.join("userdata/12345/config/localconfig.vdf");
    fs::write(&localconfig_file, original_localconfig).unwrap();

    let provider = SteamProvider::new(steam_root.clone(), Some("12345".to_string()));
    let games = provider.discover_games().unwrap();
    assert_eq!(games.len(), 3);

    let g100 = games.iter().find(|g| g.raw_id == "100").unwrap();
    assert_eq!(g100.name, "Cyber Test");
    assert_eq!(g100.size_on_disk, Some(12345678));
    assert!(g100.has_gamerun_launch_option);
    assert!(!g100.is_tool);
    assert!(g100.cover_art_path.is_some());

    let g570 = games.iter().find(|g| g.raw_id == "570").unwrap();
    assert!(!g570.has_gamerun_launch_option);
    assert!(g570.cover_art_path.is_some());

    let gtool = games.iter().find(|g| g.raw_id == "228980").unwrap();
    assert!(gtool.is_tool);

    // Patch existing (100), missing LaunchOptions (570), and new app block (999)
    let backups_dir = dir.path().join("backups");
    let patch_res = apply_gamerun_launch_options_unchecked(
        &steam_root,
        "12345",
        &["570".to_string(), "999".to_string()],
        &backups_dir,
    )
    .unwrap();
    assert_eq!(patch_res.patched_count, 2);
    assert!(patch_res.backup_path.is_file());
    assert_eq!(
        fs::read_to_string(&patch_res.backup_path).unwrap(),
        original_localconfig
    );

    let patched_text = fs::read_to_string(&localconfig_file).unwrap();
    // Unrelated comment and escaped key must remain intact!
    assert!(patched_text.contains("// Keep this comment intact"));
    assert!(patched_text.contains(r#""UnrelatedKey"		"keep_me_\"quoted\"""#));

    let opts = read_launch_options(&steam_root, "12345").unwrap();
    assert_eq!(
        opts.get("100").map(String::as_str),
        Some(GAMERUN_STEAM_LAUNCH_OPTION)
    );
    assert_eq!(
        opts.get("570").map(String::as_str),
        Some(GAMERUN_STEAM_LAUNCH_OPTION)
    );
    assert_eq!(
        opts.get("999").map(String::as_str),
        Some(GAMERUN_STEAM_LAUNCH_OPTION)
    );

    // Also test replacing an existing LaunchOptions value directly
    let replaced = patch_localconfig_launch_options(
        &patched_text,
        &[(
            "100".to_string(),
            "gamerun --preset fast %command%".to_string(),
        )],
    )
    .unwrap();
    let root = parse_vdf(&replaced).unwrap();
    let app100 = root
        .get_path_obj_ci(&[
            "UserLocalConfigStore",
            "Software",
            "Valve",
            "Steam",
            "apps",
            "100",
        ])
        .unwrap();
    assert_eq!(
        app100.get_str_ci("LaunchOptions"),
        Some("gamerun --preset fast %command%")
    );
    assert_eq!(app100.get_str_ci("LastPlayed"), Some("1700000000"));
}

#[test]
fn heroic_discovery_across_all_runners() {
    let dir = TempDir::new().unwrap();
    let heroic = dir.path().join("heroic");
    fs::create_dir_all(heroic.join("legendaryConfig/legendary")).unwrap();
    fs::create_dir_all(heroic.join("gog_store")).unwrap();
    fs::create_dir_all(heroic.join("nile_config/nile")).unwrap();
    fs::create_dir_all(heroic.join("store_cache")).unwrap();
    fs::create_dir_all(heroic.join("sideload_apps")).unwrap();

    // Epic/Legendary (one game + one DLC that should be skipped)
    fs::write(
        heroic.join("legendaryConfig/legendary/installed.json"),
        r#"{
            "Sugar": {
                "title": "Rocket Test",
                "install_path": "/games/RocketTest",
                "install_size": 5000000,
                "is_dlc": false
            },
            "SugarDLC": {
                "title": "Rocket DLC",
                "install_path": "/games/RocketTest",
                "install_size": 100,
                "is_dlc": true
            }
        }"#,
    )
    .unwrap();

    // GOG (one with cached title, one falling back to folder name)
    fs::write(
        heroic.join("gog_store/installed.json"),
        r#"{
            "installed": [
                {"appName": "1207658924", "install_path": "/games/Witcher3", "install_size": "40000", "is_dlc": false},
                {"appName": "999999", "install_path": "/games/FallbackFolderGame", "is_dlc": false}
            ]
        }"#,
    )
    .unwrap();
    fs::write(
        heroic.join("store_cache/gog_library.json"),
        r#"{"games": [{"app_name": "1207658924", "title": "The Witcher 3"}]}"#,
    )
    .unwrap();

    // Amazon/Nile
    fs::write(
        heroic.join("nile_config/nile/installed.json"),
        r#"[{"id": "amzn-game-1", "path": "/games/NileDir", "size": 1234}]"#,
    )
    .unwrap();
    fs::write(
        heroic.join("store_cache/nile_library.json"),
        r#"{"library": [{"app_name": "amzn-game-1", "title": "Amazon Test Game"}]}"#,
    )
    .unwrap();

    // Sideloaded
    fs::write(
        heroic.join("sideload_apps/library.json"),
        r#"{"games": [{"app_name": "side-1", "title": "My Sideloaded App", "install": {"executable": "/opt/app/run.sh"}}]}"#,
    )
    .unwrap();

    let provider = HeroicProvider::new(heroic);
    let games = provider.discover_games().unwrap();
    assert_eq!(games.len(), 5);
    assert!(games.iter().all(|g| g.launcher == LauncherKind::Heroic));

    let by_key: BTreeMap<String, _> = games.into_iter().map(|g| (g.key.clone(), g)).collect();
    assert_eq!(by_key["heroic:Sugar"].name, "Rocket Test");
    assert_eq!(by_key["heroic:1207658924"].name, "The Witcher 3");
    assert_eq!(by_key["heroic:999999"].name, "FallbackFolderGame");
    assert_eq!(by_key["heroic:amzn-game-1"].name, "Amazon Test Game");
    assert_eq!(by_key["heroic:side-1"].name, "My Sideloaded App");
    assert!(!by_key.contains_key("heroic:SugarDLC"));
}

#[test]
fn steam_appinfo_v29_and_soundtrack_filtering() {
    // Build a synthetic Steam appinfo.vdf v29 with string table for 3 apps:
    // 100 -> "Game", 200 -> "Music" (soundtrack), 300 -> "Tool"
    let strings = ["appinfo", "common", "type", "name"];
    let mut records = Vec::<u8>::new();

    for (app_id, app_type, app_name) in [
        (100u32, "Game", "Awesome Game"),
        (200u32, "Music", "Awesome Game Soundtrack"),
        (300u32, "Tool", "Dedicated Tool"),
    ] {
        let mut bvdf = Vec::<u8>::new();
        // 0x00 "appinfo" (idx 0)
        bvdf.push(0x00);
        bvdf.extend_from_slice(&0u32.to_le_bytes());
        // 0x00 "common" (idx 1)
        bvdf.push(0x00);
        bvdf.extend_from_slice(&1u32.to_le_bytes());
        // 0x01 "name" (idx 3) = app_name
        bvdf.push(0x01);
        bvdf.extend_from_slice(&3u32.to_le_bytes());
        bvdf.extend_from_slice(app_name.as_bytes());
        bvdf.push(0x00);
        // 0x01 "type" (idx 2) = app_type
        bvdf.push(0x01);
        bvdf.extend_from_slice(&2u32.to_le_bytes());
        bvdf.extend_from_slice(app_type.as_bytes());
        bvdf.push(0x00);
        // close common, close appinfo, close root
        bvdf.push(0x08);
        bvdf.push(0x08);
        bvdf.push(0x08);

        let per_app_header = [0u8; 60];
        let size = (per_app_header.len() + bvdf.len()) as u32;
        records.extend_from_slice(&app_id.to_le_bytes());
        records.extend_from_slice(&size.to_le_bytes());
        records.extend_from_slice(&per_app_header);
        records.extend_from_slice(&bvdf);
    }
    // End of records marker (app_id = 0)
    records.extend_from_slice(&0u32.to_le_bytes());

    let string_table_offset = (16 + records.len()) as u64;
    let mut file = Vec::<u8>::new();
    file.extend_from_slice(&0x0756_4429u32.to_le_bytes()); // MAGIC_V29
    file.extend_from_slice(&1u32.to_le_bytes()); // universe
    file.extend_from_slice(&string_table_offset.to_le_bytes());
    file.extend_from_slice(&records);
    file.extend_from_slice(&(strings.len() as u32).to_le_bytes());
    for s in strings {
        file.extend_from_slice(s.as_bytes());
        file.push(0);
    }

    let wanted = std::collections::HashSet::from([100u32, 200u32, 300u32]);
    let types = parse_appinfo_vdf_types(&file, &wanted);
    assert_eq!(types.get(&100).map(String::as_str), Some("game"));
    assert_eq!(types.get(&200).map(String::as_str), Some("music"));
    assert_eq!(types.get(&300).map(String::as_str), Some("tool"));

    // Fallback heuristic checks
    assert!(is_steam_runtime_or_tool(
        "999",
        "Hollow Knight Original Soundtrack"
    ));
    assert!(is_steam_runtime_or_tool("998", "Hades Soundtrack"));
    assert!(is_steam_runtime_or_tool("997", "Valheim Dedicated Server"));
    assert!(!is_steam_runtime_or_tool("100", "Hollow Knight"));
}

#[test]
fn preflight_detects_missing_and_non_executable_wrappers() {
    use std::os::unix::fs::PermissionsExt;

    let dir = TempDir::new().unwrap();
    let ok_bin = dir.path().join("good-wrapper");
    fs::write(&ok_bin, b"#!/bin/sh\n").unwrap();
    fs::set_permissions(&ok_bin, fs::Permissions::from_mode(0o755)).unwrap();

    let non_exec = dir.path().join("not-exec");
    fs::write(&non_exec, b"#!/bin/sh\n").unwrap();
    fs::set_permissions(&non_exec, fs::Permissions::from_mode(0o644)).unwrap();

    let missing = dir.path().join("does-not-exist");

    let mut cfg = Config::empty();
    let mut w1 = OptionDef::new_toggle("ok", "Good Wrapper", "Wrappers");
    w1.slot = Some(Slot::OuterWrapper);
    w1.on_args = vec!["good-wrapper".to_string(), "--".to_string()];
    w1.global_default = OverrideValue::Bool(true);

    let mut w2 = OptionDef::new_toggle("nonexec", "NonExec Wrapper", "Wrappers");
    w2.slot = Some(Slot::PreEnvWrapper);
    w2.on_args = vec![non_exec.to_string_lossy().into_owned()];
    w2.global_default = OverrideValue::Bool(true);

    let mut w3 = OptionDef::new_toggle("missing", "Missing Wrapper", "Wrappers");
    w3.slot = Some(Slot::InnerWrapper);
    w3.on_args = vec![missing.to_string_lossy().into_owned()];
    w3.global_default = OverrideValue::Bool(true);

    cfg.options = vec![w1, w2, w3];

    let ctx = RuntimeContext::with_env_and_hz_provider(BTreeMap::new(), || None);
    let res = resolve_command(
        &cfg,
        &ResolveRequest {
            game_cmd: vec!["/bin/true".to_string()],
            ..Default::default()
        },
        &ctx,
    );

    let errs = validate_executables_with_path(&res, Some(dir.path().as_os_str()));
    assert_eq!(errs.len(), 2);
    assert_eq!(errs[0].kind, ExecutableErrorKind::NotExecutable);
    assert!(errs[0].source.contains("NonExec Wrapper"));
    assert_eq!(errs[1].kind, ExecutableErrorKind::NotFound);
    assert!(errs[1].source.contains("Missing Wrapper"));
}

#[test]
fn hooks_resolution_global_and_per_session_overrides() {
    let mut cfg = Config::empty();
    cfg.hooks = HooksConfig {
        enabled: true,
        end_delay_ms: 2500,
        command_timeout_ms: 4000,
        on_start: vec!["global-start {session} {game}".to_string()],
        on_end: vec!["global-end {home}".to_string()],
    };

    // Hyprland appends extra hooks
    cfg.session_rules.insert(
        "hyprland".to_string(),
        SessionRule {
            hooks: Some(SessionHooksOverride {
                enabled: Some(true),
                mode: HookOverrideMode::Append,
                end_delay_ms: None,
                on_start: vec!["hypr-start".to_string()],
                on_end: vec!["hypr-end".to_string()],
            }),
            ..Default::default()
        },
    );

    // SteamOS disables hooks completely
    cfg.session_rules.insert(
        "steamos".to_string(),
        SessionRule {
            hooks: Some(SessionHooksOverride {
                enabled: Some(false),
                ..Default::default()
            }),
            ..Default::default()
        },
    );

    // Custom session replaces global hooks
    cfg.session_rules.insert(
        "custom-wm".to_string(),
        SessionRule {
            hooks: Some(SessionHooksOverride {
                enabled: Some(true),
                mode: HookOverrideMode::Replace,
                end_delay_ms: Some(500),
                on_start: vec!["only-custom-start".to_string()],
                on_end: vec!["only-custom-end".to_string()],
            }),
            ..Default::default()
        },
    );

    // Round-trip TOML serialization check
    let toml_str = cfg.to_toml_pretty().unwrap();
    let reparsed = Config::from_toml_str(&toml_str, Path::new("hooks.toml")).unwrap();
    assert_eq!(cfg, reparsed);

    let mut env = BTreeMap::new();
    env.insert("HOME".to_string(), "/home/tester".to_string());
    let ctx = RuntimeContext::with_env_and_hz_provider(env, || None);

    // 1. Hyprland appends + expands placeholders
    let res_hypr = resolve_command(
        &cfg,
        &ResolveRequest {
            session_override: Some("hyprland".to_string()),
            game_override: Some("steam:123".to_string()),
            game_cmd: vec!["game".to_string()],
            ..Default::default()
        },
        &ctx,
    );
    assert!(res_hypr.hooks.enabled);
    assert_eq!(res_hypr.hooks.end_delay_ms, 2500);
    assert_eq!(
        res_hypr.hooks.on_start,
        vec!["global-start hyprland steam:123", "hypr-start"]
    );
    assert_eq!(
        res_hypr.hooks.on_end,
        vec!["global-end /home/tester", "hypr-end"]
    );

    // 2. SteamOS disables hooks
    let res_steamos = resolve_command(
        &cfg,
        &ResolveRequest {
            session_override: Some("steamos".to_string()),
            game_cmd: vec!["game".to_string()],
            ..Default::default()
        },
        &ctx,
    );
    assert!(res_steamos.hooks.is_empty());

    // 3. Replace mode replaces global hooks and overrides end_delay_ms
    let res_custom = resolve_command(
        &cfg,
        &ResolveRequest {
            session_override: Some("custom-wm".to_string()),
            game_cmd: vec!["game".to_string()],
            ..Default::default()
        },
        &ctx,
    );
    assert_eq!(res_custom.hooks.end_delay_ms, 500);
    assert_eq!(res_custom.hooks.on_start, vec!["only-custom-start"]);
    assert_eq!(res_custom.hooks.on_end, vec!["only-custom-end"]);

    // 4. --no-hooks suppresses all hooks
    let res_no_hooks = resolve_command(
        &cfg,
        &ResolveRequest {
            session_override: Some("hyprland".to_string()),
            no_hooks: true,
            game_cmd: vec!["game".to_string()],
            ..Default::default()
        },
        &ctx,
    );
    assert!(res_no_hooks.hooks.is_empty());
}

#[test]
fn active_session_guard_refcounts_and_prunes_stale_pids() {
    let dir = TempDir::new().unwrap();
    let state_dir = dir.path().to_path_buf();
    let active_dir = state_dir.join("active_sessions");
    fs::create_dir_all(&active_dir).unwrap();

    // Plant a dead PID marker (999999999 does not exist in /proc) -> must be pruned!
    fs::write(active_dir.join("999999999"), b"stale\n").unwrap();

    let hooks = gamerun_core::resolve::ResolvedHooks {
        enabled: true,
        end_delay_ms: 0,
        command_timeout_ms: 5000,
        on_start: Vec::new(),
        on_end: vec!["echo ended".to_string()],
    };

    // Use two real live PIDs (our own PID and PID 1) so /proc/<pid> exists.
    let g1 =
        ActiveSessionGuard::acquire_for_pid(state_dir.clone(), std::process::id(), hooks.clone());
    assert!(
        !active_dir.join("999999999").exists(),
        "stale PID must be pruned"
    );

    let g2 = ActiveSessionGuard::acquire_for_pid(state_dir.clone(), 1, hooks);

    // Finishing g1 while g2 is still active must NOT trigger on_end!
    let mut end_calls = 0usize;
    g1.finish_with_runner(|_| end_calls += 1);
    assert_eq!(end_calls, 0);

    // Finishing g2 (last active session) MUST trigger on_end!
    g2.finish_with_runner(|cmds| {
        assert_eq!(cmds, &["echo ended"]);
        end_calls += 1;
    });
    assert_eq!(end_calls, 1);
}

#[test]
fn shell_hooks_skip_failures_and_kill_hangs_while_preserving_order() {
    let dir = TempDir::new().unwrap();
    let trace_file = dir.path().join("trace.txt");
    let t = trace_file.display();

    let commands = vec![
        format!("echo step1 >> '{t}'"),
        "false".to_string(), // fails non-zero -> must be skipped
        format!("echo step2 >> '{t}'"),
        "read interactive_input".to_string(), // stdin is /dev/null -> EOF immediately, cannot hang
        "sleep 30".to_string(),               // hangs -> killed at timeout (250ms)
        format!("echo step3 >> '{t}'"),
    ];

    let started = std::time::Instant::now();
    run_shell_hooks("on_start", &commands, std::time::Duration::from_millis(250));
    let elapsed = started.elapsed();

    assert!(
        elapsed < std::time::Duration::from_secs(3),
        "hook chain hung for {:?}",
        elapsed
    );
    let content = fs::read_to_string(&trace_file).unwrap();
    assert_eq!(content, "step1\nstep2\nstep3\n");
}

#[test]
fn preset_hooks_disable_append_and_replace() {
    let mut cfg = Config::empty();
    cfg.hooks = HooksConfig {
        enabled: true,
        end_delay_ms: 2500,
        command_timeout_ms: 3000,
        on_start: vec!["lact-start".to_string(), "caelestia-start".to_string()],
        on_end: vec!["lact-end".to_string(), "caelestia-end".to_string()],
    };
    cfg.session_rules.insert(
        "steamos".to_string(),
        SessionRule {
            hooks: Some(HooksOverride {
                enabled: Some(true),
                mode: HookOverrideMode::Replace,
                end_delay_ms: None,
                on_start: vec!["lact-start".to_string()],
                on_end: vec!["lact-end".to_string()],
            }),
            ..Default::default()
        },
    );
    cfg.presets.insert(
        "tools".to_string(),
        PresetConfig {
            name: "Tools".to_string(),
            hooks: Some(HooksOverride {
                enabled: Some(false),
                ..Default::default()
            }),
            ..Default::default()
        },
    );
    cfg.presets.insert(
        "competitive".to_string(),
        PresetConfig {
            name: "Competitive".to_string(),
            hooks: Some(HooksOverride {
                enabled: None,
                mode: HookOverrideMode::Append,
                end_delay_ms: None,
                on_start: vec!["comp-start".to_string()],
                on_end: vec!["comp-end".to_string()],
            }),
            ..Default::default()
        },
    );
    cfg.presets.insert(
        "custom-hooks".to_string(),
        PresetConfig {
            name: "Custom Hooks".to_string(),
            hooks: Some(HooksOverride {
                enabled: Some(true),
                mode: HookOverrideMode::Replace,
                end_delay_ms: Some(1000),
                on_start: vec!["only-preset-start".to_string()],
                on_end: vec!["only-preset-end".to_string()],
            }),
            ..Default::default()
        },
    );
    cfg.games.insert(
        "steam:999".to_string(),
        GameConfig {
            preset: Some("tools".to_string()),
            ..Default::default()
        },
    );

    // TOML round-trip check
    let toml_str = cfg.to_toml_pretty().unwrap();
    let reparsed = Config::from_toml_str(&toml_str, Path::new("preset_hooks.toml")).unwrap();
    assert_eq!(cfg, reparsed);

    let ctx = RuntimeContext::with_env_and_hz_provider(BTreeMap::new(), || None);

    // 1. Tools preset disables hooks on BOTH Hyprland and SteamOS (even though SteamOS has hooks)
    for sess in ["hyprland", "steamos"] {
        let res = resolve_command(
            &cfg,
            &ResolveRequest {
                session_override: Some(sess.to_string()),
                game_override: Some("steam:999".to_string()),
                game_cmd: vec!["tool".to_string()],
                ..Default::default()
            },
            &ctx,
        );
        assert!(
            res.hooks.is_empty(),
            "tools preset should disable hooks on {sess}"
        );
    }

    // 2. Append preset appends onto SteamOS's session-replaced hooks (not Hyprland's caelestia)
    let res_comp_steamos = resolve_command(
        &cfg,
        &ResolveRequest {
            session_override: Some("steamos".to_string()),
            preset_override: Some("competitive".to_string()),
            game_cmd: vec!["game".to_string()],
            ..Default::default()
        },
        &ctx,
    );
    assert_eq!(
        res_comp_steamos.hooks.on_start,
        vec!["lact-start", "comp-start"]
    );
    assert_eq!(res_comp_steamos.hooks.on_end, vec!["lact-end", "comp-end"]);

    // 3. Replace preset replaces hooks completely and overrides end_delay_ms
    let res_replace = resolve_command(
        &cfg,
        &ResolveRequest {
            session_override: Some("hyprland".to_string()),
            preset_override: Some("custom-hooks".to_string()),
            game_cmd: vec!["game".to_string()],
            ..Default::default()
        },
        &ctx,
    );
    assert_eq!(res_replace.hooks.end_delay_ms, 1000);
    assert_eq!(res_replace.hooks.on_start, vec!["only-preset-start"]);
    assert_eq!(res_replace.hooks.on_end, vec!["only-preset-end"]);
}
