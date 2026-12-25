//! Computer Control (M32): open an app, website, file, folder or settings page, and the
//! checks every step (type, keys, click, scroll, …) passes before `hands.rs` carries it out —
//! only with Computer automation permission. Also the user's saved workflows.

use std::path::{Path, PathBuf};
use std::process::Command;

use nexonic_memory_engine::persist::PersistentMemory;
use nexonic_permissions::Capability;
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, State};

use crate::apps::{installed, matching, App};
use crate::AppState;

const WORKFLOWS_KEY: &str = "computer.workflows";
const MAX_WORKFLOW_STEPS: usize = 8;
const MAX_SAVED_WORKFLOWS: usize = 12;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkflowStep {
    pub kind: String,
    pub target: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkflowPreset {
    pub id: String,
    pub name: String,
    pub steps: Vec<WorkflowStep>,
    pub created_at: u64,
}

/// The user's home folder on every platform (HOME on macOS/Linux, USERPROFILE on Windows).
pub fn home_dir() -> Result<PathBuf, String> {
    std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .filter(|h| !h.is_empty())
        .map(PathBuf::from)
        .ok_or_else(|| "no home folder".to_string())
}

/// Only plain web links.
pub fn web_link(raw: &str) -> Result<String, String> {
    let raw = raw.trim();
    if raw.is_empty()
        || raw.len() > 2048
        || raw.chars().any(|c| c.is_whitespace() || c.is_control())
    {
        return Err("That is not a web address.".into());
    }
    let with_scheme = if raw.contains("://") {
        raw.to_string()
    } else {
        format!("https://{raw}")
    };
    let url =
        reqwest::Url::parse(&with_scheme).map_err(|_| "That is not a web address.".to_string())?;
    if !url.username().is_empty() || url.password().is_some() {
        return Err("Web addresses cannot contain embedded login credentials.".into());
    }
    match url.scheme() {
        "http" | "https" if url.host_str().is_some_and(|h| h.contains('.')) => Ok(url.to_string()),
        _ => Err("Only http and https web addresses can be opened.".into()),
    }
}

/// Windows spells resolved paths as `\\?\C:\…`, which Explorer, the Recycle Bin
/// and people do not expect: the plain form. Other systems: unchanged.
pub(crate) fn plain_path(p: PathBuf) -> PathBuf {
    let s = p.to_string_lossy();
    if let Some(rest) = s.strip_prefix(r"\\?\UNC\") {
        PathBuf::from(format!(r"\\{rest}"))
    } else if let Some(rest) = s.strip_prefix(r"\\?\") {
        PathBuf::from(rest)
    } else {
        p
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
    let real = plain_path(real);
    match want_dir {
        Some(true) if !real.is_dir() => Err(format!("{raw} is not a folder.")),
        Some(false) if real.is_dir() => Err(format!("{raw} is a folder, not a file.")),
        _ => Ok(real),
    }
}

/// Opens an app, a web link, a file or a folder, or shows a file in Finder.
/// `kind`: "app" | "url" | "file" | "folder" | "reveal". Returns what was opened.
#[tauri::command]
pub async fn computer_open(
    app: AppHandle,
    state: State<'_, AppState>,
    kind: String,
    target: String,
) -> Result<String, String> {
    crate::see::allowed(
        &state,
        Capability::ComputerAutomation,
        "Computer automation",
    )?;
    crate::rules::refuse_if_never(&state, &kind, &target)?;
    // Starting another program can take a moment: never on the window's own thread.
    let out = tauri::async_runtime::spawn_blocking(move || open_now(&kind, &target))
        .await
        .map_err(|e| e.to_string())?;
    if let Ok(msg) = &out {
        crate::cognition::pulse_later(&app, "Action", msg.clone(), true);
    }
    out
}

/// A link the user clicked in the app: their own browser, no permission of Nexo's needed.
#[tauri::command]
pub async fn open_link(url: String) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || open_in_browser(&url))
        .await
        .map_err(|e| e.to_string())?
}

