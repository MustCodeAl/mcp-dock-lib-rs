//! Exhaustive verification of all 46 MCP client install locations across macOS, Linux, and
//! Windows, including XDG overrides, env-var homes, legacy fallbacks, Android Studio version
//! sorting, detection false-positive guards, and `client_install_info` metadata completeness.

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

use mcp_dock_lib_rs::{
    Client, Env, Os, Scope, all_client_paths, client_backup_path, client_config_path,
    client_install_info,
};

type TestResult = Result<(), Box<dyn std::error::Error>>;
type OsUserCase = (Client, Option<PathBuf>, Option<PathBuf>, Option<PathBuf>);

macro_rules! check {
    ($cond:expr, $($arg:tt)+) => {
        if !$cond {
            return Err(format!($($arg)+).into());
        }
    };
}

macro_rules! check_eq {
    ($left:expr, $right:expr, $($arg:tt)+) => {{
        let left = &$left;
        let right = &$right;
        if left != right {
            return Err(format!("{}: left={left:?}, right={right:?}", format_args!($($arg)+)).into());
        }
    }};
}

fn assert_path_eq(actual: Option<PathBuf>, expected: Option<PathBuf>, context: &str) {
    assert_eq!(actual, expected, "{context}");
}

#[test]
fn all_46_clients_have_unique_ids_valid_docs_and_non_empty_root_keys() {
    let dir = tempfile::tempdir();
    assert!(dir.is_ok(), "tempdir creation should succeed");
    let Ok(dir) = dir else {
        return;
    };
    let env = Env::rooted(dir.path(), Os::Mac);
    let infos = all_client_paths(&env, Scope::User);
    assert_eq!(infos.len(), 46);
    assert_eq!(Client::ALL.len(), 46);

    let mut ids = BTreeSet::new();
    for info in &infos {
        assert!(ids.insert(info.id), "duplicate client id: {}", info.id);
        assert!(!info.title.is_empty(), "empty title for {}", info.id);
        assert!(
            info.docs_url.starts_with("https://"),
            "docs URL for {} must use https: {}",
            info.id,
            info.docs_url
        );
        assert!(
            info.root_key.is_some(),
            "root_key should be populated for {} (format={})",
            info.id,
            info.format
        );
        assert_eq!(
            info.active_path, info.user_path,
            "active_path must match user_path for User scope on {}",
            info.id
        );
        if let Some(active) = &info.active_path {
            assert_eq!(
                info.backup_path,
                Some(mcp_dock_lib_rs::backup_path(active)),
                "backup_path mismatch for {}",
                info.id
            );
        }
    }
}

