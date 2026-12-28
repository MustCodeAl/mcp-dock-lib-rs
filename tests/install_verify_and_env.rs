//! End-to-end integration tests verifying install, post-install verification, env var
//! installation/merging/updating/removal, custom paths (stdio + remote), Codex project scope,
//! and multi-entry installs across every file-editable client in `Client::ALL`.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use mcp_dock_lib_rs::{
    Client, Dock, DockAction, Env, InstallMethod, InstallOptions, InstallPlan, Kind, Os,
    OverwriteMode, Scope, ServerEntry, ServerTarget, Status, dock, execute, install_to_path,
    registered, update_entry_env, update_entry_env_at_path, verify_install, verify_install_at_path,
};

type TestResult = Result<(), Box<dyn std::error::Error>>;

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

fn make_executable_binary(dir: &Path, name: &str) -> Result<PathBuf, Box<dyn std::error::Error>> {
    let bin = dir.join(name);
    fs::write(&bin, "#!/bin/sh\necho ok\n")?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&bin, fs::Permissions::from_mode(0o755))?;
    }
    Ok(bin)
}

#[test]
fn full_install_verify_env_update_and_uninstall_roundtrip_across_all_file_clients() -> TestResult {
    let dir = tempfile::tempdir()?;
    let bin = make_executable_binary(dir.path(), "demo-mcp")?;
    let bin_str = bin.display().to_string();
    let env = Env::rooted(dir.path(), Os::Mac);

    fs::create_dir_all(
        env.home
            .join("Library/Application Support/Google/AndroidStudio2025.10"),
    )?;

    let mut tested_clients = 0usize;
    for client in Client::ALL {
        if client.kind() == Kind::ClaudeCli {
            continue;
        }
        tested_clients += 1;

        let builder = dock("demo-server", ["--mode", "stdio"])
            .command(&bin_str)
            .env("INITIAL_FLAG", "yes")
            .env_ref("API_TOKEN")
            .only([client])
            .with_env(env.clone());

        let (summary, verifications) = builder.install_and_verify()?;
        check!(
            summary.is_ok(),
            "install failed for {client:?}: {:#?}",
            summary.reports
        );
        check_eq!(verifications.len(), 1, "verification count for {client:?}");
        check!(
            verifications[0].verified,
            "verify_install failed for {client:?}: {:#?}",
            verifications[0].checks
        );

        let expected_path = client
            .user_path(&env)
            .ok_or_else(|| format!("missing user path for {client:?}"))?;
        check!(
            expected_path.is_file(),
            "expected config file at {} for {client:?}",
            expected_path.display()
        );
        check_eq!(
            verifications[0].config_path.as_deref(),
            Some(expected_path.as_path()),
            "verified path mismatch for {client:?}"
        );

        let merge_summary = Dock::new("demo-server")
            .env("INITIAL_FLAG", "should-not-overwrite")
            .env("ADDED_VAR", "42")
            .only([client])
            .with_env(env.clone())
            .add_env_to_installed()?;
        check!(merge_summary.is_ok(), "merge env failed for {client:?}");

        let after_merge = registered(&env, client, Scope::User)?;
        let spec = after_merge
            .get("demo-server")
            .and_then(Option::as_ref)
            .ok_or_else(|| format!("demo-server missing after env merge for {client:?}"))?;
        check_eq!(spec.command, bin_str, "command altered for {client:?}");
        check_eq!(
            spec.args,
            vec!["--mode".to_owned(), "stdio".to_owned()],
            "args altered for {client:?}"
        );
        check_eq!(
            spec.env.get("INITIAL_FLAG").map(String::as_str),
            Some("yes"),
            "Preserve should keep INITIAL_FLAG for {client:?}"
        );
        check_eq!(
            spec.env.get("API_TOKEN").map(String::as_str),
            Some("${API_TOKEN}"),
            "existing env_ref lost for {client:?}"
        );
        check_eq!(
            spec.env.get("ADDED_VAR").map(String::as_str),
            Some("42"),
            "ADDED_VAR missing for {client:?}"
        );

        let plan = InstallPlan {
            env: &env,
            scope: Scope::User,
            dry_run: false,
        };
        let updates = BTreeMap::from([("INITIAL_FLAG".to_owned(), "updated".to_owned())]);
        let removals = vec!["ADDED_VAR".to_owned()];
        let patch_rep = update_entry_env(
            &plan,
            client,
            "demo-server",
            &updates,
            &removals,
            OverwriteMode::Overwrite,
        )?;
        check!(
            patch_rep.problem.is_none(),
            "patch_rep failed for {client:?}: {:?}",
            patch_rep.problem
        );

        let after_patch = registered(&env, client, Scope::User)?;
        let patched_spec = after_patch
            .get("demo-server")
            .and_then(Option::as_ref)
            .ok_or_else(|| format!("demo-server missing after patch for {client:?}"))?;
        check_eq!(
            patched_spec.env.get("INITIAL_FLAG").map(String::as_str),
            Some("updated"),
            "Overwrite should update INITIAL_FLAG for {client:?}"
        );
        check!(
            !patched_spec.env.contains_key("ADDED_VAR"),
            "ADDED_VAR should be removed for {client:?}"
        );

        let uninstall = builder.uninstall()?;
        check!(uninstall.is_ok(), "uninstall failed for {client:?}");
        let after_remove = registered(&env, client, Scope::User)?;
        check!(
            !after_remove.contains_key("demo-server"),
            "demo-server still present after uninstall for {client:?}"
        );
    }

    check_eq!(tested_clients, 45, "all 45 file-editable clients tested");
    Ok(())
}

