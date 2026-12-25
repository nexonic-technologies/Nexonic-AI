//! Linux: `xdotool` for keys and the mouse, a picture of the window (`import`, or `grim` on
//! Wayland) and `tesseract`, whose word positions make visible text clickable.

use std::io::Write;
use std::process::{Command, Output, Stdio};
use std::sync::Mutex;

use tauri::AppHandle;

use super::{find_text, Acted, Spot, TextAt};
use crate::see::{Frame, Seen};
use crate::sensors::{ScreenUiElement, ScreenUiSnapshot};

const NEED_XDOTOOL: &str =
    "Install `xdotool` to let Nexo work in other apps on Linux (X11 sessions).";

fn run(cmd: &str, args: &[&str]) -> Option<Output> {
    Command::new(cmd)
        .args(args)
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .ok()
        .filter(|o| o.status.success())
}

fn text(cmd: &str, args: &[&str]) -> Option<String> {
    run(cmd, args).map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
}

/// The windows from front to back, as the window manager lists them ("… # 0x1, 0x2").
fn stacking(list: &str) -> Vec<String> {
    let ids = list.rsplit('#').next().unwrap_or("");
    ids.split(',')
        .map(|s| s.trim().to_string())
        .filter(|s| s.starts_with("0x"))
        .rev()
        .collect()
}

/// The window the user works in: the topmost one that is not Nexonic AI.
fn target() -> Option<String> {
    let own = std::process::id().to_string();
    let not_ours = |id: &String| {
        text("xdotool", &["getwindowpid", id]).as_deref() != Some(own.as_str())
            && text("xdotool", &["getwindowname", id]).is_some_and(|n| !n.is_empty())
    };
    text("xprop", &["-root", "_NET_CLIENT_LIST_STACKING"])
        .and_then(|l| stacking(&l).into_iter().find(not_ours))
        .or_else(|| text("xdotool", &["getactivewindow"]).filter(not_ours))
}

/// `X=10 Y=20 WIDTH=…` lines of `xdotool getwindowgeometry --shell`.
fn geometry(shell: &str) -> Option<Spot> {
    let get = |k: &str| {
        shell
            .lines()
            .find_map(|l| l.strip_prefix(k)?.strip_prefix('=')?.trim().parse().ok())
    };
    Some(Spot {
        x: get("X")?,
        y: get("Y")?,
        w: get("WIDTH")?,
        h: get("HEIGHT")?,
    })
}

/// Width and height of a JPEG, from its frame header.
fn jpeg_size(b: &[u8]) -> Option<(u32, u32)> {
    let mut i = 2;
    while i + 9 < b.len() {
        if b[i] != 0xFF {
            i += 1;
            continue;
        }
        let m = b[i + 1];
        let big = |at: usize| u32::from(b[at]) << 8 | u32::from(b[at + 1]);
        if matches!(m, 0xC0..=0xC3 | 0xC5..=0xC7 | 0xC9..=0xCB | 0xCD..=0xCF) {
            return Some((big(i + 7), big(i + 5)));
        }
        if m == 0xFF || (0xD0..=0xD9).contains(&m) {
            i += 1;
            continue;
        }
        i += 2 + big(i + 2) as usize;
    }
    None
}

/// The lines of `tesseract … tsv`, with their place on screen. `zoom`: how much larger than the
/// screen the picture was.
fn lines_of(tsv: &str, at: Spot, zoom: f64) -> Vec<TextAt> {
    let mut out: Vec<(String, TextAt)> = Vec::new();
    for row in tsv.lines().skip(1) {
        let c: Vec<&str> = row.split('\t').collect();
        if c.len() < 12 || c[0] != "5" || c[11].trim().is_empty() {
            continue;
        }
        let n = |i: usize| c[i].parse::<f64>().unwrap_or(0.0) / zoom;
        let word = Spot {
            x: at.x + n(6),
            y: at.y + n(7),
            w: n(8),
            h: n(9),
        };
        let key = c[1..5].join(".");
        match out.last_mut() {
            // The same line, and not a far-away column that happens to be level with it.
            Some((k, l)) if *k == key && word.x - (l.spot.x + l.spot.w) < 3.0 * word.h => {
                l.text.push(' ');
                l.text.push_str(c[11].trim());
                let right = word.x + word.w;
                let bottom = (l.spot.y + l.spot.h).max(word.y + word.h);
                l.spot.y = l.spot.y.min(word.y);
                l.spot.w = right - l.spot.x;
                l.spot.h = bottom - l.spot.y;
            }
            _ => out.push((
                key,
                TextAt {
                    text: c[11].trim().to_string(),
                    spot: word,
                },
            )),
        }
    }
    out.into_iter().map(|(_, l)| l).collect()
}

