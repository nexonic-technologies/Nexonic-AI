//! Windows: UI Automation for controls, SendInput for keys and the mouse, and the text
//! recognition that is part of Windows for everything that has no readable name.

use std::sync::Mutex;
use std::time::Duration;

use tauri::AppHandle;
use uiautomation::controls::ControlType;
use uiautomation::inputs::{Keyboard, Mouse};
use uiautomation::patterns::{
    UIExpandCollapsePattern, UIInvokePattern, UIScrollPattern, UISelectionItemPattern,
    UITogglePattern, UIValuePattern,
};
use uiautomation::screenshots::Screenshot;
use uiautomation::types::{Point, ScrollAmount, TreeScope, UIProperty};
use uiautomation::{UIAutomation, UIElement};
use windows::Foundation::Rect as OcrRect;
use windows::Graphics::Imaging::{
    BitmapEncoder, BitmapInterpolationMode, BitmapPixelFormat, SoftwareBitmap,
};
use windows::Media::Ocr::OcrEngine;
use windows::Storage::Streams::{DataReader, DataWriter, InMemoryRandomAccessStream};

use super::{find_text, Acted, Spot, TextAt};
use crate::see::{Frame, Seen};
use crate::sensors::{ScreenUiElement, ScreenUiSnapshot};

const MAX_ELEMENTS: usize = 160;
const MAX_CHARS: usize = 12_000;
const PREVIEW_WIDTH: u32 = 1280;

fn oops(e: impl std::fmt::Display) -> String {
    format!("Windows did not allow it: {e}")
}

/// The window the user works in: the topmost one that is not Nexonic AI.
fn target(ui: &UIAutomation) -> Result<UIElement, String> {
    let own = std::process::id();
    let root = ui.get_root_element().map_err(oops)?;
    let all = ui.create_true_condition().map_err(oops)?;
    root.find_all(TreeScope::Children, &all)
        .map_err(oops)?
        .into_iter()
        .find(|w| {
            let class = w.get_classname().unwrap_or_default();
            w.get_process_id().is_ok_and(|p| p != own)
                && !matches!(class.as_str(), "Shell_TrayWnd" | "Progman" | "WorkerW")
                && !w.is_offscreen().unwrap_or(true)
                && !w.get_name().unwrap_or_default().trim().is_empty()
                && w.get_bounding_rectangle()
                    .is_ok_and(|r| r.get_width() >= 120 && r.get_height() >= 80)
        })
        .ok_or_else(|| "No other app window is open to work in.".to_string())
}

fn spot_of(el: &UIElement) -> Option<Spot> {
    let r = el.get_bounding_rectangle().ok()?;
    (r.get_width() > 0 && r.get_height() > 0).then(|| Spot {
        x: f64::from(r.get_left()),
        y: f64::from(r.get_top()),
        w: f64::from(r.get_width()),
        h: f64::from(r.get_height()),
    })
}

/// Every element of the window with the properties we read fetched in one go.
fn elements(ui: &UIAutomation, win: &UIElement) -> Result<Vec<UIElement>, String> {
    let cache = ui.create_cache_request().map_err(oops)?;
    for p in [
        UIProperty::Name,
        UIProperty::ControlType,
        UIProperty::IsOffscreen,
        UIProperty::BoundingRectangle,
        UIProperty::ValueValue,
    ] {
        cache.add_property(p).map_err(oops)?;
    }
    let cond = ui.get_control_view_condition().map_err(oops)?;
    win.find_all_build_cache(TreeScope::Descendants, &cond, &cache)
        .map_err(oops)
}

/// The element called `name`: exact first, else the only one that contains it.
fn find(ui: &UIAutomation, win: &UIElement, name: &str) -> Option<UIElement> {
    let want = name.trim().to_lowercase();
    if want.is_empty() {
        return None;
    }
    let mut partial: Vec<(String, UIElement)> = Vec::new();
    for el in elements(ui, win).ok()? {
        let n = el
            .get_cached_name()
            .unwrap_or_default()
            .trim()
            .to_lowercase();
        if n == want && !el.is_cached_offscreen().unwrap_or(false) {
            return Some(el);
        }
        if n.contains(&want) && n.chars().count() <= want.chars().count() + 40 {
            partial.push((n, el));
        }
    }
    let first = partial.first()?.0.clone();
    partial
        .iter()
        .all(|(n, _)| *n == first)
        .then(|| partial.swap_remove(0).1)
}

struct Read {
    window: String,
    spot: Spot,
    pixels: Vec<u8>,
    lines: Vec<TextAt>,
    preview: String,
}

/// The last picture: the same picture is not read twice, and its text can be clicked.
static LAST: Mutex<Option<Read>> = Mutex::new(None);

