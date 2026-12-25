//! Looking at the screen, when the user asks (Phase D, M25).
//!
//! The bundled helper `nexonic-see` (services/see) captures the window the
//! user was working in once, with ScreenCaptureKit, and reads its text with
//! Apple's Vision framework on the Mac. It runs only when Screen is granted in
//! the app's own permissions. The picture comes back only as a small preview
//! for the user; nothing is written to disk, and only the text the user
//! chooses to send reaches Core.

use std::io::Read;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use nexonic_permissions::{Actor, Capability, Decision};
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager, State};

use crate::AppState;

const TIMEOUT: Duration = Duration::from_secs(25);
const MAX_HELPER_OUTPUT: u64 = 8 * 1024 * 1024;

/// What the helper saw.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Seen {
    pub app: String,
    pub title: String,
    pub text: String,
    pub lines: usize,
    pub truncated: bool,
    /// JPEG data URL, for the user's eyes only.
    pub preview: String,
    /// M106: where the captured window is on screen and the picture's size, so a
    /// point in the picture can be clicked.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub frame: Option<Frame>,
}

/// Screen rectangle (points, top-left origin) of a captured window and the size of its picture.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Frame {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
    pub image_w: f64,
    pub image_h: f64,
}

/// The last look at the screen (its frame and picture), for clicking a point and
/// for showing the picture to a brain that can see.
static LAST: std::sync::Mutex<Option<(Frame, String)>> = std::sync::Mutex::new(None);

pub fn last_frame() -> Option<Frame> {
    LAST.lock().ok().and_then(|g| g.as_ref().map(|(f, _)| *f))
}

/// A point in the last picture → a screen point. `None` when outside the picture.
pub fn picture_to_screen(f: &Frame, px: f64, py: f64) -> Option<(f64, f64)> {
    if f.image_w < 1.0
        || f.image_h < 1.0
        || !(0.0..=f.image_w).contains(&px)
        || !(0.0..=f.image_h).contains(&py)
    {
        return None;
    }
    Some((f.x + px * f.w / f.image_w, f.y + py * f.h / f.image_h))
}

/// The picture from the last look, for a brain that can see (M106).
#[tauri::command]
pub fn see_last_picture() -> Option<String> {
    LAST.lock()
        .ok()
        .and_then(|g| g.as_ref().map(|(_, p)| p.clone()))
        .filter(|p| !p.is_empty())
}

fn remember(seen: &Seen) {
    if let (Some(f), Ok(mut g)) = (seen.frame, LAST.lock()) {
        *g = Some((f, seen.preview.clone()));
    }
}

#[cfg(any(test, target_os = "macos", target_os = "windows"))]
#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "camelCase")]
enum Line {
    Seen(Seen),
    Error { message: String },
}

/// Reads the helper's output: what it saw, or its error in words for the user.
#[cfg(any(test, target_os = "macos", target_os = "windows"))]
pub fn parse_output(output: &str) -> Result<Seen, String> {
    for line in output.lines() {
        match serde_json::from_str::<Line>(line.trim()) {
            Ok(Line::Seen(s)) => {
                if !s.preview.is_empty() && !s.preview.starts_with("data:image/jpeg;base64,") {
                    return Err("The screen helper returned an unexpected picture.".into());
                }
                return Ok(s);
            }
            Ok(Line::Error { message }) => return Err(message),
            Err(_) => continue,
        }
    }
    Err("The screen helper did not answer.".into())
}

pub(crate) fn helper_path(app: &AppHandle) -> Option<PathBuf> {
    if let Ok(p) = std::env::var("NEXONIC_SEE_HELPER") {
        let p = PathBuf::from(p);
        if p.is_file() {
            return Some(p);
        }
    }
    let p = app.path().resource_dir().ok()?.join("helpers/nexonic-see");
    p.is_file().then_some(p)
}

