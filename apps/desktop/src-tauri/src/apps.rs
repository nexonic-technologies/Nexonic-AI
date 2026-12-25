//! The apps installed on this computer, by the name people use, and opening them.
//!
//! macOS: app bundles in the Applications folders. Windows: everything in the Start menu,
//! Store apps too. Linux: the desktop entries the app menu is made of.

#[cfg(any(test, unix))]
use std::path::PathBuf;
use std::process::Command;
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// How long the list is kept: newly installed apps show up without a restart.
const KEEP: Duration = Duration::from_secs(120);

/// An app and what the system needs to open it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct App {
    pub name: String,
    pub open: String,
}

#[cfg(any(test, target_os = "macos"))]
fn bundles(dirs: &[PathBuf]) -> Vec<App> {
    dirs.iter()
        .filter_map(|d| std::fs::read_dir(d).ok())
        .flatten()
        .flatten()
        .filter_map(|e| {
            let name = e.file_name().to_string_lossy().into_owned();
            let name = name.strip_suffix(".app")?.to_string();
            Some(App {
                open: name.clone(),
                name,
            })
        })
        .collect()
}

/// `Name=` of a desktop entry the app menu shows, with its id for `gtk-launch`.
#[cfg(any(test, all(unix, not(target_os = "macos"))))]
fn desktop_entry(id: &str, text: &str) -> Option<App> {
    let main = text.split("\n[").next()?;
    let get = |k: &str| {
        main.lines()
            .find_map(|l| l.strip_prefix(k)?.strip_prefix('='))
            .map(str::trim)
    };
    let hidden = |k: &str| get(k).is_some_and(|v| v.eq_ignore_ascii_case("true"));
    if get("Type") != Some("Application") || hidden("NoDisplay") || hidden("Hidden") {
        return None;
    }
    Some(App {
        name: get("Name").filter(|n| !n.is_empty())?.to_string(),
        open: id.to_string(),
    })
}

/// `Name<TAB>AppID` lines of the Windows Start menu.
#[cfg(any(test, target_os = "windows"))]
fn start_menu(lines: &str) -> Vec<App> {
    lines
        .lines()
        .filter_map(|l| l.trim_end().split_once('\t'))
        .filter(|(n, id)| !n.trim().is_empty() && !id.trim().is_empty())
        .map(|(n, id)| App {
            name: n.trim().to_string(),
            open: id.trim().to_string(),
        })
        .collect()
}

#[cfg(target_os = "macos")]
fn find() -> Vec<App> {
    let mut dirs: Vec<PathBuf> = [
        "/Applications",
        "/Applications/Utilities",
        "/System/Applications",
        "/System/Applications/Utilities",
    ]
    .iter()
    .map(PathBuf::from)
    .collect();
    if let Ok(home) = crate::computer::home_dir() {
        dirs.push(home.join("Applications"));
    }
    bundles(&dirs)
}

#[cfg(target_os = "windows")]
fn find() -> Vec<App> {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    Command::new("powershell")
        .args([
            "-NoProfile",
            "-NonInteractive",
            "-Command",
            "[Console]::OutputEncoding = [Text.UTF8Encoding]::new($false); Get-StartApps | ForEach-Object { $_.Name + \"`t\" + $_.AppID }",
        ])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .map(|o| start_menu(&String::from_utf8_lossy(&o.stdout)))
        .unwrap_or_default()
}

#[cfg(all(unix, not(target_os = "macos")))]
fn find() -> Vec<App> {
    let mut dirs: Vec<PathBuf> = std::env::var("XDG_DATA_DIRS")
        .unwrap_or_else(|_| "/usr/local/share:/usr/share".into())
        .split(':')
        .map(|d| PathBuf::from(d).join("applications"))
        .collect();
    dirs.push("/var/lib/flatpak/exports/share/applications".into());
    dirs.push("/var/lib/snapd/desktop/applications".into());
    if let Ok(home) = crate::computer::home_dir() {
        dirs.push(home.join(".local/share/applications"));
        dirs.push(home.join(".local/share/flatpak/exports/share/applications"));
    }
    dirs.iter()
        .filter_map(|d| std::fs::read_dir(d).ok())
        .flatten()
        .flatten()
        .filter_map(|e| {
            let file = e.file_name().to_string_lossy().into_owned();
            let id = file.strip_suffix(".desktop")?;
            desktop_entry(id, &std::fs::read_to_string(e.path()).ok()?)
        })
        .collect()
}

fn tidy(mut apps: Vec<App>) -> Vec<App> {
    apps.retain(|a| !a.name.is_empty() && !a.name.starts_with('.'));
    apps.sort_by_key(|a| a.name.to_lowercase());
    apps.dedup_by(|a, b| a.name == b.name);
    apps
}

