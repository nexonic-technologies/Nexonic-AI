//! M90: file operations Nexo can do for the user, always after confirmation.
//!
//! Everything stays inside the home folder, never touches hidden or system
//! folders (`~/.ssh`, `~/Library`, `AppData`, …), never overwrites an existing
//! file, and "delete" always means "move to the Trash / Recycle Bin" so it can be
//! undone. Targets look like `<op> | <path> | <second argument>`:
//!
//! - `create_folder | ~/Documents/Invoices`
//! - `write_file | ~/Documents/notes.md | text…` (new file only)
//! - `append_file | ~/Documents/notes.md | text…` (existing text file)
//! - `move | ~/Downloads/a.pdf | ~/Documents` (into a folder, or to a new path)
//! - `copy | ~/Downloads/a.pdf | ~/Documents/a-copy.pdf`
//! - `rename | ~/Downloads/a.pdf | Invoice 2026.pdf`
//! - `trash | ~/Downloads/old.zip`

use std::path::{Component, Path, PathBuf};

/// Largest text Nexo writes or appends in one step.
pub const MAX_WRITE_BYTES: usize = 200_000;

/// Top-level home folders Nexo never changes.
const PROTECTED_TOP: &[&str] = &["Library", "AppData", "Applications", "snap"];

/// Text formats `append_file` accepts.
const TEXT_EXT: &[&str] = &[
    "txt", "md", "markdown", "csv", "tsv", "json", "log", "html", "htm", "xml", "yaml", "yml",
    "ini", "toml",
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FileOp {
    CreateFolder(String),
    WriteFile(String, String),
    AppendFile(String, String),
    Move(String, String),
    Copy(String, String),
    Rename(String, String),
    Trash(String),
}

/// Parses `<op> | <path> | <arg>`.
pub fn parse(target: &str) -> Result<FileOp, String> {
    let mut parts = target.splitn(3, '|').map(str::trim);
    let op = parts
        .next()
        .unwrap_or("")
        .to_ascii_lowercase()
        .replace([' ', '-'], "_");
    let path = parts.next().unwrap_or("").to_string();
    let raw_arg = parts.next().unwrap_or("");
    if path.is_empty() {
        return Err(
            "Say which file or folder, e.g. `move | ~/Downloads/a.pdf | ~/Documents`.".into(),
        );
    }
    let need_arg = |what: &str| {
        if raw_arg.is_empty() {
            Err(format!("Add the {what} after a second `|`."))
        } else {
            Ok(raw_arg.to_string())
        }
    };
    let need_text = || need_arg("text").map(|a| crate::tools::line_breaks(&a));
    Ok(match op.as_str() {
        "create_folder" | "mkdir" | "new_folder" => FileOp::CreateFolder(path),
        "write_file" | "create_file" | "new_file" | "write" => {
            FileOp::WriteFile(path, need_text()?)
        }
        "append_file" | "append" => FileOp::AppendFile(path, need_text()?),
        "move" => FileOp::Move(path, need_arg("destination")?),
        "copy" => FileOp::Copy(path, need_arg("destination")?),
        "rename" => FileOp::Rename(path, need_arg("new name")?),
        "trash" | "delete" | "remove" | "recycle" => FileOp::Trash(path),
        _ => {
            return Err(
                "Use one of: create_folder, write_file, append_file, move, copy, rename, trash."
                    .into(),
            )
        }
    })
}

fn expand(raw: &str, home: &Path) -> PathBuf {
    let raw = raw.trim().trim_matches(['"', '\'']);
    if let Some(rest) = raw.strip_prefix("~/") {
        home.join(rest)
    } else if raw == "~" {
        home.to_path_buf()
    } else {
        PathBuf::from(raw)
    }
}

/// Rejects hidden folders, system folders and anything outside `home_real`.
fn check_inside(real: &Path, home_real: &Path) -> Result<(), String> {
    let rel = real
        .strip_prefix(home_real)
        .map_err(|_| "Nexo can only change files inside your home folder.".to_string())?;
    let mut comps = rel.components();
    let Some(Component::Normal(first)) = comps.next() else {
        return Err("Nexo will not change your home folder itself.".into());
    };
    let first = first.to_string_lossy();
    if PROTECTED_TOP.iter().any(|p| first.eq_ignore_ascii_case(p)) {
        return Err(format!(
            "~/{first} holds system and app data; Nexo leaves it alone."
        ));
    }
    for c in rel.components() {
        if let Component::Normal(n) = c {
            if n.to_string_lossy().starts_with('.') {
                return Err("Hidden files and folders (like ~/.ssh) are off-limits.".into());
            }
        }
    }
    Ok(())
}

/// An existing file or folder inside home (symlinks resolved).
pub fn existing(raw: &str, home: &Path) -> Result<PathBuf, String> {
    let home_real = home.canonicalize().map_err(|e| e.to_string())?;
    let real = expand(raw, home)
        .canonicalize()
        .map_err(|_| format!("{} was not found.", raw.trim()))?;
    check_inside(&real, &home_real)?;
    Ok(crate::computer::plain_path(real))
}

/// A path that must not exist yet, whose parent folder exists inside home.
pub fn fresh(raw: &str, home: &Path) -> Result<PathBuf, String> {
    let home_real = home.canonicalize().map_err(|e| e.to_string())?;
    let wanted = expand(raw, home);
    let name = wanted
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .filter(|n| valid_name(n))
        .ok_or("Give the new file or folder a plain name (no slashes, not starting with a dot).")?;
    let parent = wanted
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .ok_or("Say which folder it goes in, e.g. ~/Documents/name.")?
        .canonicalize()
        .map_err(|_| "The folder it should go in does not exist.".to_string())?;
    let target = parent.join(&name);
    check_inside(&target, &home_real)?;
    let target = crate::computer::plain_path(target);
    if target.exists() {
        return Err(format!(
            "{} already exists; Nexo never overwrites files.",
            target.display()
        ));
    }
    Ok(target)
}

/// A plain file or folder name.
pub fn valid_name(n: &str) -> bool {
    let n = n.trim();
    !n.is_empty()
        && n.len() <= 255
        && !n.starts_with('.')
        && n != ".."
        && !n
            .chars()
            .any(|c| matches!(c, '/' | '\\' | ':' | '\0') || c.is_control())
}

/// Summary + structured undo inverse resolved from actual canonicalized paths.
pub struct FileOutcome {
    pub summary: String,
    pub inverse: Option<String>,
}

/// Runs a parsed operation and returns both the summary and exact undo inverse.
pub fn run_recorded(op: &FileOp, home: &Path) -> Result<FileOutcome, String> {
    match op {
        FileOp::CreateFolder(p) => {
            let dir = fresh(p, home)?;
            std::fs::create_dir(&dir).map_err(|e| format!("Could not create the folder: {e}"))?;
            Ok(FileOutcome {
                summary: format!("Created folder {}.", dir.display()),
                inverse: Some(format!("trash | {}", dir.display())),
            })
        }
        FileOp::WriteFile(p, text) => {
            if text.len() > MAX_WRITE_BYTES {
                return Err("That text is too long to write in one step.".into());
            }
            let file = fresh(p, home)?;
            let ext = file
                .extension()
                .map(|e| e.to_string_lossy().to_ascii_lowercase())
                .unwrap_or_default();
            // Word and Excel files are made from the text; anything else is the text.
            let made = crate::office::from_text(&ext, text).transpose()?;
            let bytes = made.as_deref().unwrap_or(text.as_bytes());
            std::fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&file)
                .and_then(|mut f| std::io::Write::write_all(&mut f, bytes))
                .map_err(|e| format!("Could not write the file: {e}"))?;
            Ok(FileOutcome {
                summary: format!(
                    "Wrote {} ({} characters).",
                    file.display(),
                    text.chars().count()
                ),
                inverse: Some(format!("trash | {}", file.display())),
            })
        }
        FileOp::AppendFile(p, text) => {
            if text.len() > MAX_WRITE_BYTES {
                return Err("That text is too long to add in one step.".into());
            }
            let file = existing(p, home)?;
            let ext = file
                .extension()
                .map(|e| e.to_string_lossy().to_ascii_lowercase())
                .unwrap_or_default();
            if !file.is_file() || !TEXT_EXT.contains(&ext.as_str()) {
                return Err("Nexo only adds text to plain text files (.txt, .md, .csv, …).".into());
            }
            let mut f = std::fs::OpenOptions::new()
                .append(true)
                .open(&file)
                .map_err(|e| format!("Could not open the file: {e}"))?;
            std::io::Write::write_all(&mut f, format!("\n{text}").as_bytes())
                .map_err(|e| format!("Could not add to the file: {e}"))?;
            Ok(FileOutcome {
                summary: format!(
                    "Added {} characters to {}.",
                    text.chars().count(),
                    file.display()
                ),
                inverse: None,
            })
        }
        FileOp::Move(src, dst) | FileOp::Copy(src, dst) => {
            let from = existing(src, home)?;
            let dest_raw = expand(dst, home);
            let to = if dest_raw.is_dir() {
                let name = from.file_name().ok_or("That item has no name.")?;
                fresh(&dest_raw.join(name).to_string_lossy(), home)?
            } else {
                fresh(dst, home)?
            };
            if to.starts_with(&from) {
                return Err("A folder cannot be moved or copied into itself.".into());
            }
            if matches!(op, FileOp::Move(..)) {
                std::fs::rename(&from, &to).map_err(|e| format!("Could not move it: {e}"))?;
                Ok(FileOutcome {
                    summary: format!("Moved {} to {}.", from.display(), to.display()),
                    inverse: Some(format!("move | {} | {}", to.display(), from.display())),
                })
            } else {
                copy_recursive(&from, &to)?;
                Ok(FileOutcome {
                    summary: format!("Copied {} to {}.", from.display(), to.display()),
                    inverse: Some(format!("trash | {}", to.display())),
                })
            }
        }
        FileOp::Rename(src, name) => {
            if !valid_name(name) {
                return Err("Give a plain new name (no slashes, not starting with a dot).".into());
            }
            let from = existing(src, home)?;
            let parent = from.parent().ok_or("That item has no folder.")?;
            let to = fresh(&parent.join(name.trim()).to_string_lossy(), home)?;
            std::fs::rename(&from, &to).map_err(|e| format!("Could not rename it: {e}"))?;
            let inverse = from
                .file_name()
                .map(|old| format!("rename | {} | {}", to.display(), old.to_string_lossy()));
            Ok(FileOutcome {
                summary: format!("Renamed to {}.", to.display()),
                inverse,
            })
        }
        FileOp::Trash(p) => {
            let item = existing(p, home)?;
            move_to_trash(&item, home)?;
            Ok(FileOutcome {
                summary: format!(
                    "Moved {} to the Trash (you can restore it from there).",
                    item.display()
                ),
                inverse: None,
            })
        }
    }
}