fn bitmap(shot: &Screenshot) -> windows::core::Result<SoftwareBitmap> {
    // The picture arrives bottom row first and without a usable alpha channel.
    let row = shot.width() as usize * 4;
    let mut px = Vec::with_capacity(shot.pixels().len());
    for line in shot.pixels().chunks_exact(row).rev() {
        px.extend_from_slice(line);
    }
    for p in px.chunks_exact_mut(4) {
        p[3] = 255;
    }
    let w = DataWriter::new()?;
    w.WriteBytes(&px)?;
    SoftwareBitmap::CreateCopyFromBuffer(
        &w.DetachBuffer()?,
        BitmapPixelFormat::Bgra8,
        shot.width() as i32,
        shot.height() as i32,
    )
}

fn jpeg(bmp: &SoftwareBitmap, w: u32, h: u32) -> windows::core::Result<Vec<u8>> {
    let stream = InMemoryRandomAccessStream::new()?;
    let enc = BitmapEncoder::CreateAsync(BitmapEncoder::JpegEncoderId()?, &stream)?.join()?;
    enc.SetSoftwareBitmap(bmp)?;
    if w > PREVIEW_WIDTH {
        let t = enc.BitmapTransform()?;
        t.SetScaledWidth(PREVIEW_WIDTH)?;
        t.SetScaledHeight((h * PREVIEW_WIDTH / w).max(1))?;
        t.SetInterpolationMode(BitmapInterpolationMode::Fant)?;
    }
    enc.FlushAsync()?.join()?;
    let size = u32::try_from(stream.Size()?).unwrap_or(0);
    let reader = DataReader::CreateDataReader(&stream.GetInputStreamAt(0)?)?;
    reader.LoadAsync(size)?.join()?;
    let mut out = vec![0u8; size as usize];
    reader.ReadBytes(&mut out)?;
    Ok(out)
}

fn text_lines(bmp: &SoftwareBitmap, at: Spot) -> windows::core::Result<Vec<TextAt>> {
    let engine = OcrEngine::TryCreateFromUserProfileLanguages()?;
    let read = engine.RecognizeAsync(bmp)?.join()?;
    let mut out = Vec::new();
    for line in read.Lines()? {
        let text = line.Text()?.to_string_lossy();
        let mut b: Option<(f32, f32, f32, f32)> = None;
        for word in line.Words()? {
            let r: OcrRect = word.BoundingRect()?;
            let (x1, y1, x2, y2) = b.unwrap_or((f32::MAX, f32::MAX, 0.0, 0.0));
            b = Some((
                x1.min(r.X),
                y1.min(r.Y),
                x2.max(r.X + r.Width),
                y2.max(r.Y + r.Height),
            ));
        }
        if let Some((x1, y1, x2, y2)) = b {
            out.push(TextAt {
                text,
                spot: Spot {
                    x: at.x + f64::from(x1),
                    y: at.y + f64::from(y1),
                    w: f64::from(x2 - x1),
                    h: f64::from(y2 - y1),
                },
            });
        }
    }
    Ok(out)
}

pub fn look(_app: &AppHandle) -> Result<Seen, String> {
    use base64::Engine;
    let ui = UIAutomation::new().map_err(oops)?;
    let win = target(&ui)?;
    let title = win.get_name().unwrap_or_default();
    let spot = spot_of(&win).ok_or("That window could not be captured.")?;
    let shot = Screenshot::capture_element(&win).map_err(oops)?;
    let (w, h) = (shot.width(), shot.height());

    let mut last = LAST.lock().unwrap_or_else(|e| e.into_inner());
    let same = last
        .as_ref()
        .is_some_and(|l| l.window == title && l.spot == spot && l.pixels == shot.pixels());
    if !same {
        let bmp = bitmap(&shot).map_err(oops)?;
        *last = Some(Read {
            window: title.clone(),
            spot,
            // A computer without a text recognition language still shows the picture.
            lines: text_lines(&bmp, spot).unwrap_or_default(),
            preview: format!(
                "data:image/jpeg;base64,{}",
                base64::engine::general_purpose::STANDARD.encode(jpeg(&bmp, w, h).map_err(oops)?)
            ),
            pixels: shot.pixels().to_vec(),
        });
    }
    let l = last.as_ref().ok_or("That window could not be captured.")?;
    let all: String = l
        .lines
        .iter()
        .map(|t| t.text.as_str())
        .collect::<Vec<_>>()
        .join("\n");
    let shown = w.min(PREVIEW_WIDTH);
    Ok(Seen {
        app: win
            .get_classname()
            .ok()
            .filter(|c| !c.is_empty())
            .map_or_else(
                || "Windows".into(),
                |_| title.rsplit(" - ").next().unwrap_or(&title).to_string(),
            ),
        title,
        text: all.chars().take(MAX_CHARS).collect(),
        lines: l.lines.len(),
        truncated: all.chars().count() > MAX_CHARS,
        preview: l.preview.clone(),
        frame: Some(Frame {
            x: spot.x,
            y: spot.y,
            w: spot.w,
            h: spot.h,
            image_w: f64::from(shown),
            image_h: f64::from(h * shown / w.max(1)),
        }),
        changed: !same,
    })
}