/// The user's own switch for `cap` in Awareness & System; `what` names it.
pub(crate) fn allowed(state: &AppState, cap: Capability, what: &str) -> Result<(), String> {
    let mut p = state.permissions.lock().map_err(|e| e.to_string())?;
    match p.check(&Actor::User, cap, None) {
        Decision::Allowed => Ok(()),
        Decision::Denied(_) if p.is_stopped() => {
            Err("Emergency stop is on. Resume in Awareness & System first.".into())
        }
        Decision::Denied(_) => Err(format!("{what} is off. Turn it on in Awareness & System.")),
    }
}

/// Runs the helper with `args`; its output is read on a thread (a preview
/// is larger than a pipe buffer) and it is stopped after `TIMEOUT`.
pub(crate) fn run_helper(helper: PathBuf, args: Vec<String>) -> Result<String, String> {
    let mut child = Command::new(helper)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| format!("The helper could not start: {e}"))?;
    let mut stdout = child.stdout.take().ok_or("no helper output")?;
    let reader = std::thread::spawn(move || {
        let mut buf = Vec::new();
        let _ = stdout
            .by_ref()
            .take(MAX_HELPER_OUTPUT)
            .read_to_end(&mut buf);
        String::from_utf8_lossy(&buf).into_owned()
    });
    let started = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(_)) => break,
            Ok(None) if started.elapsed() > TIMEOUT => {
                let _ = child.kill();
                let _ = child.wait();
                return Err("The helper took too long.".into());
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(50)),
            Err(e) => return Err(e.to_string()),
        }
    }
    reader
        .join()
        .map_err(|_| "The helper output could not be read.".to_string())
}

#[cfg(target_os = "linux")]
fn encode_base64(bytes: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = *chunk.get(1).unwrap_or(&0) as u32;
        let b2 = *chunk.get(2).unwrap_or(&0) as u32;
        let triple = (b0 << 16) | (b1 << 8) | b2;
        out.push(TABLE[((triple >> 18) & 0x3f) as usize] as char);
        out.push(TABLE[((triple >> 12) & 0x3f) as usize] as char);
        out.push(if chunk.len() > 1 {
            TABLE[((triple >> 6) & 0x3f) as usize] as char
        } else {
            '='
        });
        out.push(if chunk.len() > 2 {
            TABLE[(triple & 0x3f) as usize] as char
        } else {
            '='
        });
    }
    out
}