#[test]
fn codex_project_scope_installs_and_verifies_in_dot_codex_config_toml() -> TestResult {
    let dir = tempfile::tempdir()?;
    let bin = make_executable_binary(dir.path(), "codex-mcp")?;
    let env = Env::rooted(dir.path(), Os::Linux);

    let builder = dock("my-codex-server", ["serve"])
        .command(bin.display().to_string())
        .env("CODEX_MODE", "project")
        .project_scope()
        .only([Client::Codex])
        .with_env(env.clone());

    let (summary, verifications) = builder.install_and_verify()?;
    check!(summary.is_ok(), "codex project install failed");
    check!(
        verifications[0].verified,
        "codex project verify failed: {:#?}",
        verifications[0].checks
    );

    let project_file = env.cwd.join(".codex/config.toml");
    check!(project_file.is_file(), "expected .codex/config.toml");
    let text = fs::read_to_string(&project_file)?;
    check!(
        text.contains("[mcp_servers.my-codex-server]"),
        "missing codex table header"
    );
    check!(
        text.contains("CODEX_MODE = \"project\""),
        "missing codex env entry"
    );

    let remove_summary = builder.remove_env_from_installed(["CODEX_MODE"])?;
    check!(remove_summary.is_ok(), "remove_env_from_installed failed");
    let after = registered(&env, Client::Codex, Scope::Project)?;
    let spec = after
        .get("my-codex-server")
        .and_then(Option::as_ref)
        .ok_or("entry missing after env removal")?;
    check!(spec.env.is_empty(), "expected empty env after removal");

    Ok(())
}

#[test]
fn custom_path_supports_stdio_remote_env_updates_and_verification() -> TestResult {
    let dir = tempfile::tempdir()?;
    let bin = make_executable_binary(dir.path(), "profile-mcp")?;
    let env = Env::rooted(dir.path(), Os::Mac);
    let custom = dir.path().join("vscode-profiles/work/mcp.json");

    let builder = dock("work-mcp", ["--profile", "work"])
        .command(bin.display().to_string())
        .env_pairs(&["WORK_ENV=alpha".to_owned(), "LOG_LEVEL=info".to_owned()])?
        .with_env(env.clone());

    let report = builder.install_to_path(Client::Vscode, &custom)?;
    check!(report.problem.is_none(), "install_to_path failed");
    let verified = builder.verify_at_path(Client::Vscode, &custom)?;
    check!(
        verified.verified,
        "verify_at_path failed: {:#?}",
        verified.checks
    );

    let add_rep = Dock::new("work-mcp")
        .env("EXTRA_TOKEN", "${EXTRA_TOKEN}")
        .add_env_to_path(Client::Vscode, &custom)?;
    check!(add_rep.problem.is_none(), "add_env_to_path failed");
    check_eq!(
        add_rep.entries[0].status,
        Status::Replaced,
        "status mismatch"
    );

    let rm_rep =
        Dock::new("work-mcp").remove_env_from_path(Client::Vscode, &custom, ["LOG_LEVEL"])?;
    check!(rm_rep.problem.is_none(), "remove_env_from_path failed");

    let expected_after =
        [
            ServerEntry::new("work-mcp", bin.display().to_string(), ["--profile", "work"])
                .with_env("WORK_ENV", "alpha")
                .with_env_ref("EXTRA_TOKEN"),
        ];
    let verified_after = verify_install_at_path(&env, Client::Vscode, &custom, &expected_after);
    check!(
        verified_after.verified,
        "verify_install_at_path after env ops failed: {:#?}",
        verified_after.checks
    );

    let remote = ServerTarget::streamable_http("https://mcp.example.com/mcp")
        .with_header("Authorization", "Bearer ${MCP_TOKEN}");
    let remote_rep = install_to_path(
        Client::Vscode,
        "remote-docs",
        &remote,
        &custom,
        InstallOptions::default(),
    )?;
    check!(
        remote_rep.problem.is_none(),
        "remote install_to_path failed"
    );
    check_eq!(remote_rep.entries[0].status, Status::Added, "remote status");

    let raw = fs::read_to_string(&custom)?;
    check!(raw.contains("\"remote-docs\""), "missing remote-docs key");
    check!(
        raw.contains("https://mcp.example.com/mcp"),
        "missing remote URL"
    );
    check!(raw.contains("\"work-mcp\""), "existing work-mcp lost");

    let bad_patch = update_entry_env_at_path(
        Client::Vscode,
        &custom,
        "remote-docs",
        &BTreeMap::from([("FOO".to_owned(), "bar".to_owned())]),
        &[],
        OverwriteMode::Preserve,
        mcp_dock_lib_rs::DryRunMode::Apply,
    )?;
    check!(
        bad_patch.problem.is_some(),
        "patching env on remote entry should be refused"
    );

    Ok(())
}