/// M100: settings panes Nexo can open directly (macOS System Settings ids,
/// Windows ms-settings pages). Unknown names open the Settings app itself.
const SETTINGS_PANES: &[(&[&str], &str, &str)] = &[
    (
        &[
            "display",
            "displays",
            "brightness",
            "night shift",
            "resolution",
        ],
        "com.apple.Displays-Settings.extension",
        "display",
    ),
    (
        &[
            "sound",
            "volume",
            "audio",
            "output",
            "input",
            "microphone level",
        ],
        "com.apple.Sound-Settings.extension",
        "sound",
    ),
    (
        &["wi-fi", "wifi", "wireless"],
        "com.apple.wifi-settings-extension",
        "network-wifi",
    ),
    (
        &["network", "ethernet", "vpn", "proxy"],
        "com.apple.Network-Settings.extension",
        "network",
    ),
    (&["bluetooth"], "com.apple.BluetoothSettings", "bluetooth"),
    (
        &["battery", "power", "energy", "power mode"],
        "com.apple.Battery-Settings.extension",
        "batterysaver",
    ),
    (
        &["notifications", "notification"],
        "com.apple.Notifications-Settings.extension",
        "notifications",
    ),
    (
        &["focus", "do not disturb", "dnd"],
        "com.apple.Focus-Settings.extension",
        "quiethours",
    ),
    (
        &[
            "appearance",
            "dark mode",
            "light mode",
            "accent colour",
            "accent color",
            "colors",
            "colours",
        ],
        "com.apple.Appearance-Settings.extension",
        "colors",
    ),
    (
        &[
            "desktop",
            "dock",
            "desktop & dock",
            "taskbar",
            "menu bar",
            "stage manager",
            "hot corners",
        ],
        "com.apple.Desktop-Settings.extension",
        "taskbar",
    ),
    (
        &["wallpaper", "background"],
        "com.apple.Wallpaper-Settings.extension",
        "personalization-background",
    ),
    (
        &["screen saver", "screensaver"],
        "com.apple.ScreenSaver-Settings.extension",
        "lockscreen",
    ),
    (
        &["lock screen", "screen lock", "sleep"],
        "com.apple.Lock-Screen-Settings.extension",
        "lockscreen",
    ),
    (
        &[
            "keyboard",
            "shortcuts",
            "keyboard shortcuts",
            "input sources",
            "dictation",
        ],
        "com.apple.Keyboard-Settings.extension",
        "keyboard",
    ),
    (
        &["trackpad", "touchpad"],
        "com.apple.Trackpad-Settings.extension",
        "devices-touchpad",
    ),
    (
        &["mouse"],
        "com.apple.Mouse-Settings.extension",
        "mousetouchpad",
    ),
    (
        &[
            "privacy",
            "security",
            "privacy & security",
            "permissions",
            "location services",
            "screen recording",
            "accessibility permission",
        ],
        "com.apple.settings.PrivacySecurity.extension",
        "privacy",
    ),
    (
        &[
            "accessibility",
            "zoom",
            "voiceover",
            "narrator",
            "text size",
        ],
        "com.apple.Accessibility-Settings.extension",
        "easeofaccess",
    ),
    (
        &["users", "users & groups", "accounts", "account"],
        "com.apple.Users-Groups-Settings.extension",
        "yourinfo",
    ),
    (
        &["general", "about", "about this mac"],
        "com.apple.systempreferences.GeneralSettings",
        "about",
    ),
    (
        &["software update", "update", "updates", "windows update"],
        "com.apple.Software-Update-Settings.extension",
        "windowsupdate",
    ),
    (
        &["storage", "disk space"],
        "com.apple.settings.Storage",
        "storagesense",
    ),
    (
        &[
            "date & time",
            "date and time",
            "time zone",
            "timezone",
            "clock",
        ],
        "com.apple.Date-Time-Settings.extension",
        "dateandtime",
    ),
    (
        &["sharing", "airdrop", "remote login", "file sharing"],
        "com.apple.Sharing-Settings.extension",
        "crossdevice",
    ),
    (
        &["printers", "printer", "scanners", "print"],
        "com.apple.Print-Scan-Settings.extension",
        "printers",
    ),
    (
        &["control center", "control centre"],
        "com.apple.ControlCenter-Settings.extension",
        "taskbar",
    ),
    (
        &["siri", "cortana", "voice assistant"],
        "com.apple.Siri-Settings.extension",
        "privacy-speech",
    ),
    (
        &["login items", "startup apps", "open at login"],
        "com.apple.LoginItems-Settings.extension",
        "startupapps",
    ),
    (
        &["language", "language & region", "region"],
        "com.apple.Localization-Settings.extension",
        "regionlanguage",
    ),
];