#[cfg(target_os = "windows")]
fn capture_windows_screen_blocking() -> Result<Seen, String> {
    // M97: read the app the user was working in (frontmost window that is not
    // Nexonic AI or the Nexo orb), and capture only that window.
    let ps = r#"
Add-Type -AssemblyName System.Windows.Forms,System.Drawing
$r = $win.Current.BoundingRectangle
$bounds = New-Object System.Drawing.Rectangle([int]$r.X, [int]$r.Y, [int][Math]::Max(1, $r.Width), [int][Math]::Max(1, $r.Height))
$bmp = New-Object System.Drawing.Bitmap($bounds.Width, $bounds.Height)
$g = [System.Drawing.Graphics]::FromImage($bmp)
$g.CopyFromScreen($bounds.Location, [System.Drawing.Point]::Empty, $bounds.Size)
$ms = New-Object System.IO.MemoryStream
$bmp.Save($ms, [System.Drawing.Imaging.ImageFormat]::Jpeg)
$bytes = $ms.ToArray()
$b64 = [Convert]::ToBase64String($bytes)
$title = [string]$win.Current.Name
$proc = try { (Get-Process -Id $win.Current.ProcessId).ProcessName } catch { "Windows" }
$text = ""
try {
  Add-Type -AssemblyName System.Runtime.WindowsRuntime
  [Windows.Media.Ocr.OcrEngine,Windows.Foundation,ContentType=WindowsRuntime] | Out-Null
  [Windows.Graphics.Imaging.BitmapDecoder,Windows.Graphics,ContentType=WindowsRuntime] | Out-Null
  [Windows.Graphics.Imaging.SoftwareBitmap,Windows.Graphics,ContentType=WindowsRuntime] | Out-Null
  # Windows PowerShell cannot await: turn each operation into a .NET task by its result type.
  $asTask = ([System.WindowsRuntimeSystemExtensions].GetMethods() | Where-Object {
    $_.Name -eq 'AsTask' -and $_.GetParameters().Count -eq 1 -and $_.GetParameters()[0].ParameterType.Name -eq 'IAsyncOperation`1'
  })[0]
  function Await($op, $type) { $t = $asTask.MakeGenericMethod($type).Invoke($null, @($op)); $t.Wait(20000) | Out-Null; $t.Result }
  $ocr = [Windows.Media.Ocr.OcrEngine]::TryCreateFromUserProfileLanguages()
  if ($ocr) {
    $ms.Position = 0
    $ras = [System.IO.WindowsRuntimeStreamExtensions]::AsRandomAccessStream($ms)
    $dec = Await ([Windows.Graphics.Imaging.BitmapDecoder]::CreateAsync($ras)) ([Windows.Graphics.Imaging.BitmapDecoder])
    $sbmp = Await ($dec.GetSoftwareBitmapAsync()) ([Windows.Graphics.Imaging.SoftwareBitmap])
    $res = Await ($ocr.RecognizeAsync($sbmp)) ([Windows.Media.Ocr.OcrResult])
    $text = ($res.Lines | ForEach-Object { $_.Text }) -join "`n"
  }
} catch {}
$lines = if ([string]::IsNullOrEmpty($text)) { 0 } else { ($text -split "`n").Count }
$frame = @{ x = $bounds.X; y = $bounds.Y; w = $bounds.Width; h = $bounds.Height; imageW = $bounds.Width; imageH = $bounds.Height }
$obj = @{ type = "seen"; app = $proc; title = $title; text = $text; lines = $lines; truncated = $false; preview = "data:image/jpeg;base64,$b64"; frame = $frame }
$obj | ConvertTo-Json -Compress
"#;
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let full = format!("{}{ps}", crate::computer::WIN_TARGET_PRELUDE);
    let out = Command::new("powershell")
        .args(["-NoProfile", "-NonInteractive", "-Command", &full])
        .env("NEXO_PID", std::process::id().to_string())
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .map_err(|e| format!("Windows screen OCR helper failed: {e}"))?;
    if !out.status.success() {
        return Err("Windows screen capture failed.".into());
    }
    parse_output(&String::from_utf8_lossy(&out.stdout))
}