#[test]
fn verification_rejects_directories_invalid_env_names_and_plaintext_secrets() -> TestResult {
    let dir = tempfile::tempdir()?;
    let env = Env::rooted(dir.path(), Os::Linux);

    let fake_bin_dir = dir.path().join("bin-dir");
    fs::create_dir_all(&fake_bin_dir)?;
    let dir_entry = ServerEntry::new("dir-cmd", fake_bin_dir.display().to_string(), ["mcp"]);
    let plan = InstallPlan {
        env: &env,
        scope: Scope::User,
        dry_run: false,
    };
    let rep = execute(
        &plan,
        Client::Cursor,
        &DockAction::Install {
            entries: std::slice::from_ref(&dir_entry),
            force: true,
        },
    );
    check!(rep.problem.is_none(), "cursor install failed");

    let ver = verify_install(&env, Client::Cursor, Scope::User, &[dir_entry]);
    check!(!ver.verified, "directory binary must not verify");
    check!(
        ver.checks
            .iter()
            .any(|c| c.check == "binary_executable" && !c.passed),
        "directory should fail binary_executable: {:#?}",
        ver.checks
    );

    let real_bin = make_executable_binary(dir.path(), "real-mcp")?;
    let bad_secret_entry = ServerEntry::new("sec-srv", real_bin.display().to_string(), ["mcp"])
        .with_env("OPENAI_API_KEY", "sk-live-1234567890abcdefghij");
    let _ = execute(
        &plan,
        Client::Antigravity,
        &DockAction::Install {
            entries: std::slice::from_ref(&bad_secret_entry),
            force: true,
        },
    );
    let sec_ver = verify_install(&env, Client::Antigravity, Scope::User, &[bad_secret_entry]);
    check!(!sec_ver.verified, "plaintext secret must fail verify");
    check!(
        sec_ver
            .checks
            .iter()
            .any(|c| c.check == "secret_hygiene" && !c.passed),
        "expected secret_hygiene failure"
    );

    let err = Dock::new("demo").env_pairs(&["123BAD=val".to_owned()]);
    check!(err.is_err(), "invalid env var name must fail");

    Ok(())
}

#[test]
fn dock_file_method_installs_primary_and_extra_entries_together() -> TestResult {
    let dir = tempfile::tempdir()?;
    let bin = make_executable_binary(dir.path(), "multi-mcp")?;
    let bin_str = bin.display().to_string();
    let env = Env::rooted(dir.path(), Os::Mac);

    let extra =
        ServerEntry::new("secondary", &bin_str, ["--server", "dev"]).with_env("ROLE", "dev");
    let builder = dock("primary", ["--server", "cdp"])
        .command(&bin_str)
        .env("ROLE", "browser")
        .with_entry(extra)
        .method(InstallMethod::File)
        .only([Client::Cursor, Client::Opencode])
        .with_env(env.clone());

    let (summary, verifications) = builder.install_and_verify()?;
    check!(
        summary.is_ok(),
        "multi-entry install failed: {:#?}",
        summary.reports
    );
    for ver in &verifications {
        check!(
            ver.verified,
            "failed for {}: {:#?}",
            ver.client_id,
            ver.checks
        );
    }

    for client in [Client::Cursor, Client::Opencode] {
        let reg = registered(&env, client, Scope::User)?;
        check!(reg.contains_key("primary"), "primary missing in {client:?}");
        check!(
            reg.contains_key("secondary"),
            "secondary missing in {client:?}"
        );
    }
    Ok(())
}