/// Every installed app, sorted by name.
pub fn installed() -> Vec<App> {
    static LIST: Mutex<Option<(Instant, Vec<App>)>> = Mutex::new(None);
    let mut l = LIST.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((at, apps)) = l.as_ref() {
        if at.elapsed() < KEEP {
            return apps.clone();
        }
    }
    let apps = tidy(find());
    *l = Some((Instant::now(), apps.clone()));
    apps
}

/// The app whose name is `want` (case and spacing forgiven), else the only one that starts with it.
pub fn matching<'a>(apps: &'a [App], want: &str) -> Option<&'a App> {
    let norm = |s: &str| {
        s.to_lowercase()
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
    };
    let w = norm(want.trim().trim_end_matches(".app"));
    if w.is_empty() {
        return None;
    }
    apps.iter().find(|a| norm(&a.name) == w).or_else(|| {
        let mut like = apps
            .iter()
            .filter(|a| w.len() >= 3 && norm(&a.name).starts_with(&w));
        let first = like.next()?;
        like.next().is_none().then_some(first)
    })
}

/// Opens an installed app by name and returns its full name. Blocking.
pub fn open(want: &str) -> Result<String, String> {
    let apps = installed();
    let app = matching(&apps, want)
        .ok_or_else(|| format!("No app called \"{}\" is installed.", want.trim()))?;
    #[cfg(target_os = "macos")]
    let ok = Command::new("/usr/bin/open")
        .args(["-a", &app.open])
        .status()
        .is_ok_and(|s| s.success());
    // Explorer's exit code says nothing, so a successful start counts.
    #[cfg(target_os = "windows")]
    let ok = Command::new("explorer.exe")
        .arg(format!("shell:AppsFolder\\{}", app.open))
        .spawn()
        .is_ok();
    #[cfg(all(unix, not(target_os = "macos")))]
    let ok = Command::new("gtk-launch")
        .arg(&app.open)
        .status()
        .is_ok_and(|s| s.success());
    if ok {
        Ok(app.name.clone())
    } else {
        Err(format!("The system could not open {}.", app.name))
    }
}

/// Installed app names, for the Computer Control page.
#[tauri::command]
pub async fn computer_apps() -> Vec<String> {
    tauri::async_runtime::spawn_blocking(|| installed().into_iter().map(|a| a.name).collect())
        .await
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mac_bundles_are_listed_and_matched() {
        let dir = std::env::temp_dir().join(format!("nx-apps-{}", std::process::id()));
        for n in ["Safari.app", "Visual Studio Code.app", "notes.txt"] {
            std::fs::create_dir_all(dir.join(n)).unwrap();
        }
        let apps = tidy(bundles(std::slice::from_ref(&dir)));
        let names: Vec<&str> = apps.iter().map(|a| a.name.as_str()).collect();
        assert_eq!(names, ["Safari", "Visual Studio Code"]);
        assert_eq!(matching(&apps, "safari").unwrap().name, "Safari");
        assert_eq!(
            matching(&apps, "visual  studio code.app").unwrap().name,
            "Visual Studio Code"
        );
        assert_eq!(
            matching(&apps, "visual").unwrap().name,
            "Visual Studio Code"
        );
        assert!(matching(&apps, "rm -rf").is_none() && matching(&apps, " ").is_none());
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn linux_entries_and_the_windows_start_menu_are_read() {
        let entry = "[Desktop Entry]\nType=Application\nName=Text Editor\nExec=gedit %U\n[Desktop Action new]\nName=New Window";
        assert_eq!(
            desktop_entry("org.gnome.gedit", entry),
            Some(App {
                name: "Text Editor".into(),
                open: "org.gnome.gedit".into()
            })
        );
        assert_eq!(
            desktop_entry(
                "x",
                &format!("{}\n", entry.replace("Exec", "NoDisplay=true\nExec"))
            ),
            None
        );
        let win = start_menu("Calculator\tMicrosoft.WindowsCalculator_8wekyb3d8bbwe!App\r\n\r\nNotepad\tC:\\Windows\\notepad.exe\r\n");
        assert_eq!(win.len(), 2);
        assert_eq!(win[1].open, "C:\\Windows\\notepad.exe");
    }

    #[test]
    fn two_possible_apps_are_never_guessed() {
        let app = |n: &str| App {
            name: n.into(),
            open: n.into(),
        };
        let apps = [app("Microsoft Word"), app("Microsoft Excel")];
        assert!(matching(&apps, "microsoft").is_none());
        assert_eq!(
            matching(&apps, "microsoft w").unwrap().name,
            "Microsoft Word"
        );
    }
}