#[test]
fn every_client_user_and_project_install_location_matches_os_matrix() {
    let root = Path::new("/dock-root");
    let mac = Env::rooted(root, Os::Mac);
    let linux = Env::rooted(root, Os::Linux);
    let win = Env::rooted(root, Os::Windows);

    let mac_support = root.join("home/Library/Application Support");
    let win_roaming = root.join("AppData/Roaming");
    let win_local = root.join("AppData/Local");
    let linux_cfg = root.join("home/.config");
    let home = root.join("home");
    let proj = root.join("project");

    let user_cases: Vec<OsUserCase> = vec![
        (
            Client::AmazonQ,
            Some(home.join(".aws/amazonq/mcp.json")),
            Some(home.join(".aws/amazonq/mcp.json")),
            Some(home.join(".aws/amazonq/mcp.json")),
        ),
        (
            Client::Amp,
            Some(home.join(".config/amp/settings.json")),
            Some(linux_cfg.join("amp/settings.json")),
            Some(win_roaming.join("amp/settings.json")),
        ),
        (Client::AndroidStudio, None, None, None),
        (
            Client::Antigravity,
            Some(home.join(".gemini/config/mcp_config.json")),
            Some(home.join(".gemini/config/mcp_config.json")),
            Some(home.join(".gemini/config/mcp_config.json")),
        ),
        (
            Client::AnythingLlm,
            Some(
                mac_support
                    .join("anythingllm-desktop/storage/plugins/anythingllm_mcp_servers.json"),
            ),
            Some(
                linux_cfg.join("anythingllm-desktop/storage/plugins/anythingllm_mcp_servers.json"),
            ),
            Some(
                win_roaming
                    .join("anythingllm-desktop/storage/plugins/anythingllm_mcp_servers.json"),
            ),
        ),
        (
            Client::AugmentCode,
            Some(home.join(".augment/settings.json")),
            Some(home.join(".augment/settings.json")),
            Some(home.join(".augment/settings.json")),
        ),
        (
            Client::Chatbox,
            Some(mac_support.join("chatbox/config.json")),
            Some(linux_cfg.join("chatbox/config.json")),
            Some(win_roaming.join("chatbox/config.json")),
        ),
        (
            Client::ClaudeCode,
            Some(home.join(".claude.json")),
            Some(home.join(".claude.json")),
            Some(home.join(".claude.json")),
        ),
        (
            Client::ClaudeDesktop,
            Some(mac_support.join("Claude/claude_desktop_config.json")),
            None,
            Some(win_roaming.join("Claude/claude_desktop_config.json")),
        ),
        (
            Client::Cline,
            Some(mac_support.join(
                "Code/User/globalStorage/saoudrizwan.claude-dev/settings/cline_mcp_settings.json",
            )),
            Some(linux_cfg.join(
                "Code/User/globalStorage/saoudrizwan.claude-dev/settings/cline_mcp_settings.json",
            )),
            Some(win_roaming.join(
                "Code/User/globalStorage/saoudrizwan.claude-dev/settings/cline_mcp_settings.json",
            )),
        ),
        (
            Client::Codex,
            Some(home.join(".codex/config.toml")),
            Some(home.join(".codex/config.toml")),
            Some(home.join(".codex/config.toml")),
        ),
        (
            Client::Copilot,
            Some(home.join(".copilot/mcp-config.json")),
            Some(home.join(".copilot/mcp-config.json")),
            Some(home.join(".copilot/mcp-config.json")),
        ),
        (
            Client::Crush,
            Some(home.join(".config/crush/crush.json")),
            Some(linux_cfg.join("crush/crush.json")),
            Some(win_local.join("crush/crush.json")),
        ),
        (
            Client::Cursor,
            Some(home.join(".cursor/mcp.json")),
            Some(home.join(".cursor/mcp.json")),
            Some(home.join(".cursor/mcp.json")),
        ),
        (
            Client::Droid,
            Some(home.join(".factory/mcp.json")),
            Some(home.join(".factory/mcp.json")),
            Some(home.join(".factory/mcp.json")),
        ),
        (
            Client::FiveIre,
            Some(mac_support.join("5ire/mcp.json")),
            Some(linux_cfg.join("5ire/mcp.json")),
            Some(win_roaming.join("5ire/mcp.json")),
        ),
        (
            Client::GeminiCli,
            Some(home.join(".gemini/settings.json")),
            Some(home.join(".gemini/settings.json")),
            Some(home.join(".gemini/settings.json")),
        ),
        (
            Client::Goose,
            Some(home.join(".config/goose/config.yaml")),
            Some(linux_cfg.join("goose/config.yaml")),
            Some(win_roaming.join("Block/goose/config/config.yaml")),
        ),
        (
            Client::Grok,
            Some(home.join(".grok/config.toml")),
            Some(home.join(".grok/config.toml")),
            Some(home.join(".grok/config.toml")),
        ),
        (
            Client::Hermes,
            Some(home.join(".hermes/config.yaml")),
            Some(home.join(".hermes/config.yaml")),
            Some(home.join(".hermes/config.yaml")),
        ),
        (
            Client::Jan,
            Some(mac_support.join("Jan/data/mcp_config.json")),
            Some(home.join(".local/share/Jan/data/mcp_config.json")),
            Some(win_roaming.join("Jan/data/mcp_config.json")),
        ),
        (
            Client::Jetbrains,
            Some(home.join(".junie/mcp/mcp.json")),
            Some(home.join(".junie/mcp/mcp.json")),
            Some(home.join(".junie/mcp/mcp.json")),
        ),
        (
            Client::Kilo,
            Some(home.join(".config/kilo/kilo.json")),
            Some(linux_cfg.join("kilo/kilo.json")),
            Some(home.join(".config/kilo/kilo.json")),
        ),
        (
            Client::Kimi,
            Some(home.join(".kimi-code/mcp.json")),
            Some(home.join(".kimi-code/mcp.json")),
            Some(home.join(".kimi-code/mcp.json")),
        ),
        (
            Client::Kiro,
            Some(home.join(".kiro/settings/mcp.json")),
            Some(home.join(".kiro/settings/mcp.json")),
            Some(home.join(".kiro/settings/mcp.json")),
        ),
        (
            Client::LmStudio,
            Some(home.join(".lmstudio/mcp.json")),
            Some(home.join(".lmstudio/mcp.json")),
            Some(home.join(".lmstudio/mcp.json")),
        ),
        (
            Client::McphubNvim,
            Some(home.join(".config/mcphub/servers.json")),
            Some(linux_cfg.join("mcphub/servers.json")),
            Some(win_roaming.join("mcphub/servers.json")),
        ),
        (
            Client::Omp,
            Some(home.join(".omp/agent/mcp.json")),
            Some(home.join(".omp/agent/mcp.json")),
            Some(home.join(".omp/agent/mcp.json")),
        ),
        (
            Client::Opencode,
            Some(home.join(".config/opencode/opencode.json")),
            Some(linux_cfg.join("opencode/opencode.json")),
            Some(home.join(".config/opencode/opencode.json")),
        ),
        (
            Client::Openclaw,
            Some(home.join(".openclaw/openclaw.json")),
            Some(home.join(".openclaw/openclaw.json")),
            Some(home.join(".openclaw/openclaw.json")),
        ),
        (
            Client::Oterm,
            Some(mac_support.join("oterm/config.json")),
            Some(home.join(".local/share/oterm/config.json")),
            Some(win_roaming.join("oterm/config.json")),
        ),
        (
            Client::Pi,
            Some(home.join(".pi/agent/mcp.json")),
            Some(home.join(".pi/agent/mcp.json")),
            Some(home.join(".pi/agent/mcp.json")),
        ),
        (
            Client::Plank,
            Some(home.join(".plank/.mcp.json")),
            Some(home.join(".plank/.mcp.json")),
            Some(home.join(".plank/.mcp.json")),
        ),
        (
            Client::Qwen,
            Some(home.join(".qwen/settings.json")),
            Some(home.join(".qwen/settings.json")),
            Some(home.join(".qwen/settings.json")),
        ),
        (
            Client::Raycast,
            Some(home.join(".config/raycast/mcp-config.json")),
            None,
            Some(win_roaming.join("raycast/mcp-config.json")),
        ),
        (
            Client::RooCode,
            Some(mac_support.join(
                "Code/User/globalStorage/rooveterinaryinc.roo-cline/settings/mcp_settings.json",
            )),
            Some(linux_cfg.join(
                "Code/User/globalStorage/rooveterinaryinc.roo-cline/settings/mcp_settings.json",
            )),
            Some(win_roaming.join(
                "Code/User/globalStorage/rooveterinaryinc.roo-cline/settings/mcp_settings.json",
            )),
        ),
        (
            Client::RovoDev,
            Some(home.join(".rovodev/mcp.json")),
            Some(home.join(".rovodev/mcp.json")),
            Some(home.join(".rovodev/mcp.json")),
        ),
        (
            Client::Trae,
            Some(mac_support.join("Trae/User/mcp.json")),
            Some(linux_cfg.join("Trae/User/mcp.json")),
            Some(win_roaming.join("Trae/User/mcp.json")),
        ),
        (
            Client::TraeCn,
            Some(mac_support.join("Trae CN/User/mcp.json")),
            Some(linux_cfg.join("Trae CN/User/mcp.json")),
            Some(win_roaming.join("Trae CN/User/mcp.json")),
        ),
        (
            Client::Vibe,
            Some(home.join(".vibe/config.toml")),
            Some(home.join(".vibe/config.toml")),
            Some(home.join(".vibe/config.toml")),
        ),
        (
            Client::VisualStudio,
            Some(home.join(".mcp.json")),
            Some(home.join(".mcp.json")),
            Some(home.join(".mcp.json")),
        ),
        (
            Client::Vscode,
            Some(mac_support.join("Code/User/mcp.json")),
            Some(linux_cfg.join("Code/User/mcp.json")),
            Some(win_roaming.join("Code/User/mcp.json")),
        ),
        (
            Client::VscodeInsiders,
            Some(mac_support.join("Code - Insiders/User/mcp.json")),
            Some(linux_cfg.join("Code - Insiders/User/mcp.json")),
            Some(win_roaming.join("Code - Insiders/User/mcp.json")),
        ),
        (
            Client::Warp,
            Some(home.join(".warp/.mcp.json")),
            Some(home.join(".warp/.mcp.json")),
            Some(home.join(".warp/.mcp.json")),
        ),
        (
            Client::Windsurf,
            Some(home.join(".config/devin/mcp_config.json")),
            Some(linux_cfg.join("devin/mcp_config.json")),
            Some(win_roaming.join("devin/mcp_config.json")),
        ),
        (
            Client::Zed,
            Some(home.join(".config/zed/settings.json")),
            Some(linux_cfg.join("zed/settings.json")),
            Some(win_roaming.join("Zed/settings.json")),
        ),
    ];

    assert_eq!(user_cases.len(), Client::ALL.len());
    for (client, expected_mac, expected_linux, expected_win) in user_cases {
        assert_path_eq(
            client_config_path(&mac, client, Scope::User),
            expected_mac,
            &format!("Mac user path for {client:?}"),
        );
        assert_path_eq(
            client_config_path(&linux, client, Scope::User),
            expected_linux,
            &format!("Linux user path for {client:?}"),
        );
        assert_path_eq(
            client_config_path(&win, client, Scope::User),
            expected_win,
            &format!("Windows user path for {client:?}"),
        );
    }

    let project_cases: &[(Client, Option<&str>)] = &[
        (Client::AmazonQ, Some(".amazonq/mcp.json")),
        (Client::Amp, Some(".amp/settings.json")),
        (Client::AndroidStudio, None),
        (Client::Antigravity, Some(".agents/mcp_config.json")),
        (Client::AnythingLlm, None),
        (Client::AugmentCode, Some(".augment/settings.json")),
        (Client::Chatbox, None),
        (Client::ClaudeCode, Some(".mcp.json")),
        (Client::ClaudeDesktop, None),
        (Client::Cline, None),
        (Client::Codex, Some(".codex/config.toml")),
        (Client::Copilot, Some(".mcp.json")),
        (Client::Crush, Some("crush.json")),
        (Client::Cursor, Some(".cursor/mcp.json")),
        (Client::Droid, Some(".factory/mcp.json")),
        (Client::FiveIre, None),
        (Client::GeminiCli, Some(".gemini/settings.json")),
        (Client::Goose, None),
        (Client::Grok, Some(".grok/config.toml")),
        (Client::Hermes, None),
        (Client::Jan, None),
        (Client::Jetbrains, Some(".junie/mcp/mcp.json")),
        (Client::Kilo, Some(".kilo/kilo.json")),
        (Client::Kimi, Some(".kimi-code/mcp.json")),
        (Client::Kiro, Some(".kiro/settings/mcp.json")),
        (Client::LmStudio, None),
        (Client::McphubNvim, Some(".mcphub/servers.json")),
        (Client::Omp, Some(".omp/mcp.json")),
        (Client::Opencode, Some("opencode.json")),
        (Client::Openclaw, None),
        (Client::Oterm, None),
        (Client::Pi, Some(".pi/mcp.json")),
        (Client::Plank, Some(".mcp.json")),
        (Client::Qwen, Some(".qwen/settings.json")),
        (Client::Raycast, None),
        (Client::RooCode, Some(".roo/mcp.json")),
        (Client::RovoDev, None),
        (Client::Trae, Some(".trae/mcp.json")),
        (Client::TraeCn, Some(".trae/mcp.json")),
        (Client::Vibe, Some(".vibe/config.toml")),
        (Client::VisualStudio, Some(".mcp.json")),
        (Client::Vscode, Some(".vscode/mcp.json")),
        (Client::VscodeInsiders, Some(".vscode/mcp.json")),
        (Client::Warp, Some(".warp/.mcp.json")),
        (Client::Windsurf, None),
        (Client::Zed, None),
    ];

    assert_eq!(project_cases.len(), Client::ALL.len());
    for &(client, rel) in project_cases {
        let expected = rel.map(|r| proj.join(r));
        assert_path_eq(
            client_config_path(&mac, client, Scope::Project),
            expected,
            &format!("project path for {client:?}"),
        );
    }
}