struct Read {
    window: Option<String>,
    jpeg: Vec<u8>,
    lines: Vec<TextAt>,
}
static LAST: Mutex<Option<Read>> = Mutex::new(None);

pub fn look(_app: &AppHandle) -> Result<Seen, String> {
    use base64::Engine;
    let window = target();
    let shot = match &window {
        Some(id) => run("import", &["-window", id, "jpg:-"]),
        None => run("grim", &["-t", "jpeg", "-"])
            .or_else(|| run("import", &["-window", "root", "jpg:-"])),
    }
    .filter(|o| !o.stdout.is_empty())
    .ok_or("Install ImageMagick (`import`) or `grim`, and `tesseract-ocr`, to let Nexo read the screen on Linux.")?
    .stdout;
    let (iw, ih) = jpeg_size(&shot).ok_or("The screen picture could not be read.")?;
    let (iw, ih) = (f64::from(iw), f64::from(ih));
    let at = window
        .as_ref()
        .and_then(|id| text("xdotool", &["getwindowgeometry", "--shell", id]))
        .and_then(|g| geometry(&g))
        .unwrap_or(Spot {
            x: 0.0,
            y: 0.0,
            w: iw,
            h: ih,
        });

    let mut last = LAST.lock().unwrap_or_else(|e| e.into_inner());
    let same = last
        .as_ref()
        .is_some_and(|l| l.window == window && l.jpeg == shot);
    if !same {
        *last = Some(Read {
            lines: recognise(&shot, iw, at),
            window: window.clone(),
            jpeg: shot,
        });
    }
    let l = last
        .as_ref()
        .ok_or("The screen picture could not be read.")?;
    let title = window
        .as_ref()
        .and_then(|id| text("xdotool", &["getwindowname", id]))
        .unwrap_or_default();
    Ok(Seen {
        app: title
            .rsplit(" - ")
            .next()
            .filter(|t| !t.is_empty())
            .unwrap_or("Linux desktop")
            .to_string(),
        title,
        text: l
            .lines
            .iter()
            .map(|t| t.text.as_str())
            .collect::<Vec<_>>()
            .join("\n"),
        lines: l.lines.len(),
        truncated: false,
        preview: if l.jpeg.len() <= 2_000_000 {
            format!(
                "data:image/jpeg;base64,{}",
                base64::engine::general_purpose::STANDARD.encode(&l.jpeg)
            )
        } else {
            String::new()
        },
        frame: Some(Frame {
            x: at.x,
            y: at.y,
            w: at.w,
            h: at.h,
            image_w: iw,
            image_h: ih,
        }),
        changed: !same,
    })
}

/// Gives `input` to a program and returns what it prints.
fn pipe(cmd: &str, args: &[&str], input: &[u8]) -> Option<Vec<u8>> {
    let mut child = Command::new(cmd)
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    let mut stdin = child.stdin.take()?;
    // Written on the side: a program that prints while it reads would otherwise block both.
    std::thread::scope(|s| {
        s.spawn(move || {
            let _ = stdin.write_all(input);
        });
        child.wait_with_output().ok()
    })
    .filter(|o| o.status.success())
    .map(|o| o.stdout)
}

fn recognise(jpeg: &[u8], width: f64, at: Spot) -> Vec<TextAt> {
    // Text on a normal screen is small for tesseract: twice the size reads far better.
    let large = (width <= 1700.0)
        .then(|| {
            let how = ["-", "-colorspace", "Gray", "-resize", "200%", "pgm:-"];
            pipe("convert", &how, jpeg).or_else(|| pipe("magick", &how, jpeg))
        })
        .flatten()
        .filter(|p| !p.is_empty());
    let (picture, zoom) = large.as_deref().map_or((jpeg, 1.0), |p| (p, 2.0));
    // Screens have text in scattered places, not in one column.
    let how = ["stdin", "stdout", "--psm", "11", "tsv"];
    pipe("tesseract", &how, picture)
        .map(|o| lines_of(&String::from_utf8_lossy(&o), at, zoom))
        .unwrap_or_default()
}

