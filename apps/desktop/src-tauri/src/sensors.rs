//! Perception & Motion Sensors (Phase M): Camera detection, optical/device
//! motion detection, and structured Accessibility / UI Automation screen reading.
//!
//! All capabilities are strictly opt-in, halt immediately on Emergency Stop,
//! store zero camera frames on disk, and record only lightweight metadata/events
//! inside the encrypted SQLite vault.

#[cfg(target_os = "windows")]
use std::process::Command;

use nexonic_memory_engine::persist::PersistentMemory;
use nexonic_permissions::{Actor, Capability, Decision};
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, State};

use crate::see::{allowed, helper_path, run_helper};
use crate::triggers::record_timeline_in_mem;
use crate::{now_secs, AppState};

pub const SENSORS_PREFS_KEY: &str = "sensors.prefs";
pub const SENSORS_EVENTS_KEY: &str = "sensors.events";
const MAX_MOTION_EVENTS: usize = 32;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct SensorPrefs {
    #[serde(default)]
    pub camera_motion_enabled: bool,
    #[serde(default = "default_sensitivity")]
    pub motion_sensitivity: String,
    #[serde(default = "default_cooldown")]
    pub motion_cooldown_secs: u64,
    #[serde(default)]
    pub device_motion_enabled: bool,
    #[serde(default)]
    pub screen_auto_read_enabled: bool,
    #[serde(default = "yes")]
    pub vision_detect_enabled: bool,
}

fn yes() -> bool {
    true
}

fn default_sensitivity() -> String {
    "medium".into()
}

fn default_cooldown() -> u64 {
    10
}

impl Default for SensorPrefs {
    fn default() -> Self {
        Self {
            camera_motion_enabled: false,
            motion_sensitivity: default_sensitivity(),
            motion_cooldown_secs: default_cooldown(),
            device_motion_enabled: false,
            screen_auto_read_enabled: false,
            vision_detect_enabled: true,
        }
    }
}