/// Runs a parsed operation and describes what happened.
pub fn run(op: &FileOp, home: &Path) -> Result<String, String> {
    run_recorded(op, home).map(|o| o.summary)
}

fn copy_recursive(from: &Path, to: &Path) -> Result<(), String> {
    let meta = std::fs::symlink_metadata(from).map_err(|e| e.to_string())?;
    if meta.file_type().is_symlink() {
        return Err("Nexo does not copy shortcuts/symlinks.".into());
    }
    if meta.is_dir() {
        std::fs::create_dir(to).map_err(|e| format!("Could not copy the folder: {e}"))?;
        for entry in std::fs::read_dir(from).map_err(|e| e.to_string())? {
            let entry = entry.map_err(|e| e.to_string())?;
            copy_recursive(&entry.path(), &to.join(entry.file_name()))?;
        }
        Ok(())
    } else {
        std::fs::copy(from, to)
            .map(|_| ())
            .map_err(|e| format!("Could not copy the file: {e}"))
    }
}

/// Moves to the system Trash / Recycle Bin (never deletes permanently).
fn move_to_trash(item: &Path, home: &Path) -> Result<(), String> {
    #[cfg(target_os = "macos")]
    {
        // Finder keeps "Put Back"; the path is passed as an argument, not code.
        let ok = std::process::Command::new("osascript")
            .args([
                "-e",
                "on run argv",
                "-e",
                "tell application \"Finder\" to delete (POSIX file (item 1 of argv) as alias)",
                "-e",
                "end run",
            ])
            .arg(item)
            .output()
            .is_ok_and(|o| o.status.success());
        if ok {
            return Ok(());
        }
        let trash = home.join(".Trash");
        let name = item.file_name().ok_or("That item has no name.")?;
        let dest = unique_in(&trash, &name.to_string_lossy());
        std::fs::rename(item, &dest).map_err(|e| format!("Could not move it to the Trash: {e}"))
    }
    #[cfg(target_os = "windows")]
    {
        let _ = home;
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        let script = "Add-Type -AssemblyName Microsoft.VisualBasic; $p = $env:NEXO_TRASH_PATH; \
            if (Test-Path -LiteralPath $p -PathType Container) { [Microsoft.VisualBasic.FileIO.FileSystem]::DeleteDirectory($p, 'OnlyErrorDialogs', 'SendToRecycleBin') } \
            else { [Microsoft.VisualBasic.FileIO.FileSystem]::DeleteFile($p, 'OnlyErrorDialogs', 'SendToRecycleBin') }";
        let ok = std::process::Command::new("powershell")
            .args(["-NoProfile", "-NonInteractive", "-Command", script])
            .env("NEXO_TRASH_PATH", item)
            .creation_flags(CREATE_NO_WINDOW)
            .output()
            .is_ok_and(|o| o.status.success());
        if ok {
            Ok(())
        } else {
            Err("Windows could not move it to the Recycle Bin.".into())
        }
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    {
        let gio = std::process::Command::new("gio")
            .arg("trash")
            .arg(item)
            .output()
            .is_ok_and(|o| o.status.success());
        if gio {
            return Ok(());
        }
        freedesktop_trash(item, home)
    }
}

#[cfg(any(target_os = "macos", not(target_os = "windows")))]
fn unique_in(dir: &Path, name: &str) -> PathBuf {
    let first = dir.join(name);
    if !first.exists() {
        return first;
    }
    let (stem, ext) = match name.rsplit_once('.') {
        Some((s, e)) if !s.is_empty() => (s.to_string(), format!(".{e}")),
        _ => (name.to_string(), String::new()),
    };
    (2..)
        .map(|i| dir.join(format!("{stem} ({i}){ext}")))
        .find(|p| !p.exists())
        .unwrap_or(first)
}

/// XDG Trash spec: `~/.local/share/Trash/{files,info}` with a `.trashinfo` record.
#[cfg(not(any(target_os = "macos", target_os = "windows")))]
pub(crate) fn freedesktop_trash(item: &Path, home: &Path) -> Result<(), String> {
    let base = std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| home.join(".local/share"))
        .join("Trash");
    trash_into(&base, item)
}