#[test]
fn linux_xdg_config_home_and_env_home_overrides_resolve_accurately() {
    let root = Path::new("/env-root");
    let mut linux = Env::rooted(root, Os::Linux);
    let xdg = PathBuf::from("/custom-xdg");
    linux.xdg_config_home = Some(xdg.clone());
    linux.codex_home = PathBuf::from("/alt/codex");
    linux.copilot_home = PathBuf::from("/alt/copilot");
    linux.grok_home = PathBuf::from("/alt/grok");
    linux.kimi_code_home = PathBuf::from("/alt/kimi");
    linux.vibe_home = PathBuf::from("/alt/vibe");
    linux.crush_global_config = Some(PathBuf::from("/alt/crush"));
    linux.oterm_data_dir = PathBuf::from("/alt/oterm");

    assert_eq!(
        Client::Amp.user_path(&linux),
        Some(xdg.join("amp/settings.json"))
    );
    assert_eq!(
        Client::Goose.user_path(&linux),
        Some(xdg.join("goose/config.yaml"))
    );
    assert_eq!(
        Client::McphubNvim.user_path(&linux),
        Some(xdg.join("mcphub/servers.json"))
    );
    assert_eq!(
        Client::Windsurf.user_path(&linux),
        Some(xdg.join("devin/mcp_config.json"))
    );
    assert_eq!(
        Client::Opencode.user_path(&linux),
        Some(xdg.join("opencode/opencode.json"))
    );
    assert_eq!(
        Client::Kilo.user_path(&linux),
        Some(xdg.join("kilo/kilo.json"))
    );
    assert_eq!(
        Client::Zed.user_path(&linux),
        Some(xdg.join("zed/settings.json"))
    );

    assert_eq!(
        Client::Codex.user_path(&linux),
        Some(PathBuf::from("/alt/codex/config.toml"))
    );
    assert_eq!(
        Client::Copilot.user_path(&linux),
        Some(PathBuf::from("/alt/copilot/mcp-config.json"))
    );
    assert_eq!(
        Client::Grok.user_path(&linux),
        Some(PathBuf::from("/alt/grok/config.toml"))
    );
    assert_eq!(
        Client::Kimi.user_path(&linux),
        Some(PathBuf::from("/alt/kimi/mcp.json"))
    );
    assert_eq!(
        Client::Vibe.user_path(&linux),
        Some(PathBuf::from("/alt/vibe/config.toml"))
    );
    assert_eq!(
        Client::Crush.user_path(&linux),
        Some(PathBuf::from("/alt/crush/crush.json"))
    );
    assert_eq!(
        Client::Oterm.user_path(&linux),
        Some(PathBuf::from("/alt/oterm/config.json"))
    );
}

