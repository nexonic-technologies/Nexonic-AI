//! M90: read or write the clipboard with the system's own tools (no extra crates).
//! macOS `pbpaste`/`pbcopy`, Windows PowerShell `Get-/Set-Clipboard`,
//! Linux `wl-paste`/`wl-copy` (Wayland) or `xclip` (X11).

use std::io::Write;
use std::process::{Command, Stdio};

/// Most text Nexo reads from or puts on the clipboard.
pub const MAX_CLIP_CHARS: usize = 20_000;

/// The clipboard tool, told to use UTF-8 (macOS would drop Urdu and accents without it)
/// and without a console window flashing up on Windows.
fn tool(cmd: &str, args: &[&str]) -> Command {
    let mut c = Command::new(cmd);
    c.args(args);
    #[cfg(target_os = "macos")]
    c.env("LC_CTYPE", "UTF-8");
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        c.creation_flags(CREATE_NO_WINDOW);
    }
    c
}

fn run_out(cmd: &str, args: &[&str]) -> Option<String> {
    let out = tool(cmd, args).stdin(Stdio::null()).output().ok()?;
    out.status
        .success()
        .then(|| String::from_utf8_lossy(&out.stdout).into_owned())
}

fn run_in(cmd: &str, args: &[&str], text: &str) -> bool {
    let Ok(mut child) = tool(cmd, args)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
    else {
        return false;
    };
    let wrote = child
        .stdin
        .take()
        .is_some_and(|mut s| s.write_all(text.as_bytes()).is_ok());
    wrote && child.wait().is_ok_and(|st| st.success())
}

pub fn read() -> Result<String, String> {
    #[cfg(target_os = "macos")]
    let got = run_out("pbpaste", &[]);
    #[cfg(target_os = "windows")]
    let got = run_out(
        "powershell",
        &[
            "-NoProfile",
            "-NonInteractive",
            "-Command",
            "[Console]::OutputEncoding = [Text.UTF8Encoding]::new($false); [Console]::Out.Write([string](Get-Clipboard -Raw))",
        ],
    );
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    let got = run_out("wl-paste", &["--no-newline"])
        .or_else(|| run_out("xclip", &["-selection", "clipboard", "-o"]));
    let text = got.ok_or("Could not read the clipboard on this computer.")?;
    Ok(text.chars().take(MAX_CLIP_CHARS).collect())
}

pub fn write(text: &str) -> Result<(), String> {
    let text: String = text.chars().take(MAX_CLIP_CHARS).collect();
    #[cfg(target_os = "macos")]
    let ok = run_in("pbcopy", &[], &text);
    #[cfg(target_os = "windows")]
    let ok = run_in(
        "powershell",
        &[
            "-NoProfile",
            "-NonInteractive",
            "-Command",
            "$in = [IO.StreamReader]::new([Console]::OpenStandardInput(), [Text.UTF8Encoding]::new($false)); Set-Clipboard -Value $in.ReadToEnd()",
        ],
        &text,
    );
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    let ok = run_in("wl-copy", &[], &text) || run_in("xclip", &["-selection", "clipboard"], &text);
    if ok {
        Ok(())
    } else {
        Err("Could not write to the clipboard on this computer.".into())
    }
}

/// `read` or `write | text`.
pub fn parse(target: &str) -> Result<Option<String>, String> {
    let (op, rest) = target
        .split_once('|')
        .map(|(a, b)| (a.trim(), Some(b.trim())))
        .unwrap_or((target.trim(), None));
    match op.to_ascii_lowercase().as_str() {
        "read" | "get" | "paste" | "" => Ok(None),
        "write" | "set" | "copy" => match rest {
            Some(t) if !t.is_empty() => Ok(Some(crate::tools::line_breaks(t))),
            _ => Err("Add the text to copy after `write |`.".into()),
        },
        _ => Err("Use `clipboard read` or `clipboard write | text`.".into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_clipboard_targets() {
        assert_eq!(parse("read").unwrap(), None);
        assert_eq!(parse("").unwrap(), None);
        assert_eq!(
            parse("write | Hello Ali").unwrap(),
            Some("Hello Ali".into())
        );
        assert!(parse("write |").is_err());
        assert!(parse("wipe").is_err());
    }
}