#[cfg(not(any(target_os = "macos", target_os = "windows")))]
fn trash_into(base: &Path, item: &Path) -> Result<(), String> {
    let files = base.join("files");
    let info = base.join("info");
    std::fs::create_dir_all(&files).map_err(|e| e.to_string())?;
    std::fs::create_dir_all(&info).map_err(|e| e.to_string())?;
    let name = item
        .file_name()
        .ok_or("That item has no name.")?
        .to_string_lossy()
        .into_owned();
    let dest = unique_in(&files, &name);
    let dest_name = dest
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or(name);
    let record = format!(
        "[Trash Info]\nPath={}\nDeletionDate={}\n",
        crate::context::encode_uri_component(&item.to_string_lossy()).replace("%2F", "/"),
        chrono_like_now()
    );
    std::fs::write(info.join(format!("{dest_name}.trashinfo")), record)
        .map_err(|e| e.to_string())?;
    std::fs::rename(item, &dest).map_err(|e| format!("Could not move it to the Trash: {e}"))
}

/// Local time as `YYYY-MM-DDThh:mm:ss` without extra crates (UTC is acceptable for the spec).
#[cfg(not(any(target_os = "macos", target_os = "windows")))]
fn chrono_like_now() -> String {
    let secs = crate::now_secs();
    let days = secs / 86_400;
    let rem = secs % 86_400;
    // Civil-from-days (Howard Hinnant), valid for the Unix era.
    let z = days as i64 + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = if m <= 2 { y + 1 } else { y };
    format!(
        "{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}",
        rem / 3600,
        (rem % 3600) / 60,
        rem % 60
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_home() -> PathBuf {
        let n = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("nexo-fileops-{n}"));
        std::fs::create_dir_all(dir.join("Documents")).unwrap();
        std::fs::create_dir_all(dir.join("Downloads")).unwrap();
        std::fs::create_dir_all(dir.join(".ssh")).unwrap();
        std::fs::create_dir_all(dir.join("Library")).unwrap();
        dir
    }

    #[test]
    fn parses_operations() {
        assert_eq!(
            parse("Move | ~/Downloads/a.pdf | ~/Documents").unwrap(),
            FileOp::Move("~/Downloads/a.pdf".into(), "~/Documents".into())
        );
        assert_eq!(
            parse("create folder | ~/Documents/Invoices").unwrap(),
            FileOp::CreateFolder("~/Documents/Invoices".into())
        );
        assert_eq!(
            parse("delete | ~/Downloads/old.zip").unwrap(),
            FileOp::Trash("~/Downloads/old.zip".into())
        );
        assert!(parse("move | ~/a").is_err());
        assert!(parse("format | ~/a").is_err());
        assert!(parse("trash |").is_err());
    }

    #[test]
    fn writes_moves_renames_and_never_overwrites() {
        let home = temp_home();
        let say = |t: &str| run(&parse(t).unwrap(), &home);
        say("create_folder | ~/Documents/Invoices").unwrap();
        say("write_file | ~/Documents/notes.md | # Plan\nShip M90").unwrap();
        assert!(
            say("write_file | ~/Documents/notes.md | again").is_err(),
            "no overwrite"
        );
        say("append_file | ~/Documents/notes.md | - test it").unwrap();
        let text = std::fs::read_to_string(home.join("Documents/notes.md")).unwrap();
        assert!(text.starts_with("# Plan") && text.ends_with("- test it"));

        say("move | ~/Documents/notes.md | ~/Documents/Invoices").unwrap();
        assert!(home.join("Documents/Invoices/notes.md").is_file());
        say("copy | ~/Documents/Invoices | ~/Downloads/Backup").unwrap();
        assert!(home.join("Downloads/Backup/notes.md").is_file());
        say("rename | ~/Downloads/Backup | Backup 2026").unwrap();
        assert!(home.join("Downloads/Backup 2026/notes.md").is_file());
        assert!(say("move | ~/Documents/Invoices | ~/Documents/Invoices/inner").is_err());
        let _ = std::fs::remove_dir_all(&home);
    }

    #[test]
    fn refuses_hidden_system_and_outside_paths() {
        let home = temp_home();
        let say = |t: &str| run(&parse(t).unwrap(), &home);
        assert!(say("write_file | ~/.ssh/authorized_keys | ssh-rsa x").is_err());
        assert!(say("create_folder | ~/Library/Evil").is_err());
        assert!(say("write_file | /etc/nexo.txt | x").is_err());
        assert!(say("write_file | ~/Documents/../../escape.txt | x").is_err());
        assert!(say("rename | ~/Documents | ../Escaped").is_err());
        assert!(say("create_folder | ~/Documents/.hidden").is_err());
        assert!(say("append_file | ~/Documents | x").is_err());
        let _ = std::fs::remove_dir_all(&home);
    }

    #[test]
    fn run_recorded_handles_paths_containing_to() {
        // Windows puts "\\\\?\\" in front of real paths; people and undo see them without it.
        let home = crate::computer::plain_path(temp_home().canonicalize().unwrap());
        let review = home.join("Documents").join("to review");
        std::fs::create_dir_all(&review).unwrap();
        let src = home.join("Documents").join("note to self.md");
        let dst = review.join("note to self.md");
        let out = run_recorded(
            &parse("write_file | ~/Documents/note to self.md | hello").unwrap(),
            &home,
        )
        .unwrap();
        assert_eq!(out.inverse, Some(format!("trash | {}", src.display())));
        let moved = run_recorded(
            &parse("move | ~/Documents/note to self.md | ~/Documents/to review/note to self.md")
                .unwrap(),
            &home,
        )
        .unwrap();
        assert_eq!(
            moved.inverse,
            Some(format!("move | {} | {}", dst.display(), src.display()))
        );
        run(&parse(moved.inverse.as_deref().unwrap()).unwrap(), &home).unwrap();
        assert!(src.is_file() && !dst.exists());
        let _ = std::fs::remove_dir_all(&home);
    }

    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    #[test]
    fn freedesktop_trash_keeps_items_restorable() {
        let home = temp_home();
        let file = home.join("Downloads/old.zip");
        std::fs::write(&file, b"zip").unwrap();
        trash_into(&home.join("xdg/Trash"), &file).unwrap();
        assert!(!file.exists());
        assert!(home.join("xdg/Trash/files/old.zip").is_file());
        let info = std::fs::read_to_string(home.join("xdg/Trash/info/old.zip.trashinfo")).unwrap();
        assert!(info.contains("Path=") && info.contains("DeletionDate="));
        let _ = std::fs::remove_dir_all(&home);
    }
}