pub fn ui(_app: &AppHandle) -> Result<ScreenUiSnapshot, String> {
    let ui = UIAutomation::new().map_err(oops)?;
    let win = target(&ui)?;
    let title = win.get_name().unwrap_or_default();
    let mut items = Vec::new();
    let mut lines: Vec<String> = Vec::new();
    let mut chars = 0;
    let mut truncated = false;
    for el in elements(&ui, &win)? {
        if items.len() >= MAX_ELEMENTS || chars >= MAX_CHARS {
            truncated = true;
            break;
        }
        if el.is_cached_offscreen().unwrap_or(false) {
            continue;
        }
        let label: String = el
            .get_cached_name()
            .unwrap_or_default()
            .trim()
            .chars()
            .take(160)
            .collect();
        let value: String = el
            .get_cached_property_value(UIProperty::ValueValue)
            .and_then(|v| v.get_string())
            .unwrap_or_default()
            .trim()
            .chars()
            .take(240)
            .collect();
        if label.is_empty() && value.is_empty() {
            continue;
        }
        let role = el
            .get_cached_control_type()
            .map(|t| format!("{t:?}"))
            .unwrap_or_else(|_| format!("{:?}", ControlType::Custom));
        let text = [label.as_str(), value.as_str()]
            .into_iter()
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>()
            .join(": ");
        let line = format!("{role}: {text}");
        if lines.last() != Some(&line) {
            chars += line.chars().count() + 1;
            lines.push(line);
        }
        items.push(ScreenUiElement { role, label, value });
    }
    Ok(ScreenUiSnapshot {
        app: title.rsplit(" - ").next().unwrap_or(&title).to_string(),
        title,
        element_count: items.len(),
        elements: items,
        summary: lines.join("\n"),
        truncated,
    })
}

fn seen_text(app: &AppHandle, win: &UIElement, name: &str) -> Option<Spot> {
    let title = win.get_name().unwrap_or_default();
    let known = LAST
        .lock()
        .ok()
        .is_some_and(|l| l.as_ref().is_some_and(|l| l.window == title));
    if !known {
        look(app).ok()?;
    }
    let last = LAST.lock().ok()?;
    find_text(&last.as_ref()?.lines, name).map(|t| t.spot)
}

pub fn locate(app: &AppHandle, name: &str) -> Result<Spot, String> {
    let ui = UIAutomation::new().map_err(oops)?;
    let win = target(&ui)?;
    find(&ui, &win, name)
        .and_then(|el| spot_of(&el))
        .or_else(|| seen_text(app, &win, name))
        .ok_or_else(|| {
            format!(
                "I cannot see \"{name}\" in {}.",
                win.get_name().unwrap_or_default()
            )
        })
}

/// "ctrl+shift+s" → `{ctrl}{shift}s`; "enter" → `{enter}` (the library's way to write keys).
fn keys_expression(combo: &str) -> String {
    let mut out = String::new();
    for raw in combo.split('+') {
        let p = raw.trim().to_ascii_lowercase();
        match p.as_str() {
            "cmd" | "command" | "ctrl" | "control" => out.push_str("{ctrl}"),
            "alt" | "option" | "opt" => out.push_str("{alt}"),
            "shift" => out.push_str("{shift}"),
            "return" => out.push_str("{enter}"),
            k if k.chars().count() > 1 => {
                out.push('{');
                out.push_str(k);
                out.push('}');
            }
            k => out.push_str(k),
        }
    }
    out
}

/// A real click at a point; the user's pointer goes back where it was.
fn mouse_click(kind: &str, x: f64, y: f64) -> Result<(), String> {
    let back = Mouse::get_cursor_pos().ok();
    let p = Point::new(x.round() as i32, y.round() as i32);
    let mouse = Mouse::new().interval(25).move_time(0);
    match kind {
        "double" => mouse.double_click(&p),
        "right" => mouse.right_click(&p),
        _ => mouse.click(&p),
    }
    .map_err(oops)?;
    if let Some(b) = back {
        std::thread::sleep(Duration::from_millis(30));
        let _ = Mouse::set_cursor_pos(&b);
    }
    Ok(())
}