pub fn ui(app: &AppHandle) -> Result<ScreenUiSnapshot, String> {
    let seen = look(app)?;
    let elements: Vec<ScreenUiElement> = seen
        .text
        .lines()
        .map(|l| ScreenUiElement {
            role: "Text".into(),
            label: l.to_string(),
            value: String::new(),
        })
        .collect();
    Ok(ScreenUiSnapshot {
        app: seen.app,
        title: seen.title,
        element_count: elements.len(),
        elements,
        summary: seen.text,
        truncated: false,
    })
}

pub fn locate(app: &AppHandle, name: &str) -> Result<Spot, String> {
    let seen = look(app)?;
    let last = LAST.lock().unwrap_or_else(|e| e.into_inner());
    last.as_ref()
        .and_then(|l| find_text(&l.lines, name))
        .map(|t| t.spot)
        .ok_or_else(|| format!("I cannot see \"{name}\" in {}.", seen.app))
}

/// xdotool's name for a key of a combination.
fn key_name(p: &str) -> String {
    match p.trim().to_ascii_lowercase().as_str() {
        "cmd" | "command" | "ctrl" | "control" => "ctrl".into(),
        "shift" => "shift".into(),
        "opt" | "option" | "alt" => "alt".into(),
        "enter" | "return" => "Return".into(),
        "escape" | "esc" => "Escape".into(),
        "backspace" => "BackSpace".into(),
        "delete" => "Delete".into(),
        "tab" => "Tab".into(),
        "space" => "space".into(),
        "left" => "Left".into(),
        "right" => "Right".into(),
        "up" => "Up".into(),
        "down" => "Down".into(),
        "," => "comma".into(),
        "." => "period".into(),
        "/" => "slash".into(),
        "-" => "minus".into(),
        "=" => "equal".into(),
        "[" => "bracketleft".into(),
        "]" => "bracketright".into(),
        ";" => "semicolon".into(),
        "'" => "apostrophe".into(),
        other => other.to_string(),
    }
}

/// Mouse buttons at a point; the user's pointer goes back where it was.
fn mouse(x: f64, y: f64, button: &str, times: u32) -> Result<(), String> {
    let back = text("xdotool", &["getmouselocation", "--shell"]);
    let (x, y) = (x.round().to_string(), y.round().to_string());
    let n = times.to_string();
    run(
        "xdotool",
        &[
            "mousemove",
            "--sync",
            &x,
            &y,
            "click",
            "--repeat",
            &n,
            "--delay",
            "60",
            button,
        ],
    )
    .ok_or(NEED_XDOTOOL)?;
    let old = |k: &str| {
        back.as_deref()?
            .lines()
            .find_map(|l| l.strip_prefix(k))
            .map(str::to_string)
    };
    if let (Some(bx), Some(by)) = (old("X="), old("Y=")) {
        let _ = run("xdotool", &["mousemove", &bx, &by]);
    }
    Ok(())
}

