//! Pure declarative OS configuration path resolution without depending on `crate::env`.

use std::path::{Path, PathBuf};

/// Operating system family for declarative path resolution.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum PathOs {
    Mac,
    Windows,
    Linux,
}

/// Borrowed host directory roots required to resolve any client's user or project config path.
#[derive(Clone, Copy, Debug)]
pub(crate) struct PathRoots<'a> {
    pub(crate) os: PathOs,
    pub(crate) home: &'a Path,
    pub(crate) cwd: &'a Path,
    pub(crate) config_dir: &'a Path,
    pub(crate) data_dir: &'a Path,
    pub(crate) local_data_dir: &'a Path,
    pub(crate) xdg_config_home: Option<&'a Path>,
    pub(crate) codex_home: &'a Path,
    pub(crate) copilot_home: &'a Path,
    pub(crate) grok_home: &'a Path,
    pub(crate) kimi_code_home: &'a Path,
    pub(crate) vibe_home: &'a Path,
    pub(crate) crush_global_config: Option<&'a Path>,
    pub(crate) oterm_data_dir: &'a Path,
}

/// Named environment-derived home directory selector for client configs.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum EnvDirKind {
    Codex,
    Copilot,
    Grok,
    Vibe,
    Oterm,
    Jan,
    Kimi,
}