fn press(el: &UIElement) -> bool {
    if let Ok(p) = el.get_pattern::<UIInvokePattern>() {
        return p.invoke().is_ok();
    }
    if let Ok(p) = el.get_pattern::<UISelectionItemPattern>() {
        return p.select().is_ok();
    }
    if let Ok(p) = el.get_pattern::<UITogglePattern>() {
        return p.toggle().is_ok();
    }
    if let Ok(p) = el.get_pattern::<UIExpandCollapsePattern>() {
        return p.expand().is_ok();
    }
    // A text field: put the keyboard there.
    el.get_pattern::<UIValuePattern>().is_ok() && el.set_focus().is_ok()
}

fn scroll(ui: &UIAutomation, win: &UIElement, up: bool, times: u32) -> Result<(), String> {
    let cond = ui.get_control_view_condition().map_err(oops)?;
    // The largest part of the window that can scroll up and down.
    let area = win
        .find_all(TreeScope::Subtree, &cond)
        .unwrap_or_default()
        .into_iter()
        .filter_map(|el| {
            let p = el.get_pattern::<UIScrollPattern>().ok()?;
            let s = spot_of(&el)?;
            p.is_vertically_scrollable()
                .unwrap_or(false)
                .then_some((s.w * s.h, p))
        })
        .max_by(|a, b| a.0.total_cmp(&b.0));
    if let Some((_, p)) = area {
        for _ in 0..times {
            let step = if up {
                ScrollAmount::SmallDecrement
            } else {
                ScrollAmount::SmallIncrement
            };
            for _ in 0..3 {
                p.scroll(ScrollAmount::NoAmount, step).map_err(oops)?;
            }
        }
        return Ok(());
    }
    let key = if up { "{pageup}" } else { "{pagedown}" };
    for _ in 0..times.div_ceil(5) {
        Keyboard::new().send_keys(key).map_err(oops)?;
    }
    Ok(())
}

pub fn act(app: &AppHandle, kind: &str, value: &str) -> Result<Acted, String> {
    let ui = UIAutomation::new().map_err(oops)?;
    let win = target(&ui)?;
    let name = win.get_name().unwrap_or_default();
    // Bring it to the front; give it a moment only if it was not there.
    if !win.has_keyboard_focus().unwrap_or(false) {
        let _ = win.set_focus();
        std::thread::sleep(Duration::from_millis(60));
    }
    let done = |did: String, point: Option<(f64, f64)>| Ok(Acted { did, point });
    match kind {
        "type" => {
            let kb = Keyboard::new();
            for (i, part) in value.split('\n').enumerate() {
                if i > 0 {
                    kb.send_keys("{enter}").map_err(oops)?;
                }
                kb.send_text(part).map_err(oops)?;
            }
            done(
                format!("Typed {} characters in {name}", value.chars().count()),
                None,
            )
        }
        "keys" => {
            Keyboard::new()
                .send_keys(&keys_expression(value))
                .map_err(oops)?;
            done(format!("Pressed {value} in {name}"), None)
        }
        "scroll" => {
            let (dir, n) = value.split_once(' ').unwrap_or((value, "3"));
            let up = dir.eq_ignore_ascii_case("up");
            scroll(&ui, &win, up, n.trim().parse().unwrap_or(3).clamp(1, 20))?;
            done(
                format!("Scrolled {} in {name}", if up { "up" } else { "down" }),
                spot_of(&win).map(|s| s.middle()),
            )
        }
        "click" | "double" | "right" => {
            let el = find(&ui, &win, value);
            let spot = el.as_ref().and_then(spot_of);
            if kind == "click" && el.as_ref().is_some_and(press) {
                return done(
                    format!("Clicked \"{value}\" in {name}"),
                    spot.map(|s| s.middle()),
                );
            }
            let (x, y) = spot
                .or_else(|| seen_text(app, &win, value))
                .ok_or_else(|| format!("There is no button, item or text \"{value}\" in {name}."))?
                .middle();
            mouse_click(kind, x, y)?;
            done(format!("Clicked \"{value}\" in {name}"), Some((x, y)))
        }
        "clickat" | "doubleat" | "rightat" => {
            let (x, y) = value
                .split_once(',')
                .and_then(|(x, y)| Some((x.trim().parse().ok()?, y.trim().parse().ok()?)))
                .ok_or_else(|| format!("{value} is not a screen point (x,y)."))?;
            mouse_click(kind.trim_end_matches("at"), x, y)?;
            done(format!("Clicked at {x},{y} in {name}"), Some((x, y)))
        }
        other => Err(format!("unknown action {other}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn key_combinations_are_written_for_the_library() {
        assert_eq!(keys_expression("cmd+Shift+s"), "{ctrl}{shift}s");
        assert_eq!(keys_expression("Return"), "{enter}");
        assert_eq!(keys_expression("alt+tab"), "{alt}{tab}");
    }
}