pub fn act(app: &AppHandle, kind: &str, value: &str) -> Result<Acted, String> {
    let id = target().ok_or(
        "There is no other app on screen to work in (Linux needs an X11 session and `xdotool`).",
    )?;
    let _ = run("xdotool", &["windowactivate", "--sync", &id]);
    let name = text("xdotool", &["getwindowname", &id]).unwrap_or_default();
    let window = text("xdotool", &["getwindowgeometry", "--shell", &id]).and_then(|g| geometry(&g));
    let (button, times) = match kind {
        "double" | "doubleat" => ("1", 2),
        "right" | "rightat" => ("3", 1),
        _ => ("1", 1),
    };
    match kind {
        "type" => {
            run(
                "xdotool",
                &["type", "--clearmodifiers", "--delay", "4", "--", value],
            )
            .ok_or(NEED_XDOTOOL)?;
            Ok(Acted {
                did: format!("Typed {} characters in {name}", value.chars().count()),
                point: None,
            })
        }
        "keys" => {
            let combo = value.split('+').map(key_name).collect::<Vec<_>>().join("+");
            run("xdotool", &["key", "--clearmodifiers", &combo]).ok_or(NEED_XDOTOOL)?;
            Ok(Acted {
                did: format!("Pressed {value} in {name}"),
                point: None,
            })
        }
        "scroll" => {
            let (dir, n) = value.split_once(' ').unwrap_or((value, "3"));
            let up = dir.eq_ignore_ascii_case("up");
            let (x, y) = window
                .ok_or("That window has no place on screen.")?
                .middle();
            let n = n.trim().parse::<u32>().unwrap_or(3).clamp(1, 20) * 2;
            mouse(x, y, if up { "4" } else { "5" }, n)?;
            Ok(Acted {
                did: format!("Scrolled {} in {name}", if up { "up" } else { "down" }),
                point: Some((x, y)),
            })
        }
        "click" | "double" | "right" => {
            let (x, y) = locate(app, value)
                .map_err(|_| format!("There is no text \"{value}\" in {name}."))?
                .middle();
            mouse(x, y, button, times)?;
            Ok(Acted {
                did: format!("Clicked \"{value}\" in {name}"),
                point: Some((x, y)),
            })
        }
        "clickat" | "doubleat" | "rightat" => {
            let (x, y) = value
                .split_once(',')
                .and_then(|(x, y)| {
                    Some((x.trim().parse::<f64>().ok()?, y.trim().parse::<f64>().ok()?))
                })
                .ok_or_else(|| format!("{value} is not a screen point (x,y)."))?;
            mouse(x, y, button, times)?;
            Ok(Acted {
                did: format!("Clicked at {x},{y} in {name}"),
                point: Some((x, y)),
            })
        }
        other => Err(format!("unknown action {other}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_window_lists_and_places() {
        assert_eq!(
            stacking("_NET_CLIENT_LIST_STACKING(WINDOW): window id # 0x1a00003, 0x1c00007"),
            vec!["0x1c00007", "0x1a00003"]
        );
        assert!(stacking("_NET_CLIENT_LIST_STACKING:  not found.").is_empty());
        let g = geometry("WINDOW=7\nX=12\nY=34\nWIDTH=800\nHEIGHT=600\nSCREEN=0").unwrap();
        assert_eq!((g.x, g.y, g.w, g.h), (12.0, 34.0, 800.0, 600.0));
    }

    #[test]
    fn words_become_lines_with_their_place() {
        let tsv = "level\tpage\tblock\tpar\tline\tword\tleft\ttop\twidth\theight\tconf\ttext\n\
            4\t1\t1\t1\t1\t0\t10\t10\t90\t12\t-1\t\n\
            5\t1\t1\t1\t1\t1\t10\t10\t40\t12\t96\tSend\n\
            5\t1\t1\t1\t1\t2\t55\t9\t45\t14\t95\tnow\n\
            5\t1\t1\t1\t1\t3\t400\t10\t45\t12\t95\tCancel\n\
            5\t1\t2\t1\t1\t1\t10\t50\t45\t12\t95\tHelp\n";
        let l = lines_of(
            tsv,
            Spot {
                x: 100.0,
                y: 200.0,
                w: 0.0,
                h: 0.0,
            },
            1.0,
        );
        let all: Vec<&str> = l.iter().map(|t| t.text.as_str()).collect();
        assert_eq!(all, ["Send now", "Cancel", "Help"]);
        assert_eq!(l[0].spot.middle(), (155.0, 216.0));
    }

    #[test]
    fn jpeg_size_is_read_from_the_header() {
        let mut b = vec![
            0xFF, 0xD8, 0xFF, 0xE0, 0, 4, 1, 2, 0xFF, 0xC0, 0, 11, 8, 2, 88, 3, 32,
        ];
        b.extend([0; 12]);
        assert_eq!(jpeg_size(&b), Some((800, 600)));
        assert_eq!(jpeg_size(&[0xFF, 0xD8]), None);
    }
}