/// Declarative rule describing where a client stores its user-scope configuration file.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum UserPathRule {
    DotFolder(&'static str, &'static str),
    HomeRel(&'static str),
    AppSupportRel(&'static str),
    VscodeExt {
        ext_id: &'static str,
        primary: &'static str,
        legacy: Option<&'static str>,
    },
    ConfigDirRel(&'static str),
    MacWinConfigDirRel(&'static str),
    WinConfigOrHomeDotConfig {
        win_rel: &'static str,
        unix_rel: &'static str,
    },
    Windsurf,
    HomeJsonOrJsonc {
        dir_rel: &'static str,
        stem: &'static str,
    },
    HomeWithLegacy {
        primary_rel: &'static str,
        legacy_rel: &'static str,
    },
    EnvDir(EnvDirKind),
    Crush,
    Raycast,
    Zed,
    AndroidStudio,
}

/// Declarative rule describing where a client stores its project-scope configuration file.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum ProjectPathRule {
    None,
    DotFolder(&'static str, &'static str),
    Rel(&'static str),
    Crush,
    JsonOrJsonc {
        dir_rel: Option<&'static str>,
        stem: &'static str,
    },
}

pub(crate) fn resolve_user_path(rule: UserPathRule, roots: &PathRoots<'_>) -> Option<PathBuf> {
    match rule {
        UserPathRule::DotFolder(dir, file) => Some(roots.home.join(dir).join(file)),
        UserPathRule::HomeRel(rel) => Some(join_rel(roots.home, rel)),
        UserPathRule::AppSupportRel(rel) => Some(join_rel(&app_support_base(roots), rel)),
        UserPathRule::VscodeExt {
            ext_id,
            primary,
            legacy,
        } => Some(resolve_vscode_ext_path(roots, ext_id, primary, legacy)),
        UserPathRule::ConfigDirRel(rel) => Some(join_rel(roots.config_dir, rel)),
        other => resolve_os_specific_user_path(other, roots),
    }
}

fn resolve_os_specific_user_path(rule: UserPathRule, roots: &PathRoots<'_>) -> Option<PathBuf> {
    match rule {
        UserPathRule::MacWinConfigDirRel(rel) => match roots.os {
            PathOs::Mac | PathOs::Windows => Some(join_rel(roots.config_dir, rel)),
            PathOs::Linux => None,
        },
        UserPathRule::WinConfigOrHomeDotConfig { win_rel, unix_rel } => {
            Some(resolve_win_or_dot_config(roots, win_rel, unix_rel))
        }
        UserPathRule::Windsurf => Some(resolve_windsurf_path(roots)),
        UserPathRule::HomeJsonOrJsonc { dir_rel, stem } => {
            Some(resolve_home_json_or_jsonc(roots, dir_rel, stem))
        }
        UserPathRule::HomeWithLegacy {
            primary_rel,
            legacy_rel,
        } => Some(prefer_existing_legacy(
            join_rel(roots.home, primary_rel),
            join_rel(roots.home, legacy_rel),
        )),
        other => resolve_dynamic_user_path(other, roots),
    }
}

fn resolve_dynamic_user_path(rule: UserPathRule, roots: &PathRoots<'_>) -> Option<PathBuf> {
    match rule {
        UserPathRule::EnvDir(kind) => Some(resolve_env_dir_path(kind, roots)),
        UserPathRule::Crush => Some(resolve_crush_path(roots)),
        UserPathRule::Raycast => resolve_raycast_path(roots),
        UserPathRule::Zed => Some(resolve_zed_path(roots)),
        UserPathRule::AndroidStudio => latest_android_studio_mcp_path(roots),
        _ => None,
    }
}

pub(crate) fn resolve_project_path(
    rule: ProjectPathRule,
    roots: &PathRoots<'_>,
) -> Option<PathBuf> {
    match rule {
        ProjectPathRule::None => None,
        ProjectPathRule::DotFolder(dir, file) => Some(roots.cwd.join(dir).join(file)),
        ProjectPathRule::Rel(rel) => Some(join_rel(roots.cwd, rel)),
        ProjectPathRule::Crush => {
            let hidden = roots.cwd.join(".crush.json");
            if hidden.exists() {
                Some(hidden)
            } else {
                Some(roots.cwd.join("crush.json"))
            }
        }
        ProjectPathRule::JsonOrJsonc { dir_rel, stem } => {
            let dir = match dir_rel {
                Some(rel) => join_rel(roots.cwd, rel),
                None => roots.cwd.to_path_buf(),
            };
            Some(json_or_jsonc_file(&dir, stem))
        }
    }
}

pub(crate) fn config_folder_exists(roots: &PathRoots<'_>, file: &Path) -> bool {
    let mut dir = file.parent();
    while let Some(current) = dir {
        if is_shared_root(roots, current) {
            return false;
        }
        if current.exists() {
            return true;
        }
        dir = current.parent();
    }
    false
}

fn resolve_vscode_ext_path(
    roots: &PathRoots<'_>,
    ext_id: &str,
    primary_file: &str,
    legacy_file: Option<&str>,
) -> PathBuf {
    let settings_dir = app_support_base(roots)
        .join("Code")
        .join("User")
        .join("globalStorage")
        .join(ext_id)
        .join("settings");
    let primary = settings_dir.join(primary_file);
    match legacy_file {
        Some(legacy_name) => prefer_existing_legacy(primary, settings_dir.join(legacy_name)),
        None => primary,
    }
}

fn resolve_win_or_dot_config(roots: &PathRoots<'_>, win_rel: &str, unix_rel: &str) -> PathBuf {
    match roots.os {
        PathOs::Windows => join_rel(roots.config_dir, win_rel),
        PathOs::Mac => join_rel(&roots.home.join(".config"), unix_rel),
        PathOs::Linux => join_rel(&linux_config_base(roots), unix_rel),
    }
}

fn resolve_home_json_or_jsonc(roots: &PathRoots<'_>, dir_rel: &str, stem: &str) -> PathBuf {
    let dir = if roots.os == PathOs::Linux
        && let Some(stripped) = dir_rel.strip_prefix(".config/")
    {
        join_rel(&linux_config_base(roots), stripped)
    } else {
        join_rel(roots.home, dir_rel)
    };
    json_or_jsonc_file(&dir, stem)
}

fn linux_config_base(roots: &PathRoots<'_>) -> PathBuf {
    roots
        .xdg_config_home
        .map_or_else(|| roots.home.join(".config"), Path::to_path_buf)
}

fn resolve_windsurf_path(roots: &PathRoots<'_>) -> PathBuf {
    let primary =
        resolve_win_or_dot_config(roots, "devin/mcp_config.json", "devin/mcp_config.json");
    let legacy = join_rel(roots.home, ".codeium/windsurf/mcp_config.json");
    prefer_existing_legacy(primary, legacy)
}

fn resolve_env_dir_path(kind: EnvDirKind, roots: &PathRoots<'_>) -> PathBuf {
    match kind {
        EnvDirKind::Codex => roots.codex_home.join("config.toml"),
        EnvDirKind::Copilot => roots.copilot_home.join("mcp-config.json"),
        EnvDirKind::Grok => roots.grok_home.join("config.toml"),
        EnvDirKind::Vibe => roots.vibe_home.join("config.toml"),
        EnvDirKind::Oterm => roots.oterm_data_dir.join("config.json"),
        EnvDirKind::Jan => roots
            .data_dir
            .join("Jan")
            .join("data")
            .join("mcp_config.json"),
        EnvDirKind::Kimi => {
            let primary = roots.kimi_code_home.join("mcp.json");
            let legacy = roots.home.join(".kimi").join("mcp.json");
            if !primary.exists()
                && roots.kimi_code_home == roots.home.join(".kimi-code")
                && legacy.exists()
            {
                legacy
            } else {
                primary
            }
        }
    }
}

fn resolve_crush_path(roots: &PathRoots<'_>) -> PathBuf {
    if let Some(dir) = roots.crush_global_config {
        return dir.join("crush.json");
    }
    match roots.os {
        PathOs::Windows => roots.local_data_dir.join("crush").join("crush.json"),
        PathOs::Mac | PathOs::Linux => roots
            .xdg_config_home
            .map_or_else(|| roots.home.join(".config"), Path::to_path_buf)
            .join("crush")
            .join("crush.json"),
    }
}

fn resolve_raycast_path(roots: &PathRoots<'_>) -> Option<PathBuf> {
    match roots.os {
        PathOs::Mac => Some(
            roots
                .home
                .join(".config")
                .join("raycast")
                .join("mcp-config.json"),
        ),
        PathOs::Windows => Some(roots.config_dir.join("raycast").join("mcp-config.json")),
        PathOs::Linux => None,
    }
}

fn resolve_zed_path(roots: &PathRoots<'_>) -> PathBuf {
    match roots.os {
        PathOs::Windows => roots.config_dir.join("Zed").join("settings.json"),
        PathOs::Linux => roots
            .xdg_config_home
            .map_or_else(|| roots.home.join(".config"), Path::to_path_buf)
            .join("zed")
            .join("settings.json"),
        PathOs::Mac => roots.home.join(".config").join("zed").join("settings.json"),
    }
}

fn prefer_existing_legacy(primary: PathBuf, legacy: PathBuf) -> PathBuf {
    if !primary.exists() && legacy.exists() {
        legacy
    } else {
        primary
    }
}

fn join_rel(base: &Path, rel: &str) -> PathBuf {
    let mut path = base.to_path_buf();
    for segment in rel.split('/') {
        path.push(segment);
    }
    path
}

fn app_support_base(roots: &PathRoots<'_>) -> PathBuf {
    match roots.os {
        PathOs::Mac => roots.home.join("Library").join("Application Support"),
        PathOs::Windows | PathOs::Linux => roots.config_dir.to_path_buf(),
    }
}

fn compare_version_dir_names(lhs: &str, rhs: &str) -> std::cmp::Ordering {
    let mut left_parts = lhs.split(['.', '-', '_']);
    let mut right_parts = rhs.split(['.', '-', '_']);
    loop {
        match (left_parts.next(), right_parts.next()) {
            (Some(a), Some(b)) => {
                let ord = match (a.parse::<u64>(), b.parse::<u64>()) {
                    (Ok(na), Ok(nb)) => na.cmp(&nb),
                    _ => a.cmp(b),
                };
                if ord != std::cmp::Ordering::Equal {
                    return ord;
                }
            }
            (Some(_), None) => return std::cmp::Ordering::Greater,
            (None, Some(_)) => return std::cmp::Ordering::Less,
            (None, None) => return lhs.cmp(rhs),
        }
    }
}

fn latest_android_studio_mcp_path(roots: &PathRoots<'_>) -> Option<PathBuf> {
    let google_dir = app_support_base(roots).join("Google");
    if !google_dir.is_dir() {
        return None;
    }
    let entries = match std::fs::read_dir(&google_dir) {
        Ok(entries) => entries,
        Err(err) => {
            tracing::debug!(path = %google_dir.display(), error = %err, "cannot scan Android Studio config dir");
            return None;
        }
    };
    let mut best: Option<(String, PathBuf)> = None;
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        if let Some(version) = name.strip_prefix("AndroidStudio")
            && entry.path().is_dir()
        {
            let candidate = entry.path().join("mcp.json");
            if best.as_ref().is_none_or(|(prev, _)| {
                compare_version_dir_names(version, prev) == std::cmp::Ordering::Greater
            }) {
                best = Some((version.to_owned(), candidate));
            }
        }
    }
    best.map(|(_, path)| path)
}

fn is_shared_root(roots: &PathRoots<'_>, path: &Path) -> bool {
    path == roots.home
        || path == roots.config_dir
        || path == roots.data_dir
        || path == roots.local_data_dir
        || roots.xdg_config_home == Some(path)
        || path == roots.home.join(".config")
}

fn json_or_jsonc_file(dir: &Path, stem: &str) -> PathBuf {
    let json = dir.join(format!("{stem}.json"));
    let jsonc = dir.join(format!("{stem}.jsonc"));
    prefer_existing_legacy(json, jsonc)
}