pub fn sanitize_sensor_prefs(mut p: SensorPrefs) -> SensorPrefs {
    p.motion_sensitivity = match p.motion_sensitivity.trim().to_ascii_lowercase().as_str() {
        "low" | "medium" | "high" => p.motion_sensitivity.trim().to_ascii_lowercase(),
        _ => default_sensitivity(),
    };
    p.motion_cooldown_secs = p.motion_cooldown_secs.clamp(2, 300);
    p
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct MotionEvent {
    pub id: String,
    pub at: u64,
    /// `"camera"` | `"device"` | `"screen"`
    pub source: String,
    pub level: f32,
    pub zone: String,
    pub summary: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct CameraDevice {
    pub id: String,
    pub name: String,
    pub position: String,
    pub connected: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct CameraInventory {
    pub authorized: bool,
    pub status: String,
    pub platform_support: String,
    pub devices: Vec<CameraDevice>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct BarcodeHit {
    pub symbology: String,
    pub payload: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct HeadPose {
    pub yaw: i32,
    pub pitch: i32,
    pub roll: i32,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct HandDetection {
    pub side: String,
    pub gesture: String,
    pub fingers: u8,
    pub x: f32,
    pub y: f32,
    pub confidence: u8,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct CameraDetection {
    pub text: String,
    pub lines: usize,
    pub truncated: bool,
    pub faces: usize,
    pub humans: usize,
    #[serde(default)]
    pub expression: String,
    #[serde(default)]
    pub eyes: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub head_pose: Option<HeadPose>,
    #[serde(default)]
    pub hands: Vec<HandDetection>,
    pub barcodes: Vec<BarcodeHit>,
    pub luma: u8,
    pub preview: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ScreenUiElement {
    pub role: String,
    pub label: String,
    pub value: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ScreenUiSnapshot {
    pub app: String,
    pub title: String,
    pub element_count: usize,
    pub elements: Vec<ScreenUiElement>,
    pub summary: String,
    pub truncated: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SensorState {
    pub prefs: SensorPrefs,
    pub events: Vec<MotionEvent>,
    pub camera_granted: bool,
    pub screen_granted: bool,
    pub stopped: bool,
}

#[cfg(any(test, target_os = "macos"))]
#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "camelCase")]
enum HelperSensorLine {
    Cameras {
        authorized: bool,
        status: String,
        devices: Vec<CameraDevice>,
    },
    CameraDetect(CameraDetection),
    ScreenUi(ScreenUiSnapshot),
    Error {
        message: String,
    },
}

#[cfg(any(test, target_os = "macos"))]
pub fn parse_camera_inventory(output: &str) -> Result<CameraInventory, String> {
    for line in output.lines() {
        match serde_json::from_str::<HelperSensorLine>(line.trim()) {
            Ok(HelperSensorLine::Cameras {
                authorized,
                status,
                devices,
            }) => {
                return Ok(CameraInventory {
                    authorized,
                    status,
                    platform_support: "Apple AVFoundation + Vision".into(),
                    devices,
                });
            }
            Ok(HelperSensorLine::Error { message }) => return Err(message),
            _ => continue,
        }
    }
    Err("The camera helper did not answer.".into())
}

#[cfg(any(test, target_os = "macos"))]
pub fn parse_camera_detection(output: &str) -> Result<CameraDetection, String> {
    for line in output.lines() {
        match serde_json::from_str::<HelperSensorLine>(line.trim()) {
            Ok(HelperSensorLine::CameraDetect(det)) => {
                if !det.preview.is_empty() && !det.preview.starts_with("data:image/jpeg;base64,") {
                    return Err("The camera helper returned an unexpected picture.".into());
                }
                return Ok(det);
            }
            Ok(HelperSensorLine::Error { message }) => return Err(message),
            _ => continue,
        }
    }
    Err("The camera detector did not answer.".into())
}

#[cfg(any(test, target_os = "macos", target_os = "windows"))]
pub fn parse_screen_ui(output: &str) -> Result<ScreenUiSnapshot, String> {
    #[cfg(target_os = "windows")]
    {
        #[derive(Deserialize)]
        #[serde(tag = "type", rename_all = "camelCase")]
        enum WinLine {
            ScreenUi(ScreenUiSnapshot),
            Error { message: String },
        }
        for line in output.lines() {
            match serde_json::from_str::<WinLine>(line.trim()) {
                Ok(WinLine::ScreenUi(s)) => return Ok(s),
                Ok(WinLine::Error { message }) => return Err(message),
                Err(_) => continue,
            }
        }
    }
    #[cfg(not(target_os = "windows"))]
    {
        for line in output.lines() {
            match serde_json::from_str::<HelperSensorLine>(line.trim()) {
                Ok(HelperSensorLine::ScreenUi(s)) => return Ok(s),
                Ok(HelperSensorLine::Error { message }) => return Err(message),
                _ => continue,
            }
        }
    }
    Err("The UI tree helper did not answer.".into())
}

pub fn load_sensor_prefs(mem: &PersistentMemory) -> SensorPrefs {
    mem.get_value(SENSORS_PREFS_KEY)
        .ok()
        .flatten()
        .and_then(|s| serde_json::from_str::<SensorPrefs>(&s).ok())
        .map(sanitize_sensor_prefs)
        .unwrap_or_default()
}

pub fn save_sensor_prefs(mem: &mut PersistentMemory, prefs: &SensorPrefs) -> Result<(), String> {
    let json = serde_json::to_string(prefs).map_err(|e| e.to_string())?;
    mem.put(SENSORS_PREFS_KEY, &json).map_err(|e| e.to_string())
}

pub fn load_motion_events(mem: &PersistentMemory) -> Vec<MotionEvent> {
    mem.get_value(SENSORS_EVENTS_KEY)
        .ok()
        .flatten()
        .and_then(|s| serde_json::from_str::<Vec<MotionEvent>>(&s).ok())
        .unwrap_or_default()
}

pub fn save_motion_events(mem: &mut PersistentMemory, list: &[MotionEvent]) -> Result<(), String> {
    let json = serde_json::to_string(list).map_err(|e| e.to_string())?;
    mem.put(SENSORS_EVENTS_KEY, &json)
        .map_err(|e| e.to_string())
}

pub fn build_sensor_state(state: &AppState) -> SensorState {
    let (camera_granted, screen_granted, stopped) = state
        .permissions
        .lock()
        .map(|mut p| {
            let st = p.is_stopped();
            let cam = p.check(&Actor::User, Capability::Camera, None) == Decision::Allowed;
            let scr = p.check(&Actor::User, Capability::Screen, None) == Decision::Allowed;
            (cam, scr, st)
        })
        .unwrap_or((false, false, false));
    let (prefs, events) = state
        .memory
        .lock()
        .map(|m| (load_sensor_prefs(&m), load_motion_events(&m)))
        .unwrap_or_default();
    SensorState {
        prefs,
        events,
        camera_granted,
        screen_granted,
        stopped,
    }
}

#[tauri::command]
pub fn sensors_state(state: State<'_, AppState>) -> SensorState {
    build_sensor_state(&state)
}

#[tauri::command]
pub fn sensors_prefs_set(
    app: AppHandle,
    state: State<'_, AppState>,
    prefs: SensorPrefs,
) -> Result<SensorState, String> {
    let clean = sanitize_sensor_prefs(prefs);
    if clean.camera_motion_enabled {
        allowed(&state, Capability::Camera, "Camera")?;
    }
    if clean.screen_auto_read_enabled {
        allowed(&state, Capability::Screen, "Screen")?;
    }
    {
        let mut mem = state.memory.lock().map_err(|e| e.to_string())?;
        save_sensor_prefs(&mut mem, &clean)?;
    }
    let snap = build_sensor_state(&state);
    let _ = app.emit("sensors-changed", &snap);
    Ok(snap)
}

#[tauri::command]
pub fn sensors_record_motion(
    app: AppHandle,
    state: State<'_, AppState>,
    source: String,
    level: f32,
    zone: String,
    summary: String,
) -> Result<SensorState, String> {
    let clean_source = match source.trim().to_ascii_lowercase().as_str() {
        "camera" => {
            allowed(&state, Capability::Camera, "Camera")?;
            "camera"
        }
        "camera_move" => {
            allowed(&state, Capability::Camera, "Camera")?;
            "camera_move"
        }
        "hand" => {
            allowed(&state, Capability::Camera, "Camera")?;
            "hand"
        }
        "expression" => {
            allowed(&state, Capability::Camera, "Camera")?;
            "expression"
        }
        "device" => "device",
        "screen" => {
            allowed(&state, Capability::Screen, "Screen")?;
            "screen"
        }
        _ => return Err("Unsupported motion source.".into()),
    };
    {
        let perms = state.permissions.lock().map_err(|e| e.to_string())?;
        if perms.is_stopped() {
            return Err("Emergency stop is on. Motion triggers are halted.".into());
        }
    }
    let clean_level = if level.is_finite() {
        level.clamp(0.0, 100.0)
    } else {
        0.0
    };
    let clean_zone: String = zone.trim().chars().take(48).collect();
    let clean_summary: String = summary.trim().chars().take(180).collect();
    if clean_summary.is_empty() {
        return Err("Motion event summary cannot be empty.".into());
    }

    let now = now_secs();
    let mut logged_timeline = false;
    {
        let mut mem = state.memory.lock().map_err(|e| e.to_string())?;
        let prefs = load_sensor_prefs(&mem);
        let mut events = load_motion_events(&mem);
        let cooldown = prefs.motion_cooldown_secs.max(2);
        let in_cooldown = events
            .last()
            .is_some_and(|e| e.source == clean_source && now.saturating_sub(e.at) < cooldown);
        let ev = MotionEvent {
            id: format!("mot-{now}-{}", events.len() + 1),
            at: now,
            source: clean_source.to_string(),
            level: clean_level,
            zone: if clean_zone.is_empty() {
                "center".into()
            } else {
                clean_zone.clone()
            },
            summary: clean_summary.clone(),
        };
        events.push(ev);
        if events.len() > MAX_MOTION_EVENTS {
            let drop_n = events.len() - MAX_MOTION_EVENTS;
            events.drain(..drop_n);
        }
        save_motion_events(&mut mem, &events)?;
        if !in_cooldown {
            let _ = record_timeline_in_mem(
                &mut mem,
                "sensor",
                &format!("{} motion detected ({:.0}%)", clean_source, clean_level),
                &clean_summary,
                "done",
                Some(format!("zone={clean_zone}")),
            );
            logged_timeline = true;
        }
    }
    let snap = build_sensor_state(&state);
    let _ = app.emit("sensors-changed", &snap);
    if logged_timeline {
        let _ = app.emit("triggers-changed", crate::triggers::state_snapshot(&state));
    }
    Ok(snap)
}

#[tauri::command]
pub fn sensors_clear_events(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<SensorState, String> {
    {
        let mut mem = state.memory.lock().map_err(|e| e.to_string())?;
        save_motion_events(&mut mem, &[])?;
    }
    let snap = build_sensor_state(&state);
    let _ = app.emit("sensors-changed", &snap);
    Ok(snap)
}

#[cfg(target_os = "windows")]
fn enumerate_windows_cameras() -> CameraInventory {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let script = "Get-CimInstance Win32_PnPEntity | Where-Object { $_.PNPClass -in @('Camera','Image') } | Select-Object DeviceID,Name,Status | ConvertTo-Json -Compress";
    let mut devices = Vec::new();
    if let Ok(out) = Command::new("powershell")
        .args(["-NoProfile", "-NonInteractive", "-Command", script])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
    {
        if out.status.success() {
            let raw = String::from_utf8_lossy(&out.stdout);
            if let Ok(val) = serde_json::from_str::<serde_json::Value>(raw.trim()) {
                let items = match val {
                    serde_json::Value::Array(arr) => arr,
                    obj @ serde_json::Value::Object(_) => vec![obj],
                    _ => Vec::new(),
                };
                for item in items {
                    let name = item
                        .get("Name")
                        .and_then(|v| v.as_str())
                        .unwrap_or("Camera")
                        .to_string();
                    let id = item
                        .get("DeviceID")
                        .and_then(|v| v.as_str())
                        .unwrap_or(&name)
                        .to_string();
                    let connected = item
                        .get("Status")
                        .and_then(|v| v.as_str())
                        .is_none_or(|s| s.eq_ignore_ascii_case("OK"));
                    devices.push(CameraDevice {
                        id,
                        name,
                        position: "external".into(),
                        connected,
                    });
                }
            }
        }
    }
    CameraInventory {
        authorized: true,
        status: "system".into(),
        platform_support: "Windows MediaFoundation / WebView".into(),
        devices,
    }
}

#[cfg(target_os = "linux")]
fn enumerate_linux_cameras() -> CameraInventory {
    let mut devices = Vec::new();
    if let Ok(rd) = std::fs::read_dir("/sys/class/video4linux") {
        for entry in rd.flatten() {
            let dev_name = entry.file_name().to_string_lossy().into_owned();
            let label = std::fs::read_to_string(entry.path().join("name"))
                .map(|s| s.trim().to_string())
                .unwrap_or_else(|_| dev_name.clone());
            devices.push(CameraDevice {
                id: format!("/dev/{dev_name}"),
                name: label,
                position: "external".into(),
                connected: true,
            });
        }
    }
    devices.sort_by(|a, b| a.id.cmp(&b.id));
    CameraInventory {
        authorized: true,
        status: "system".into(),
        platform_support: "Linux V4L2 / WebView".into(),
        devices,
    }
}

#[tauri::command]
pub async fn camera_devices_list(app: AppHandle) -> Result<CameraInventory, String> {
    #[cfg(target_os = "macos")]
    {
        if let Some(h) = helper_path(&app) {
            if let Ok(out) =
                tauri::async_runtime::spawn_blocking(move || run_helper(h, vec!["cameras".into()]))
                    .await
                    .map_err(|e| e.to_string())?
            {
                if let Ok(inv) = parse_camera_inventory(&out) {
                    return Ok(inv);
                }
            }
        }
        Ok(CameraInventory {
            authorized: false,
            status: "webview".into(),
            platform_support: "macOS WebView / AVFoundation".into(),
            devices: Vec::new(),
        })
    }
    #[cfg(target_os = "windows")]
    {
        let _ = app;
        tauri::async_runtime::spawn_blocking(enumerate_windows_cameras)
            .await
            .map_err(|e| e.to_string())
    }
    #[cfg(target_os = "linux")]
    {
        let _ = app;
        tauri::async_runtime::spawn_blocking(enumerate_linux_cameras)
            .await
            .map_err(|e| e.to_string())
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
    {
        let _ = app;
        Ok(CameraInventory {
            authorized: false,
            status: "webview".into(),
            platform_support: "Mobile WebView Camera".into(),
            devices: Vec::new(),
        })
    }
}

/// Runs native Vision + OCR camera detection (faces, humans, barcodes/QR, text, brightness).
#[tauri::command]
pub async fn camera_detect(
    app: AppHandle,
    state: State<'_, AppState>,
    device_id: Option<String>,
) -> Result<CameraDetection, String> {
    allowed(&state, Capability::Camera, "Camera")?;
    #[cfg(target_os = "macos")]
    {
        let helper = helper_path(&app).ok_or(
            "Native Vision camera detection uses the WebView detector in dev mode; release builds include `nexonic-see`.",
        )?;
        let mut args = vec!["camera_detect".to_string()];
        if let Some(id) = device_id
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
        {
            args.push(id);
        }
        let out = tauri::async_runtime::spawn_blocking(move || run_helper(helper, args))
            .await
            .map_err(|e| e.to_string())??;
        parse_camera_detection(&out)
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = (app, device_id);
        Err(
            "Native Vision helper is macOS-only; use the built-in WebView live camera detector."
                .into(),
        )
    }
}

#[cfg(target_os = "windows")]
fn read_windows_screen_ui_blocking() -> Result<ScreenUiSnapshot, String> {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let ps = r#"
Add-Type -AssemblyName UIAutomationClient,UIAutomationTypes
$root = [System.Windows.Automation.AutomationElement]::FocusedElement
$win = $root
while ($win -ne $null) {
  if ($win.Current.ControlType -eq [System.Windows.Automation.ControlType]::Window) { break }
  $win = [System.Windows.Automation.TreeWalker]::ControlViewWalker.GetParent($win)
}
if ($win -eq $null) {
  @{ type = "error"; message = "No active window found for UI Automation." } | ConvertTo-Json -Compress
  exit 0
}
$title = $win.Current.Name
$q = New-Object System.Collections.Queue
$q.Enqueue($win)
$items = @()
$lines = @()
$seen = 0
while ($q.Count -gt 0 -and $seen -lt 450 -and $items.Count -lt 100) {
  $el = $q.Dequeue()
  $seen++
  $role = $el.Current.ControlType.ProgrammaticName -replace '^ControlType\.',''
  $name = [string]$el.Current.Name
  $val = ""
  try {
    $vp = $null
    if ($el.TryGetCurrentPattern([System.Windows.Automation.ValuePattern]::Pattern, [ref]$vp)) {
      $val = [string]$vp.Current.Value
    }
  } catch {}
  if (-not [string]::IsNullOrWhiteSpace($name) -or -not [string]::IsNullOrWhiteSpace($val)) {
    $items += @{ role = $role; label = $name; value = $val }
    $txt = (@($name, $val) | Where-Object { -not [string]::IsNullOrWhiteSpace($_) }) -join ": "
    if ($txt) { $lines += "$role: $txt" }
  }
  $child = [System.Windows.Automation.TreeWalker]::ControlViewWalker.GetFirstChild($el)
  $cCount = 0
  while ($child -ne $null -and $cCount -lt 40) {
    $q.Enqueue($child)
    $child = [System.Windows.Automation.TreeWalker]::ControlViewWalker.GetNextSibling($child)
    $cCount++
  }
}
$summary = ($lines -join "`n")
if ($summary.Length -gt 12000) { $summary = $summary.Substring(0, 12000) }
@{ type = "screenUi"; app = "Windows"; title = [string]$title; elementCount = $items.Count; elements = $items; summary = $summary; truncated = ($items.Count -ge 100) } | ConvertTo-Json -Depth 4 -Compress
"#;
    let out = Command::new("powershell")
        .args(["-NoProfile", "-NonInteractive", "-Command", ps])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .map_err(|e| format!("Windows UI Automation failed: {e}"))?;
    if !out.status.success() {
        return Err("Windows UI Automation failed.".into());
    }
    parse_screen_ui(&String::from_utf8_lossy(&out.stdout))
}

/// Reads structured UI elements from the frontmost window (Accessibility / UIA).
#[tauri::command]
pub async fn see_screen_ui(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<ScreenUiSnapshot, String> {
    allowed(&state, Capability::Screen, "Screen")?;
    #[cfg(target_os = "macos")]
    {
        let helper = helper_path(&app).ok_or(
            "Structured screen UI reading is included in release builds alongside `nexonic-see`.",
        )?;
        let args = vec!["screen_ui".to_string(), std::process::id().to_string()];
        let out = tauri::async_runtime::spawn_blocking(move || run_helper(helper, args))
            .await
            .map_err(|e| e.to_string())??;
        parse_screen_ui(&out)
    }
    #[cfg(target_os = "windows")]
    {
        let _ = app;
        tauri::async_runtime::spawn_blocking(read_windows_screen_ui_blocking)
            .await
            .map_err(|e| e.to_string())?
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    {
        let _ = app;
        Err("Structured UI tree reading runs on macOS Accessibility and Windows UI Automation; use Screen OCR on this platform.".into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sanitize_sensor_prefs_clamps_bounds() {
        let p = sanitize_sensor_prefs(SensorPrefs {
            camera_motion_enabled: true,
            motion_sensitivity: "EXTREME".into(),
            motion_cooldown_secs: 9999,
            device_motion_enabled: true,
            screen_auto_read_enabled: false,
            vision_detect_enabled: true,
        });
        assert_eq!(p.motion_sensitivity, "medium");
        assert_eq!(p.motion_cooldown_secs, 300);
        assert!(p.camera_motion_enabled);
    }

    #[test]
    #[cfg(any(test, target_os = "macos"))]
    fn parses_camera_inventory_and_detection() {
        let raw_inv = r#"{"type":"cameras","authorized":true,"status":"granted","devices":[{"id":"cam1","name":"FaceTime HD","position":"front","connected":true}]}"#;
        let inv = parse_camera_inventory(raw_inv).unwrap();
        assert!(inv.authorized);
        assert_eq!(inv.devices.len(), 1);
        assert_eq!(inv.devices[0].name, "FaceTime HD");

        let raw_det = r#"{"type":"cameraDetect","text":"STOP","lines":1,"truncated":false,"faces":1,"humans":1,"expression":"Happy / Smiling","eyes":"open","headPose":{"yaw":2,"pitch":-3,"roll":1},"hands":[{"side":"right","gesture":"Open Palm","fingers":5,"x":0.72,"y":0.64,"confidence":91}],"barcodes":[{"symbology":"QR","payload":"https://nexonictechnologies.com"}],"luma":142,"preview":"data:image/jpeg;base64,AAAA"}"#;
        let det = parse_camera_detection(raw_det).unwrap();
        assert_eq!(det.faces, 1);
        assert_eq!(det.humans, 1);
        assert_eq!(det.expression, "Happy / Smiling");
        assert_eq!(det.hands.len(), 1);
        assert_eq!(det.hands[0].gesture, "Open Palm");
        assert_eq!(det.barcodes[0].payload, "https://nexonictechnologies.com");
    }

    #[test]
    fn motion_recording_requires_camera_permission_and_stops_on_emergency_stop() {
        let app_state = AppState::in_memory_for_tests().unwrap();
        {
            let mut perms = app_state.permissions.lock().unwrap();
            assert_eq!(
                perms.check(&Actor::User, Capability::Camera, None),
                Decision::Denied(nexonic_permissions::DenyReason::NotGranted)
            );
        }
        let err = crate::see::allowed(&app_state, Capability::Camera, "Camera").unwrap_err();
        assert!(err.contains("Camera is off"));

        {
            let mut perms = app_state.permissions.lock().unwrap();
            perms
                .grant(
                    &Actor::User,
                    Capability::Camera,
                    nexonic_permissions::Scope::Any,
                )
                .unwrap();
        }
        assert!(crate::see::allowed(&app_state, Capability::Camera, "Camera").is_ok());

        {
            let mut perms = app_state.permissions.lock().unwrap();
            perms.emergency_stop();
        }
        let stopped_err =
            crate::see::allowed(&app_state, Capability::Camera, "Camera").unwrap_err();
        assert!(stopped_err.contains("Emergency stop is on"));
    }
}