#[test]
fn legacy_paths_jsonc_and_android_studio_numeric_version_sorting_work() -> TestResult {
    let dir = tempfile::tempdir()?;
    let env = Env::rooted(dir.path(), Os::Mac);

    let legacy_windsurf = env.home.join(".codeium/windsurf/mcp_config.json");
    fs::create_dir_all(
        legacy_windsurf
            .parent()
            .ok_or("legacy windsurf parent missing")?,
    )?;
    fs::write(&legacy_windsurf, "{}\n")?;
    check_eq!(
        Client::Windsurf.user_path(&env),
        Some(legacy_windsurf),
        "windsurf legacy fallback"
    );

    let primary_windsurf = env.home.join(".config/devin/mcp_config.json");
    fs::create_dir_all(
        primary_windsurf
            .parent()
            .ok_or("primary windsurf parent missing")?,
    )?;
    fs::write(&primary_windsurf, "{}\n")?;
    check_eq!(
        Client::Windsurf.user_path(&env),
        Some(primary_windsurf),
        "windsurf primary wins"
    );

    let roo_legacy = env.home.join(
        "Library/Application Support/Code/User/globalStorage/rooveterinaryinc.roo-cline/settings/cline_mcp_settings.json",
    );
    fs::create_dir_all(roo_legacy.parent().ok_or("roo legacy parent missing")?)?;
    fs::write(&roo_legacy, "{}\n")?;
    check_eq!(
        Client::RooCode.user_path(&env),
        Some(roo_legacy),
        "roo code legacy fallback"
    );

    let omp_legacy = env.home.join(".omp/mcp.json");
    fs::create_dir_all(omp_legacy.parent().ok_or("omp parent missing")?)?;
    fs::write(&omp_legacy, "{}\n")?;
    check_eq!(
        Client::Omp.user_path(&env),
        Some(omp_legacy),
        "omp legacy fallback"
    );

    let kimi_legacy = env.home.join(".kimi/mcp.json");
    fs::create_dir_all(kimi_legacy.parent().ok_or("kimi parent missing")?)?;
    fs::write(&kimi_legacy, "{}\n")?;
    check_eq!(
        Client::Kimi.user_path(&env),
        Some(kimi_legacy),
        "kimi legacy fallback"
    );

    let hidden_crush = env.cwd.join(".crush.json");
    fs::create_dir_all(&env.cwd)?;
    fs::write(&hidden_crush, "{}\n")?;
    check_eq!(
        Client::Crush.project_path(&env),
        Some(hidden_crush),
        "crush hidden project config"
    );

    let opencode_jsonc = env.home.join(".config/opencode/opencode.jsonc");
    fs::create_dir_all(opencode_jsonc.parent().ok_or("opencode parent missing")?)?;
    fs::write(&opencode_jsonc, "{}\n")?;
    check_eq!(
        Client::Opencode.user_path(&env),
        Some(opencode_jsonc),
        "opencode jsonc fallback"
    );

    let google = env.home.join("Library/Application Support/Google");
    fs::create_dir_all(google.join("AndroidStudio2024.3.1"))?;
    fs::create_dir_all(google.join("AndroidStudio2025.2"))?;
    fs::create_dir_all(google.join("AndroidStudio2025.10"))?;
    check_eq!(
        Client::AndroidStudio.user_path(&env),
        Some(google.join("AndroidStudio2025.10/mcp.json")),
        "android studio numeric version sort"
    );

    Ok(())
}

#[test]
fn shared_os_roots_never_trigger_false_positive_client_detection() -> TestResult {
    for os in [Os::Mac, Os::Linux, Os::Windows] {
        let dir = tempfile::tempdir()?;
        let env = Env::rooted(dir.path(), os);
        fs::create_dir_all(&env.home)?;
        fs::create_dir_all(&env.config_dir)?;
        fs::create_dir_all(&env.data_dir)?;
        fs::create_dir_all(&env.local_data_dir)?;
        fs::create_dir_all(env.home.join(".config"))?;

        for client in Client::ALL {
            check!(
                !client.detected(&env),
                "false-positive detection for {client:?} on {os:?} with only shared OS roots present"
            );
            let info = client_install_info(&env, client, Scope::User);
            check!(
                !info.detected,
                "info.detected should be false for {client:?}"
            );
            check_eq!(
                client_backup_path(&env, client, Scope::User),
                info.backup_path,
                "backup_path mismatch for {client:?}"
            );
        }
    }
    Ok(())
}