#[cfg(target_os = "linux")]
fn capture_linux_screen_blocking() -> Result<Seen, String> {
    let grim_out = Command::new("grim").args(["-t", "jpeg", "-"]).output().ok();
    let jpeg = match grim_out {
        Some(o) if o.status.success() && !o.stdout.is_empty() => o,
        _ => Command::new("import")
            .args(["-window", "root", "jpg:-"])
            .output()
            .map_err(|_| {
                "Install `grim` (Wayland) or ImageMagick `import` + `tesseract-ocr` on Linux to read your screen.".to_string()
            })?,
    };
    if !jpeg.status.success() || jpeg.stdout.is_empty() {
        return Err("Linux screen capture could not capture the active display.".into());
    }
    let title = Command::new("xdotool")
        .args(["getactivewindow", "getwindowname"])
        .output()
        .ok()
        .filter(|o| o.status.success())
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
        .unwrap_or_default();
    let mut text = String::new();
    if let Ok(mut child) = Command::new("tesseract")
        .args(["stdin", "stdout", "--psm", "3"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
    {
        use std::io::Write;
        if let Some(mut sin) = child.stdin.take() {
            let _ = sin.write_all(&jpeg.stdout);
        }
        if let Ok(ocr_out) = child.wait_with_output() {
            text = String::from_utf8_lossy(&ocr_out.stdout).trim().to_string();
        }
    }
    let lines = if text.is_empty() {
        0
    } else {
        text.lines().count()
    };
    let preview = if jpeg.stdout.len() <= 2_000_000 {
        format!("data:image/jpeg;base64,{}", encode_base64(&jpeg.stdout))
    } else {
        String::new()
    };
    Ok(Seen {
        app: "Linux Desktop".into(),
        title,
        text,
        lines,
        truncated: false,
        preview,
        frame: None,
    })
}

/// Captures the window the user was working in once and reads its text.
#[tauri::command]
pub async fn see_screen(app: AppHandle, state: State<'_, AppState>) -> Result<Seen, String> {
    let seen = capture(app.clone(), state).await?;
    remember(&seen);
    // M109: Perception, fed into the core.
    let what = if seen.title.trim().is_empty() {
        seen.app.clone()
    } else {
        format!("{} — {}", seen.app, seen.title)
    };
    crate::cognition::pulse_later(&app, "Perception", format!("Looked at {what}"), true);
    Ok(seen)
}

async fn capture(app: AppHandle, state: State<'_, AppState>) -> Result<Seen, String> {
    allowed(&state, Capability::Screen, "Screen")?;
    #[cfg(target_os = "windows")]
    {
        let _ = app;
        tauri::async_runtime::spawn_blocking(capture_windows_screen_blocking)
            .await
            .map_err(|e| e.to_string())?
    }
    #[cfg(target_os = "linux")]
    {
        let _ = app;
        tauri::async_runtime::spawn_blocking(capture_linux_screen_blocking)
            .await
            .map_err(|e| e.to_string())?
    }
    #[cfg(target_os = "macos")]
    {
        let helper = helper_path(&app).ok_or(
            "Looking at the screen is not included in this build (development build). Release builds ship it inside the app.",
        )?;
        let args = vec!["look".to_string(), std::process::id().to_string()];
        let out = tauri::async_runtime::spawn_blocking(move || run_helper(helper, args))
            .await
            .map_err(|e| e.to_string())??;
        parse_output(&out)
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
    {
        let _ = app;
        Err("Screen OCR is supported on macOS, Windows, and Linux desktops.".into())
    }
}

#[cfg(test)]
mod tests {

    #[test]
    fn maps_picture_points_to_the_screen() {
        let f = Frame {
            x: 100.0,
            y: 50.0,
            w: 1200.0,
            h: 800.0,
            image_w: 960.0,
            image_h: 640.0,
        };
        assert_eq!(picture_to_screen(&f, 480.0, 320.0), Some((700.0, 450.0)));
        assert_eq!(picture_to_screen(&f, 0.0, 0.0), Some((100.0, 50.0)));
        assert_eq!(picture_to_screen(&f, 961.0, 10.0), None);
        let seen: Seen = serde_json::from_str(r#"{"app":"Mail","title":"","text":"","lines":0,"truncated":false,"preview":"","frame":{"x":1,"y":2,"w":3,"h":4,"imageW":5,"imageH":6}}"#).unwrap();
        assert_eq!(seen.frame.unwrap().image_h, 6.0);
    }

    use super::*;

    #[test]
    fn reads_what_the_helper_saw() {
        let out = r#"{"type":"seen","app":"Safari","title":"Docs","text":"Hello\nWorld","lines":2,"truncated":false,"preview":"data:image/jpeg;base64,AAAA"}"#;
        let s = parse_output(out).unwrap();
        assert_eq!(s.app, "Safari");
        assert_eq!(s.text, "Hello\nWorld");
        assert_eq!(s.lines, 2);
    }

    #[test]
    fn helper_errors_reach_the_user() {
        let out = r#"{"type":"error","message":"Allow Nexonic AI in System Settings","code":"screenDenied"}"#;
        assert_eq!(
            parse_output(out).unwrap_err(),
            "Allow Nexonic AI in System Settings"
        );
        assert!(parse_output("").is_err());
    }

    #[test]
    fn only_jpeg_previews_are_accepted() {
        let out = r#"{"type":"seen","app":"A","title":"","text":"","lines":0,"truncated":false,"preview":"javascript:alert(1)"}"#;
        assert!(parse_output(out).is_err());
    }
}
