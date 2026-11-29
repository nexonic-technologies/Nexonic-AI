//! Computer Control, first step (M32): open an app, a website, a file or a
//! folder, or show a file in Finder — only with the Computer automation
//! permission, only installed apps, only http(s) links, only paths inside the
//! user's home folder. Every action is asked for by the user (directly, or by
//! confirming what Sharee or Nexa proposed in the app).

use std::path::{Path, PathBuf};
use std::process::Command;

use nexonic_permissions::Capability;
use tauri::{AppHandle, State};

use crate::AppState;

/// Where macOS keeps apps the user can open.
fn app_dirs() -> Vec<PathBuf> {
    let mut dirs = vec![
        PathBuf::from("/Applications"),
        PathBuf::from("/Applications/Utilities"),
        PathBuf::from("/System/Applications"),
        PathBuf::from("/System/Applications/Utilities"),
    ];
    if let Ok(home) = std::env::var("HOME") {
        dirs.push(Path::new(&home).join("Applications"));
    }
    dirs
}

/// Names of the installed apps ("Safari", "Notes", …), sorted, no duplicates.
pub fn installed_apps(dirs: &[PathBuf]) -> Vec<String> {
    let mut names: Vec<String> = dirs
        .iter()
        .filter_map(|d| std::fs::read_dir(d).ok())
        .flatten()
        .flatten()
        .filter_map(|e| {
            let name = e.file_name().to_string_lossy().into_owned();
            name.strip_suffix(".app").map(str::to_string)
        })
        .filter(|n| !n.is_empty() && !n.starts_with('.'))
        .collect();
    names.sort_by_key(|n| n.to_lowercase());
    names.dedup();
    names
}

/// The installed app whose name matches `want` (case and spacing forgiven).
pub fn match_app(apps: &[String], want: &str) -> Option<String> {
    let norm = |s: &str| {
        s.to_lowercase()
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
    };
    let w = norm(want.trim().trim_end_matches(".app"));
    apps.iter().find(|a| norm(a) == w).cloned()
}

/// Only plain web links.
pub fn web_link(raw: &str) -> Result<String, String> {
    let raw = raw.trim();
    let with_scheme = if raw.contains("://") {
        raw.to_string()
    } else {
        format!("https://{raw}")
    };
    let url =
        reqwest::Url::parse(&with_scheme).map_err(|_| "That is not a web address.".to_string())?;
    match url.scheme() {
        "http" | "https" if url.host_str().is_some_and(|h| h.contains('.')) => Ok(url.to_string()),
        _ => Err("Only http and https web addresses can be opened.".into()),
    }
}

/// A file or folder inside `home` (`~/…` allowed); it must exist.
pub fn home_path(raw: &str, home: &Path, want_dir: Option<bool>) -> Result<PathBuf, String> {
    let raw = raw.trim();
    let joined = if let Some(rest) = raw.strip_prefix("~/") {
        home.join(rest)
    } else if raw == "~" {
        home.to_path_buf()
    } else {
        PathBuf::from(raw)
    };
    let real = joined
        .canonicalize()
        .map_err(|_| format!("{raw} was not found."))?;
    let home_real = home.canonicalize().map_err(|e| e.to_string())?;
    if !real.starts_with(&home_real) {
        return Err("Only files and folders inside your home folder can be opened.".into());
    }
    match want_dir {
        Some(true) if !real.is_dir() => Err(format!("{raw} is not a folder.")),
        Some(false) if real.is_dir() => Err(format!("{raw} is a folder, not a file.")),
        _ => Ok(real),
    }
}

/// Installed apps, for the Computer Control page.
#[tauri::command]
pub fn computer_apps() -> Vec<String> {
    if !cfg!(target_os = "macos") {
        return Vec::new();
    }
    installed_apps(&app_dirs())
}

/// Opens an app, a web link, a file or a folder, or shows a file in Finder.
/// `kind`: "app" | "url" | "file" | "folder" | "reveal". Returns what was opened.
#[tauri::command]
pub fn computer_open(
    state: State<'_, AppState>,
    kind: String,
    target: String,
) -> Result<String, String> {
    crate::see::allowed(
        &state,
        Capability::ComputerAutomation,
        "Computer automation",
    )?;
    if !cfg!(target_os = "macos") {
        return Err("Opening things needs macOS.".into());
    }
    let home = PathBuf::from(std::env::var("HOME").map_err(|_| "no home folder")?);
    let (args, label): (Vec<String>, String) = match kind.as_str() {
        "app" => {
            let app = match_app(&computer_apps(), &target)
                .ok_or_else(|| format!("No app called \"{}\" is installed.", target.trim()))?;
            (vec!["-a".into(), app.clone()], app)
        }
        "url" => {
            let link = web_link(&target)?;
            (vec![link.clone()], link)
        }
        "file" | "folder" | "reveal" => {
            let path = home_path(
                &target,
                &home,
                match kind.as_str() {
                    "file" => Some(false),
                    "folder" => Some(true),
                    _ => None,
                },
            )?;
            let shown =
                path.to_string_lossy()
                    .replacen(&home.to_string_lossy().into_owned(), "~", 1);
            let mut a = Vec::new();
            if kind == "reveal" {
                a.push("-R".to_string());
            }
            a.push(path.to_string_lossy().into_owned());
            (a, shown)
        }
        other => return Err(format!("unknown action: {other}")),
    };
    let status = Command::new("/usr/bin/open")
        .args(&args)
        .status()
        .map_err(|e| format!("Could not open it: {e}"))?;
    if status.success() {
        Ok(label)
    } else {
        Err(format!("macOS could not open {label}."))
    }
}