fn settings_entry(
    name: &str,
) -> Option<&'static (&'static [&'static str], &'static str, &'static str)> {
    let n = name
        .trim()
        .trim_end_matches(" settings")
        .trim()
        .to_lowercase();
    SETTINGS_PANES
        .iter()
        .find(|(names, _, _)| names.iter().any(|x| *x == n))
        .or_else(|| {
            SETTINGS_PANES
                .iter()
                .find(|(names, _, _)| names.iter().any(|x| x.len() > 3 && n.contains(x)))
        })
}

/// The system URI for a settings pane; the Settings app itself when unknown.
pub fn settings_uri(name: &str, windows: bool) -> String {
    match (settings_entry(name), windows) {
        (Some((_, _, win)), true) => format!("ms-settings:{win}"),
        (Some((_, mac, _)), false) => format!("x-apple.systempreferences:{mac}"),
        (None, true) => "ms-settings:".into(),
        (None, false) => "x-apple.systempreferences:".into(),
    }
}

fn settings_label(name: &str) -> String {
    match settings_entry(name) {
        Some((names, _, _)) => format!("{} settings", names[0]),
        None => "Settings".into(),
    }
}

/// Opens an app, link, file, folder or settings page and says what was opened. Blocking.
pub(crate) fn open_now(kind: &str, target: &str) -> Result<String, String> {
    let home = home_dir()?;
    let (args, label): (Vec<String>, String) = match kind {
        "app" => return crate::apps::open(target),
        "settings" => {
            let uri = settings_uri(target, cfg!(target_os = "windows"));
            return open_external_scheme(&uri).map(|_| settings_label(target));
        }
        "url" => {
            let link = web_link(target)?;
            (vec![link.clone()], link)
        }
        "file" | "folder" | "reveal" => {
            let path = home_path(
                target,
                &home,
                match kind {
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
    launch(kind, &args, label)
}

/// Launches a safe whitelisted desktop URI scheme (`mailto:`, `x-apple.systempreferences:`, `ms-settings:`).
/// Longest external URI we hand to the OS launcher (a 2,000-character email body
/// percent-encodes to at most 24 KB even for 4-byte characters; Windows command lines allow 32 KB).
pub(crate) const MAX_EXTERNAL_URI: usize = 28_000;

/// Opens an https page in the user's default browser (OAuth sign-in, M103).
pub(crate) fn open_in_browser(url: &str) -> Result<(), String> {
    let link = web_link(url)?;
    launch("url", std::slice::from_ref(&link), link.clone()).map(|_| ())
}

pub(crate) fn open_external_scheme(uri: &str) -> Result<(), String> {
    let trimmed = uri.trim();
    if trimmed.is_empty()
        || trimmed.len() > MAX_EXTERNAL_URI
        || trimmed.chars().any(|c| c.is_control() || c.is_whitespace())
    {
        return Err("Invalid system URI format.".into());
    }
    let allowed_scheme = trimmed.starts_with("mailto:")
        || trimmed.starts_with("x-apple.systempreferences:")
        || trimmed.starts_with("ms-settings:");
    if !allowed_scheme {
        return Err("Blocked unsupported URI scheme.".into());
    }
    let args = vec![trimmed.to_string()];
    launch("url", &args, trimmed.to_string()).map(|_| ())
}

#[cfg(target_os = "macos")]
fn launch(_kind: &str, args: &[String], label: String) -> Result<String, String> {
    let status = Command::new("/usr/bin/open")
        .args(args)
        .status()
        .map_err(|e| format!("Could not open it: {e}"))?;
    if status.success() {
        Ok(label)
    } else {
        Err(format!("macOS could not open {label}."))
    }
}

/// Windows: links through the URL handler, files and folders in Explorer
/// (Explorer's exit code is not meaningful, so a successful start counts).
#[cfg(target_os = "windows")]
fn launch(kind: &str, args: &[String], label: String) -> Result<String, String> {
    let target = args.last().cloned().unwrap_or_default();
    let spawned = match kind {
        "url" => Command::new("rundll32")
            .args(["url.dll,FileProtocolHandler", &target])
            .spawn(),
        "reveal" => Command::new("explorer")
            .arg(format!("/select,{target}"))
            .spawn(),
        _ => Command::new("explorer").arg(&target).spawn(),
    };
    spawned
        .map(|_| label)
        .map_err(|e| format!("Could not open it: {e}"))
}

/// Linux and other Unix desktops: the desktop's default handler (xdg-open);
/// "reveal" opens the containing folder.
#[cfg(not(any(target_os = "macos", target_os = "windows")))]
fn launch(kind: &str, args: &[String], label: String) -> Result<String, String> {
    let mut target = PathBuf::from(args.last().cloned().unwrap_or_default());
    if kind == "reveal" {
        if let Some(parent) = target.parent() {
            target = parent.to_path_buf();
        }
    }
    let status = Command::new("xdg-open")
        .arg(&target)
        .status()
        .map_err(|e| format!("Could not open it (is xdg-open installed?): {e}"))?;
    if status.success() {
        Ok(label)
    } else {
        Err(format!("The desktop could not open {label}."))
    }
}

/// What a typing / keys / click action may carry; anything else is refused
/// before the helper runs.
pub fn check_act(kind: &str, value: &str) -> Result<String, String> {
    let v = value.trim_matches(|c: char| c == '"' || c == '\'' || c.is_whitespace());
    match kind {
        "type" if !value.is_empty() && !value.contains('\0') && value.chars().count() <= 2000 => {
            Ok(value.to_string())
        }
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
        // M106: "at 640,410 | Send button" clicks a point in the last screen picture.
        "click" | "double" | "right" if v.to_ascii_lowercase().starts_with("at ") => {
            picture_point(v)
                .map(|_| v.to_string())
                .ok_or_else(|| "Write the point as: at <x>,<y> | <what it is>".to_string())
        }
        "click" | "double" | "right" if !v.is_empty() && v.chars().count() <= 80 => {
            Ok(v.to_string())
        }
        "click" | "double" | "right" => Err("Which button or menu item?".into()),
        "scroll" => {
            let l = v.to_ascii_lowercase();
            let mut parts = l.split_whitespace();
            let dir = parts.next().unwrap_or("");
            let n: u32 = parts.next().map_or(Ok(3), str::parse).unwrap_or(0);
            if matches!(dir, "up" | "down") && (1..=20).contains(&n) && parts.next().is_none() {
                Ok(format!("{dir} {n}"))
            } else {
                Err("Scroll `up` or `down`, with 1 to 20 steps if you like: down 5.".into())
            }
        }
        other => Err(format!("unknown action: {other}")),
    }
}

/// `at 640,410 | Send button` → (640, 410) in picture pixels.
pub fn picture_point(v: &str) -> Option<(f64, f64)> {
    let rest = v.trim().get(3..)?.split('|').next()?.trim();
    let (x, y) = rest.split_once(',')?;
    let (x, y): (f64, f64) = (x.trim().parse().ok()?, y.trim().parse().ok()?);
    ((0.0..=10_000.0).contains(&x) && (0.0..=10_000.0).contains(&y)).then_some((x, y))
}

/// Turns "click at x,y" into a click at the matching screen point of the last look.
pub(crate) fn resolve_point(kind: &str, value: &str) -> Result<(String, String), String> {
    if !matches!(kind, "click" | "double" | "right")
        || !value.trim().to_ascii_lowercase().starts_with("at ")
    {
        return Ok((kind.to_string(), value.to_string()));
    }
    let (px, py) = picture_point(value).ok_or("Write the point as: at <x>,<y> | <what it is>")?;
    let frame = crate::see::last_frame().ok_or(
        "Look at the screen first (TOOL: see screen), then click a point in that picture.",
    )?;
    let (sx, sy) = crate::see::picture_to_screen(&frame, px, py)
        .ok_or("That point is outside the last screen picture.")?;
    Ok((
        format!("{kind}at"),
        format!("{},{}", sx.round(), sy.round()),
    ))
}

/// Parses a `"wait"` duration in milliseconds (100..=3000 ms).
pub fn parse_wait_ms(raw: &str) -> Result<u64, String> {
    let clean = raw
        .trim()
        .trim_end_matches("ms")
        .trim()
        .parse::<u64>()
        .map_err(|_| "Pause step expects milliseconds between 100 and 3000.".to_string())?;
    if (100..=3000).contains(&clean) {
        Ok(clean)
    } else {
        Err("Pause step must be between 100 and 3000 ms.".into())
    }
}

/// Validates a single step cleanly before execution or saving.
pub fn validate_step(
    kind: &str,
    target: &str,
    home: &Path,
    apps: &[App],
) -> Result<WorkflowStep, String> {
    let lower = kind.trim().to_ascii_lowercase();
    let clean_kind = match lower.as_str() {
        "press" => "keys",
        other => other,
    };
    let clean_target = target.trim();
    match clean_kind {
        "app" => {
            let app = matching(apps, clean_target)
                .ok_or_else(|| format!("No app called \"{clean_target}\" is installed."))?;
            Ok(WorkflowStep {
                kind: "app".into(),
                target: app.name.clone(),
            })
        }
        "url" => Ok(WorkflowStep {
            kind: "url".into(),
            target: web_link(clean_target)?,
        }),
        "settings" => Ok(WorkflowStep {
            kind: "settings".into(),
            target: clean_target.chars().take(80).collect(),
        }),
        "file" | "folder" | "reveal" => {
            let want_dir = match clean_kind {
                "file" => Some(false),
                "folder" => Some(true),
                _ => None,
            };
            let _ = home_path(clean_target, home, want_dir)?;
            Ok(WorkflowStep {
                kind: clean_kind.to_string(),
                target: clean_target.to_string(),
            })
        }
        "type" | "keys" | "click" | "double" | "right" | "scroll" => Ok(WorkflowStep {
            kind: clean_kind.to_string(),
            target: check_act(clean_kind, target)?,
        }),
        "wait" => {
            let ms = parse_wait_ms(clean_target)?;
            Ok(WorkflowStep {
                kind: "wait".into(),
                target: ms.to_string(),
            })
        }
        other => Err(format!("Unknown workflow step: {other}")),
    }
}

/// Validates every step up front so partial bad workflows never start.
pub fn validate_workflow(
    steps: &[WorkflowStep],
    home: &Path,
    apps: &[App],
) -> Result<Vec<WorkflowStep>, String> {
    if steps.is_empty() {
        return Err("Add at least one step to the workflow.".into());
    }
    if steps.len() > MAX_WORKFLOW_STEPS {
        return Err(format!(
            "Workflows allow at most {MAX_WORKFLOW_STEPS} steps for safety."
        ));
    }
    steps
        .iter()
        .map(|s| validate_step(&s.kind, &s.target, home, apps))
        .collect()
}

fn load_workflows(mem: &PersistentMemory) -> Vec<WorkflowPreset> {
    mem.get_value(WORKFLOWS_KEY)
        .ok()
        .flatten()
        .and_then(|v| serde_json::from_str(&v).ok())
        .unwrap_or_default()
}

fn store_workflows(mem: &mut PersistentMemory, list: &[WorkflowPreset]) -> Result<(), String> {
    let json = serde_json::to_string(list).map_err(|e| e.to_string())?;
    mem.put(WORKFLOWS_KEY, &json).map_err(|e| e.to_string())
}

pub fn save_workflow_in_mem(
    mem: &mut PersistentMemory,
    name: &str,
    steps: &[WorkflowStep],
    home: &Path,
    apps: &[App],
    now_secs: u64,
) -> Result<Vec<WorkflowPreset>, String> {
    let clean_name = name.split_whitespace().collect::<Vec<_>>().join(" ");
    if !(2..=60).contains(&clean_name.chars().count()) {
        return Err("Workflow name should be between 2 and 60 characters.".into());
    }
    let validated = validate_workflow(steps, home, apps)?;
    let mut list = load_workflows(mem);
    let key = clean_name.to_lowercase();
    list.retain(|w| w.name.to_lowercase() != key);
    list.push(WorkflowPreset {
        id: format!("wf_{now_secs}_{}", list.len()),
        name: clean_name,
        steps: validated,
        created_at: now_secs,
    });
    let overflow = list.len().saturating_sub(MAX_SAVED_WORKFLOWS);
    if overflow > 0 {
        list.drain(..overflow);
    }
    store_workflows(mem, &list)?;
    Ok(list)
}

pub fn delete_workflow_in_mem(
    mem: &mut PersistentMemory,
    id: &str,
) -> Result<Vec<WorkflowPreset>, String> {
    let mut list = load_workflows(mem);
    list.retain(|w| w.id != id);
    store_workflows(mem, &list)?;
    Ok(list)
}

#[tauri::command]
/// Lists user-saved Computer Control multi-step workflows.
pub fn computer_workflows_list(state: State<'_, AppState>) -> Vec<WorkflowPreset> {
    state
        .memory
        .lock()
        .map(|m| load_workflows(&m))
        .unwrap_or_default()
}

#[tauri::command]
/// Validates and saves a reusable multi-step workflow.
pub fn computer_workflows_save(
    state: State<'_, AppState>,
    name: String,
    steps: Vec<WorkflowStep>,
) -> Result<Vec<WorkflowPreset>, String> {
    let home = home_dir()?;
    let apps = installed();
    let now = crate::now_secs();
    let mut m = state.memory.lock().map_err(|e| e.to_string())?;
    save_workflow_in_mem(&mut m, &name, &steps, &home, &apps, now)
}

#[tauri::command]
/// Deletes a saved multi-step workflow.
pub fn computer_workflows_delete(
    state: State<'_, AppState>,
    id: String,
) -> Result<Vec<WorkflowPreset>, String> {
    let mut m = state.memory.lock().map_err(|e| e.to_string())?;
    delete_workflow_in_mem(&mut m, &id)
}

#[cfg(test)]
mod tests {
    #[test]
    fn windows_paths_lose_their_technical_prefix() {
        let plain = |p: &str| plain_path(PathBuf::from(p)).to_string_lossy().into_owned();
        assert_eq!(plain(r"\\?\C:\Users\ali\a.txt"), r"C:\Users\ali\a.txt");
        assert_eq!(plain(r"\\?\UNC\nas\docs"), r"\\nas\docs");
        assert_eq!(plain("/home/ali/a.txt"), "/home/ali/a.txt");
    }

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
        assert_eq!(check_act("double", "report.pdf").unwrap(), "report.pdf");
        assert_eq!(check_act("scroll", "Down").unwrap(), "down 3");
        assert_eq!(check_act("scroll", "up 10").unwrap(), "up 10");
        for bad in ["", "left", "down 0", "down 99", "down 2 x"] {
            assert!(check_act("scroll", bad).is_err(), "{bad}");
        }
    }

    use super::*;

    #[test]
    fn only_web_links_open() {
        assert_eq!(
            web_link("nexonictechnologies.com").unwrap(),
            "https://nexonictechnologies.com/"
        );
        assert!(web_link("http://example.com/a?b=1").is_ok());
        // M106: clicking a point in the screen picture
        assert_eq!(
            picture_point("at 640, 410 | Send button"),
            Some((640.0, 410.0))
        );
        assert_eq!(picture_point("at 12,30"), Some((12.0, 30.0)));
        assert_eq!(picture_point("at x,y"), None);
        assert!(check_act("click", "at 640,410 | Send").is_ok());
        assert!(check_act("click", "at nowhere").is_err());
        // M100: settings panes
        assert_eq!(
            settings_uri("Displays", false),
            "x-apple.systempreferences:com.apple.Displays-Settings.extension"
        );
        assert_eq!(
            settings_uri("bluetooth settings", true),
            "ms-settings:bluetooth"
        );
        assert_eq!(
            settings_uri("turn on night shift", false),
            "x-apple.systempreferences:com.apple.Displays-Settings.extension"
        );
        assert_eq!(
            settings_uri("something unknown", false),
            "x-apple.systempreferences:"
        );
        assert_eq!(settings_uri("Wi-Fi", true), "ms-settings:network-wifi");
        assert!(web_link("file:///etc/passwd").is_err());
        assert!(web_link("javascript:alert(1)").is_err());
        assert!(web_link("localhost").is_err());
        assert!(web_link("https://user:pass@example.com").is_err());
        assert!(web_link("https://example.com\nopen").is_err());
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

    #[test]
    fn workflow_validation_checks_all_steps_and_bounds() {
        let home = std::env::temp_dir().join(format!("nx-wf-{}", std::process::id()));
        std::fs::create_dir_all(home.join("Documents")).unwrap();
        let apps = ["Safari", "Notes"].map(|n| App {
            name: n.into(),
            open: n.into(),
        });

        assert!(validate_workflow(&[], &home, &apps).is_err());
        assert!(validate_workflow(
            &vec![
                WorkflowStep {
                    kind: "app".into(),
                    target: "Notes".into(),
                };
                MAX_WORKFLOW_STEPS + 1
            ],
            &home,
            &apps
        )
        .is_err());

        // Invalid later step rejects the entire workflow upfront.
        let bad = vec![
            WorkflowStep {
                kind: "app".into(),
                target: "notes".into(),
            },
            WorkflowStep {
                kind: "wait".into(),
                target: "20".into(),
            },
        ];
        assert!(validate_workflow(&bad, &home, &apps).is_err());

        let good = vec![
            WorkflowStep {
                kind: "app".into(),
                target: "notes".into(),
            },
            WorkflowStep {
                kind: "wait".into(),
                target: "400ms".into(),
            },
            WorkflowStep {
                kind: "type".into(),
                target: "Hello team".into(),
            },
            WorkflowStep {
                kind: "press".into(),
                target: "cmd+s".into(),
            },
        ];
        let normalized = validate_workflow(&good, &home, &apps).unwrap();
        assert_eq!(normalized[0].target, "Notes");
        assert_eq!(normalized[1].target, "400");
        assert_eq!(normalized[3].kind, "keys");

        std::fs::remove_dir_all(home).ok();
    }

    #[test]
    fn workflow_presets_save_and_delete_in_memory() {
        let state = AppState::in_memory_for_tests().unwrap();
        let home = std::env::temp_dir().join(format!("nx-wf-mem-{}", std::process::id()));
        std::fs::create_dir_all(&home).unwrap();
        let apps = ["Safari", "Notes"].map(|n| App {
            name: n.into(),
            open: n.into(),
        });
        let mut m = state.memory.lock().unwrap();

        let list = save_workflow_in_mem(
            &mut m,
            "Morning Notes",
            &[
                WorkflowStep {
                    kind: "app".into(),
                    target: "Notes".into(),
                },
                WorkflowStep {
                    kind: "type".into(),
                    target: "Daily goals".into(),
                },
            ],
            &home,
            &apps,
            100,
        )
        .unwrap();
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].name, "Morning Notes");

        let id = list[0].id.clone();
        let after = delete_workflow_in_mem(&mut m, &id).unwrap();
        assert!(after.is_empty());

        std::fs::remove_dir_all(home).ok();
    }
}