/// What a typing / keys / click action may carry; anything else is refused
/// before the helper runs.
pub fn check_act(kind: &str, value: &str) -> Result<String, String> {
    let v = value.trim_matches(|c: char| c == '"' || c == '\'' || c.is_whitespace());
    match kind {
        "type" if !value.is_empty() && value.chars().count() <= 2000 => Ok(value.to_string()),
        "type" => Err("Nothing to type, or too much (2,000 characters at most).".into()),
        "keys" => {
            let ok = !v.is_empty()
                && v.split('+').all(|p| {
                    let p = p.trim().to_lowercase();
                    matches!(
                        p.as_str(),
                        "cmd"
                            | "command"
                            | "shift"
                            | "alt"
                            | "option"
                            | "opt"
                            | "ctrl"
                            | "control"
                            | "return"
                            | "enter"
                            | "tab"
                            | "space"
                            | "delete"
                            | "backspace"
                            | "escape"
                            | "esc"
                            | "left"
                            | "right"
                            | "up"
                            | "down"
                    ) || (p.chars().count() == 1
                        && p.chars()
                            .all(|c| c.is_ascii_alphanumeric() || ",./-=[];'".contains(c)))
                });
            if ok {
                Ok(v.to_string())
            } else {
                Err(format!("{v} is not a key combination I know."))
            }
        }
        "click" if !v.is_empty() && v.chars().count() <= 80 => Ok(v.to_string()),
        "click" => Err("Which button or menu item?".into()),
        other => Err(format!("unknown action: {other}")),
    }
}

/// Types text, presses a key combination or clicks a named button or menu
/// item in the app the user was working in (the one in front of Nexonic AI).
/// `kind`: "type" | "keys" | "click". Returns what was done.
#[tauri::command]
pub async fn computer_act(
    app: AppHandle,
    state: State<'_, AppState>,
    kind: String,
    value: String,
) -> Result<String, String> {
    crate::see::allowed(
        &state,
        Capability::ComputerAutomation,
        "Computer automation",
    )?;
    let value = check_act(&kind, &value)?;
    if !cfg!(target_os = "macos") {
        return Err("Acting in other apps needs macOS.".into());
    }
    let helper = crate::see::helper_path(&app).ok_or(
        "Typing and clicking are not included in this build (development build). Release builds ship them inside the app.",
    )?;
    let args = vec!["act".into(), std::process::id().to_string(), kind, value];
    let out = tauri::async_runtime::spawn_blocking(move || crate::see::run_helper(helper, args))
        .await
        .map_err(|e| e.to_string())??;
    let line: serde_json::Value = serde_json::from_str(out.lines().last().unwrap_or(""))
        .map_err(|_| "The helper gave no answer.".to_string())?;
    match line["type"].as_str() {
        Some("act") => Ok(line["did"].as_str().unwrap_or("Done").to_string()),
        _ => Err(line["message"]
            .as_str()
            .unwrap_or("It did not work.")
            .to_string()),
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn only_simple_acts_pass() {
        assert_eq!(check_act("keys", "cmd+s").unwrap(), "cmd+s");
        assert_eq!(
            check_act("keys", "Cmd + Shift + T").unwrap(),
            "Cmd + Shift + T"
        );
        assert!(check_act("keys", "cmd+fly").is_err());
        assert!(check_act("type", "").is_err());
        assert!(check_act("type", &"a".repeat(2001)).is_err());
        assert_eq!(check_act("click", "\"Save\"").unwrap(), "Save");
        assert!(check_act("shell", "rm").is_err());
    }

    use super::*;

    #[test]
    fn apps_are_listed_and_matched() {
        let dir = std::env::temp_dir().join(format!("nx-apps-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("Safari.app")).unwrap();
        std::fs::create_dir_all(dir.join("Visual Studio Code.app")).unwrap();
        std::fs::create_dir_all(dir.join("notes.txt")).unwrap();
        let apps = installed_apps(std::slice::from_ref(&dir));
        assert_eq!(
            apps,
            vec!["Safari".to_string(), "Visual Studio Code".to_string()]
        );
        assert_eq!(match_app(&apps, "safari"), Some("Safari".into()));
        assert_eq!(
            match_app(&apps, "visual  studio code.app"),
            Some("Visual Studio Code".into())
        );
        assert_eq!(match_app(&apps, "rm -rf"), None);
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn only_web_links_open() {
        assert_eq!(
            web_link("nexonictechnologies.com").unwrap(),
            "https://nexonictechnologies.com/"
        );
        assert!(web_link("http://example.com/a?b=1").is_ok());
        assert!(web_link("file:///etc/passwd").is_err());
        assert!(web_link("javascript:alert(1)").is_err());
        assert!(web_link("localhost").is_err());
    }

    #[test]
    fn only_paths_inside_home_open() {
        let home = std::env::temp_dir().join(format!("nx-home-{}", std::process::id()));
        std::fs::create_dir_all(home.join("Documents")).unwrap();
        std::fs::write(home.join("Documents/plan.txt"), "x").unwrap();
        assert!(home_path("~/Documents", &home, Some(true)).is_ok());
        assert!(home_path("~/Documents/plan.txt", &home, Some(false)).is_ok());
        assert!(home_path("~/Documents/plan.txt", &home, Some(true)).is_err());
        assert!(home_path("~/Documents/../../", &home, None).is_err());
        assert!(home_path("/etc", &home, None).is_err());
        assert!(home_path("~/missing", &home, None).is_err());
        std::fs::remove_dir_all(home).ok();
    }
}
