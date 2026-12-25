//! Nexo's own browser (M114): one window, hidden until you want to see it, with its own cookies
//! that have nothing to do with your browser. Nexo opens pages in it, reads them, clicks, types
//! and scrolls; you can bring it to the front to look, sign in or take over.
//!
//! `TOOL: page open | <address>`, `read [part]`, `click | <number or label>`,
//! `type | <field> | <text> [| enter]`, `scroll | down`, `back`, `sign in`, `show`, `hide`.
//!
//! The page cannot call the app: the window has no capability, and what it shows comes back as
//! the plain result of a script. Only public addresses open, downloads are refused, and a saved
//! password goes only into a page of the site it belongs to.

#![cfg_attr(
    any(target_os = "android", target_os = "ios"),
    allow(dead_code, unused_imports)
)]

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

const LABEL: &str = "nexo-web";
const SCRIPT: &str = include_str!("page.js");
/// Runs before every page. A message box of the page (“Really delete?”) would wait for a click in a
/// window nobody sees and block everything: while Nexo works there, it is answered with no, and
/// what it said comes back with the page. When you use the window yourself nothing is changed.
const FIRST: &str = r#"(function () {
  if (window.__nexoSaid) return;
  window.__nexoSaid = [];
  var own = { alert: window.alert, confirm: window.confirm, prompt: window.prompt };
  var alone = function () { return !document.hasFocus() || Date.now() - (window.__nexoActing || 0) < 10000; };
  var note = function (kind, m) { if (window.__nexoSaid.length < 5) window.__nexoSaid.push({ asks: kind !== "alert", text: String(m === undefined ? "" : m).slice(0, 300) }); };
  window.alert = function (m) { if (!alone()) return own.alert.call(window, m); note("alert", m); };
  window.confirm = function (m) { if (!alone()) return own.confirm.call(window, m); if (window.__nexoYes) return true; note("confirm", m); return false; };
  window.prompt = function (m, d) { if (!alone()) return own.prompt.call(window, m, d); note("prompt", m); return null; };
  window.addEventListener("beforeunload", function (e) { if (alone()) e.stopImmediatePropagation(); }, true);
})();"#;
/// Text shown at once; `read 2` gives the next part.
const PART: usize = 8_000;
/// Unused for this long, the browser closes (its sign-ins stay).
const REST: u64 = 15 * 60;

#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(default)]
struct Item {
    kind: String,
    label: String,
    value: String,
    options: Vec<String>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
struct Look {
    url: String,
    title: String,
    text: String,
    length: usize,
    scrolled: u8,
    items: Vec<Item>,
    more: usize,
    said: Vec<Said>,
}

/// A message box of the page.
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(default)]
struct Said {
    asks: bool,
    text: String,
}

static LAST: Mutex<Option<Look>> = Mutex::new(None);
static USED: AtomicU64 = AtomicU64::new(0);

fn last() -> Option<Look> {
    LAST.lock().unwrap_or_else(|e| e.into_inner()).clone()
}

/// One step, as Nexo writes it.
#[derive(Debug, Clone, PartialEq)]
enum Do {
    Open(String),
    Read(usize),
    Click {
        what: String,
        /// Also yes to the question the page asks then.
        yes: bool,
    },
    Type {
        field: String,
        text: String,
        enter: bool,
    },
    Scroll(f32),
    Back,
    SignIn,
    Show,
    Hide,
}

fn parse(target: &str) -> Result<Do, String> {
    let t = target.trim();
    let mut parts = t.split('|').map(str::trim);
    let head = parts.next().unwrap_or("");
    let lower = head.to_ascii_lowercase();
    if matches!(lower.as_str(), "sign in" | "signin" | "log in" | "login") {
        return Ok(Do::SignIn);
    }
    // "open example.com" and "open | example.com" mean the same.
    let (verb, first) = match head.split_once(char::is_whitespace) {
        Some((v, r)) => (v.to_ascii_lowercase(), r.trim().to_string()),
        None => (lower, String::new()),
    };
    let mut args: Vec<String> = parts.map(str::to_string).collect();
    if !first.is_empty() {
        args.insert(0, first);
    }
    let need = |n: usize, what: &str| {
        args.get(n)
            .filter(|a| !a.is_empty())
            .cloned()
            .ok_or_else(|| format!("Say {what}."))
    };
    Ok(match verb.as_str() {
        "open" | "go" => Do::Open(need(0, "which address to open")?),
        "" | "read" | "look" => Do::Read(
            args.first()
                .and_then(|n| n.parse::<usize>().ok())
                .unwrap_or(1)
                .clamp(1, 50),
        ),
        "click" | "press" => Do::Click {
            what: need(0, "what to click")?,
            yes: args.get(1).is_some_and(|a| a.eq_ignore_ascii_case("yes")),
        },
        "type" | "fill" | "choose" | "select" => {
            let field = need(0, "which field")?;
            let mut text = args.get(1..).unwrap_or_default().to_vec();
            let enter = text.len() > 1 && text.last().is_some_and(|l| l.eq_ignore_ascii_case("enter"));
            if enter {
                text.pop();
            }
            let text = text.join(" | ");
            if text.is_empty() {
                return Err("Say what to type.".into());
            }
            Do::Type { field, text, enter }
        }
        "scroll" => {
            let words = args.join(" ").to_ascii_lowercase();
            let n = words
                .split_whitespace()
                .find_map(|w| w.parse::<f32>().ok())
                .unwrap_or(1.0)
                .clamp(0.2, 20.0);
            Do::Scroll(if words.contains("up") { -n } else { n })
        }
        "back" => Do::Back,
        "show" => Do::Show,
        "hide" => Do::Hide,
        other => return Err(format!("“{other}” is not a step for a page. Use open, read, click, type, scroll, back, sign in, show or hide.")),
    })
}

/// Which thing on the page is meant: its number from the list, or its words.
fn find(look: &Look, what: &str, fields: bool) -> Option<usize> {
    let w = what
        .trim()
        .trim_matches(['[', ']', '#', '"', '“', '”'])
        .trim();
    if let Ok(n) = w.parse::<usize>() {
        return (n >= 1 && n <= look.items.len()).then(|| n - 1);
    }
    let w = w.to_lowercase();
    if w.is_empty() {
        return None;
    }
    let is_field = |i: &Item| matches!(i.kind.as_str(), "field" | "list" | "password" | "combobox");
    let tries: [&dyn Fn(&str) -> bool; 3] =
        [&|l| l == w, &|l| l.starts_with(&w), &|l| l.contains(&w)];
    tries.iter().find_map(|fits| {
        look.items
            .iter()
            .position(|i| (!fields || is_field(i)) && fits(&i.label.to_lowercase()))
    })
}

/// The step in the words the rules judge: "click | 3" becomes "click | Pay now", and following a
/// link is told apart from pressing a button.
pub fn in_words(target: &str) -> String {
    let (Ok(step), Some(look)) = (parse(target), last()) else {
        return target.to_string();
    };
    match step {
        // Saying yes to a page's question is asked about every time.
        Do::Click { what, yes: true } => {
            let label = find(&look, &what, false).map_or(what, |n| look.items[n].label.clone());
            let asked = look.said.iter().find(|s| s.asks).map_or("", |s| &s.text);
            format!("submit | {label}, and yes to “{asked}”")
        }
        Do::Click { what, .. } => match find(&look, &what, false).map(|n| &look.items[n]) {
            Some(i) if i.kind == "link" => format!("follow | {}", i.label),
            Some(i) => format!("click | {}", i.label),
            None => target.to_string(),
        },
        Do::Type { field, enter, .. } => {
            let label = find(&look, &field, true)
                .map(|n| look.items[n].label.clone())
                .unwrap_or(field);
            // Enter in a search field looks something up; anywhere else it can send something.
            let l = label.to_lowercase();
            let search = ["search", "find", "such", "buscar", "recherch", "تلاش"]
                .iter()
                .any(|w| l.contains(w));
            let verb = if enter && !search { "submit" } else { "type" };
            format!("{verb} | {label}")
        }
        _ => target.to_string(),
    }
}

/// The page as Nexo reads it.
fn describe(l: &Look, part: usize) -> String {
    let mut s = format!("{}\n{}\n", l.title, l.url);
    for m in &l.said {
        s.push_str(&if m.asks {
            format!("The page asked “{}” and got no as the answer. If the user wants yes: TOOL: page click | <the same> | yes\n", m.text)
        } else {
            format!("The page showed a message: “{}”\n", m.text)
        });
    }
    let parts = l.length.div_ceil(PART).max(1);
    if parts > 1 {
        let more = if part < parts {
            format!("; read {} for more", part + 1)
        } else {
            String::new()
        };
        s.push_str(&format!("(text part {part} of {parts}{more})\n"));
    }
    s.push('\n');
    s.push_str(if l.text.trim().is_empty() {
        "(no readable text)"
    } else {
        l.text.trim()
    });
    if !l.items.is_empty() {
        s.push_str("\n\nWhat you can use here:\n");
        for (n, i) in l.items.iter().enumerate() {
            let label = if i.label.is_empty() {
                "(no name)"
            } else {
                &i.label
            };
            s.push_str(&format!("[{}] {} “{label}”", n + 1, i.kind));
            if !i.value.is_empty() {
                s.push_str(&format!(" = {}", i.value));
            }
            if !i.options.is_empty() {
                s.push_str(&format!(" ({})", i.options.join(", ")));
            }
            s.push('\n');
        }
        if l.more > 0 {
            s.push_str(&format!("… and {} more further down\n", l.more));
        }
    }
    if l.scrolled < 100 {
        s.push_str(&format!("(scrolled {} %)\n", l.scrolled));
    }
    s
}

#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WebState {
    pub open: bool,
    pub visible: bool,
    pub url: String,
    pub title: String,
}

#[cfg(not(any(target_os = "android", target_os = "ios")))]
mod window {
    use super::*;
    use serde_json::{json, Value};
    use tauri::webview::{DownloadEvent, NewWindowResponse};
    use tauri::{AppHandle, Manager, WebviewUrl, WebviewWindow, WebviewWindowBuilder};

    use crate::browse::navigation_allowed;
    use crate::context::{resolve_public_host, web_url};
    use crate::AppState;

    fn existing(app: &AppHandle) -> Option<WebviewWindow> {
        app.get_webview_window(LABEL)
    }

    pub fn state(app: &AppHandle) -> WebState {
        let Some(w) = existing(app) else {
            return WebState::default();
        };
        let l = last().unwrap_or_default();
        WebState {
            open: true,
            visible: w.is_visible().unwrap_or(false),
            url: l.url,
            title: l.title,
        }
    }

    fn create(app: &AppHandle, url: reqwest::Url) -> Result<WebviewWindow, String> {
        let again = app.clone();
        let b = WebviewWindowBuilder::new(app, LABEL, WebviewUrl::External(url))
            .title("Nexo's browser")
            .visible(false)
            .focused(false)
            .inner_size(1180.0, 860.0)
            .initialization_script(FIRST)
            .on_navigation(navigation_allowed)
            .on_download(|_, e| !matches!(e, DownloadEvent::Requested { .. }))
            .on_new_window(move |url, _| {
                // Links that want a new window open here instead.
                if navigation_allowed(&url) {
                    let app = again.clone();
                    std::thread::spawn(move || {
                        if let Some(w) = existing(&app) {
                            let _ = w.navigate(url);
                        }
                    });
                }
                NewWindowResponse::Deny
            });
        // Its own cookies and sign-ins, apart from the app's window.
        #[cfg(not(target_os = "macos"))]
        let b = b.data_directory(folder(app)?);
        // macOS 13 has only one lasting store per app: there the browser forgets when it closes,
        // so that signing out never touches the app's own data.
        #[cfg(target_os = "macos")]
        let b = {
            let major = sysinfo::System::os_version()
                .ok()
                .and_then(|v| v.split('.').next()?.parse::<u32>().ok())
                .unwrap_or(0);
            if major >= 14 {
                b.data_store_identifier(*b"nexonic-browser1")
            } else {
                b.incognito(true)
            }
        };
        let w = b
            .build()
            .map_err(|e| format!("Nexo's browser could not open: {e}"))?;
        let mine = w.clone();
        // Closing the window puts it away; the page stays.
        w.on_window_event(move |e| {
            if let tauri::WindowEvent::CloseRequested { api, .. } = e {
                api.prevent_close();
                let _ = mine.hide();
            }
        });
        Ok(w)
    }

    #[cfg(not(target_os = "macos"))]
    fn folder(app: &AppHandle) -> Result<std::path::PathBuf, String> {
        app.path()
            .app_local_data_dir()
            .map(|d| d.join("nexo-browser"))
            .map_err(|e| e.to_string())
    }

    fn script(w: &WebviewWindow, cmd: Value, wait: Duration) -> Result<Value, String> {
        let (tx, rx) = std::sync::mpsc::channel();
        w.eval_with_callback(format!("{}({cmd})", SCRIPT.trim_end()), move |r| {
            let _ = tx.send(r);
        })
        .map_err(|e| e.to_string())?;
        let raw = rx
            .recv_timeout(wait)
            .map_err(|_| "The page did not answer.".to_string())?;
        let v: Value = serde_json::from_str(&raw).map_err(|_| "The page did not answer.")?;
        match v.get("error").and_then(Value::as_str) {
            Some(e) => Err(e.to_string()),
            None => Ok(v),
        }
    }

    /// Waits until the page has loaded and stopped changing.
    fn settle(w: &WebviewWindow) {
        let end = Instant::now() + Duration::from_secs(12);
        let mut before = String::new();
        std::thread::sleep(Duration::from_millis(350));
        while Instant::now() < end {
            let now = script(w, json!({"do": "state"}), Duration::from_secs(4)).unwrap_or_default();
            let mark = now["mark"].as_str().unwrap_or_default().to_string();
            if now["ready"] == true && !mark.is_empty() && mark == before {
                return;
            }
            before = mark;
            std::thread::sleep(Duration::from_millis(300));
        }
    }

    fn look(w: &WebviewWindow, part: usize) -> Result<Look, String> {
        let v = script(
            w,
            json!({"do": "look", "from": (part - 1) * PART}),
            Duration::from_secs(10),
        )?;
        let l: Look = serde_json::from_value(v).map_err(|e| e.to_string())?;
        *LAST.lock().unwrap_or_else(|e| e.into_inner()) = Some(l.clone());
        Ok(l)
    }

    fn sign_in(app: &AppHandle, w: &WebviewWindow) -> Result<String, String> {
        let url = w.url().map_err(|e| e.to_string())?;
        let host = url.host_str().unwrap_or("").to_string();
        if url.scheme() != "https" {
            return Err("Signing in needs a secure page (https).".into());
        }
        let (who, secret) = crate::vault::for_host(&app.state::<AppState>(), &host)?;
        // Some sites ask for the name first and the password on the next page.
        for _ in 0..2 {
            let r = script(
                w,
                json!({"do": "signin", "host": host, "user": who.username, "secret": secret.as_str()}),
                Duration::from_secs(8),
            )?;
            settle(w);
            if r["done"] == true {
                return Ok(format!("Signed in with “{}”.", who.label));
            }
            if w.url().ok().and_then(|u| u.host_str().map(str::to_string)) != Some(host.clone()) {
                return Err(
                    "The site went on to another address. Look at the page and try again.".into(),
                );
            }
        }
        Err("The site did not ask for the password. Show the browser to the user so they can sign in.".into())
    }

    /// Does one step and answers with the page as it is afterwards. Blocking.
    pub fn run(app: &AppHandle, target: &str) -> Result<(String, String), String> {
        // One step at a time.
        static TURN: Mutex<()> = Mutex::new(());
        let _turn = TURN.lock().unwrap_or_else(|e| e.into_inner());
        USED.store(crate::now_secs(), Ordering::Relaxed);
        let step = parse(target)?;
        let mut part = 1;
        let mut said = String::new();
        let w = if let Do::Open(raw) = &step {
            let url = reqwest::Url::parse(&web_url(raw)?).map_err(|e| e.to_string())?;
            resolve_public_host(&url)?;
            match existing(app) {
                Some(w) => {
                    w.navigate(url).map_err(|e| e.to_string())?;
                    w
                }
                None => create(app, url)?,
            }
        } else {
            existing(app).ok_or("No page is open. Start with: TOOL: page open | <address>")?
        };
        // Things are named by the list Nexo saw last.
        let item = |what: &str, fields: bool| {
            let l = last().ok_or("Read the page first.")?;
            let n = find(&l, what, fields).ok_or_else(|| {
                format!(
                    "There is nothing called “{what}” on this page. Use a number from the list."
                )
            })?;
            Ok::<_, String>((n, l.items[n].label.clone()))
        };
        let wait = Duration::from_secs(8);
        match &step {
            Do::Open(_) => {}
            Do::Read(n) => part = *n,
            Do::Click { what, yes } => {
                let (n, label) = item(what, false)?;
                script(
                    &w,
                    json!({"do": "click", "n": n, "label": label, "yes": yes}),
                    wait,
                )?;
                said = format!("Clicked “{label}”.\n\n");
            }
            Do::Type { field, text, enter } => {
                let (n, label) = item(field, true)?;
                script(
                    &w,
                    json!({"do": "type", "n": n, "label": label, "text": text, "enter": enter}),
                    wait,
                )?;
                said = format!("Filled in “{label}”.\n\n");
            }
            Do::Scroll(pages) => {
                script(&w, json!({"do": "scroll", "pages": pages}), wait)?;
            }
            Do::Back => {
                script(&w, json!({"do": "back"}), wait)?;
            }
            Do::SignIn => said = format!("{}\n\n", sign_in(app, &w)?),
            Do::Show => {
                show(app, true)?;
                return Ok((
                    "Nexo's browser".into(),
                    "The browser window is in front of the user now. Wait until they say they are done, then read the page.".into(),
                ));
            }
            Do::Hide => {
                show(app, false)?;
                return Ok(("Nexo's browser".into(), "Put away.".into()));
            }
        }
        settle(&w);
        let l = look(&w, part).map_err(|e| match step {
            Do::Open(_) => {
                "That page did not open. Is the address right, and is this computer online?".into()
            }
            _ => e,
        })?;
        if l.url.starts_with("about:") || l.url.is_empty() {
            return Err("That page did not open.".into());
        }
        let host = reqwest::Url::parse(&l.url)
            .ok()
            .and_then(|u| u.host_str().map(str::to_string))
            .unwrap_or_default();
        Ok((
            format!("Page · {host}"),
            format!("{said}{}", describe(&l, part)),
        ))
    }

    pub fn show(app: &AppHandle, on: bool) -> Result<(), String> {
        let w = existing(app).ok_or("Nexo's browser is not open.")?;
        USED.store(crate::now_secs(), Ordering::Relaxed);
        if on {
            w.show()
                .and_then(|_| w.set_focus())
                .map_err(|e| e.to_string())
        } else {
            w.hide().map_err(|e| e.to_string())
        }
    }

    /// Signs out everywhere in Nexo's browser and forgets where it was.
    pub fn clear(app: &AppHandle) -> Result<(), String> {
        let w = match existing(app) {
            Some(w) => w,
            None => create(app, "https://example.com/".parse().map_err(|_| "address")?)?,
        };
        w.clear_all_browsing_data().map_err(|e| e.to_string())?;
        std::thread::sleep(Duration::from_millis(500));
        w.destroy().map_err(|e| e.to_string())?;
        *LAST.lock().unwrap_or_else(|e| e.into_inner()) = None;
        Ok(())
    }

    /// Closes the browser when it has not been used for a while and nobody is looking at it.
    pub fn tidy(app: &AppHandle) {
        if crate::now_secs().saturating_sub(USED.load(Ordering::Relaxed)) < REST {
            return;
        }
        if let Some(w) = existing(app).filter(|w| !w.is_visible().unwrap_or(true)) {
            let _ = w.destroy();
        }
    }
}

#[cfg(any(target_os = "android", target_os = "ios"))]
mod window {
    use super::*;
    use tauri::AppHandle;

    const NOT_HERE: &str =
        "Nexo's own browser works on computers. Ask Nexo on your computer instead.";

    pub fn state(_: &AppHandle) -> WebState {
        WebState::default()
    }
    pub fn run(_: &AppHandle, _: &str) -> Result<(String, String), String> {
        Err(NOT_HERE.into())
    }
    pub fn show(_: &AppHandle, _: bool) -> Result<(), String> {
        Err(NOT_HERE.into())
    }
    pub fn clear(_: &AppHandle) -> Result<(), String> {
        Err(NOT_HERE.into())
    }
    pub fn tidy(_: &AppHandle) {}
}

pub use window::{run, tidy};

async fn off_thread<T: Send + 'static>(
    f: impl FnOnce() -> Result<T, String> + Send + 'static,
) -> Result<T, String> {
    tauri::async_runtime::spawn_blocking(f)
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn web_state(app: tauri::AppHandle) -> Result<WebState, String> {
    off_thread(move || Ok(window::state(&app))).await
}

/// The user opens an address, shows or hides the browser, or signs it out everywhere.
#[tauri::command]
pub async fn web_control(
    app: tauri::AppHandle,
    what: String,
    url: Option<String>,
) -> Result<WebState, String> {
    off_thread(move || {
        match what.as_str() {
            "open" => {
                run(&app, &format!("open | {}", url.unwrap_or_default()))?;
                window::show(&app, true)?;
            }
            "show" => window::show(&app, true)?,
            "hide" => window::show(&app, false)?,
            "clear" => window::clear(&app)?,
            _ => return Err("Unknown step.".into()),
        }
        Ok(window::state(&app))
    })
    .await
}

#[cfg(test)]
mod tests {
    use super::*;

    fn page() -> Look {
        let i = |kind: &str, label: &str| Item {
            kind: kind.into(),
            label: label.into(),
            ..Default::default()
        };
        Look {
            url: "https://shop.example/cart".into(),
            title: "Cart".into(),
            text: "2 items".into(),
            length: 7,
            scrolled: 40,
            items: vec![
                i("link", "Help"),
                i("button", "Continue and pay"),
                i("field", "Voucher"),
                i("link", "Next page"),
                Item {
                    options: vec!["Lahore".into(), "Karachi".into()],
                    value: "Lahore".into(),
                    ..i("list", "City")
                },
            ],
            more: 3,
            said: vec![],
        }
    }

    #[test]
    fn steps_are_understood_as_models_write_them() {
        let click = |what: &str, yes| Do::Click {
            what: what.into(),
            yes,
        };
        for (t, want) in [
            ("open | example.com", Do::Open("example.com".into())),
            ("open https://a.b/c", Do::Open("https://a.b/c".into())),
            ("read", Do::Read(1)),
            ("read 2", Do::Read(2)),
            ("click | [3]", click("[3]", false)),
            ("click Next page", click("Next page", false)),
            ("click | Delete | yes", click("Delete", true)),
            ("scroll", Do::Scroll(1.0)),
            ("scroll up 2", Do::Scroll(-2.0)),
            ("Sign in", Do::SignIn),
            ("show", Do::Show),
            (
                "type | Search | rent | lahore | enter",
                Do::Type {
                    field: "Search".into(),
                    text: "rent | lahore".into(),
                    enter: true,
                },
            ),
            (
                "type | Key | enter",
                Do::Type {
                    field: "Key".into(),
                    text: "enter".into(),
                    enter: false,
                },
            ),
        ] {
            assert_eq!(parse(t), Ok(want), "{t}");
        }
        for bad in ["open", "click", "type | Name", "dance"] {
            assert!(parse(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn a_number_is_judged_by_what_it_stands_for() {
        let l = page();
        assert_eq!(find(&l, "2", false), Some(1));
        assert_eq!(find(&l, "continue", false), Some(1));
        assert_eq!(find(&l, "voucher", true), Some(2));
        assert_eq!(find(&l, "help", true), None, "a link is no field");
        assert_eq!(find(&l, "9", false), None);
        *LAST.lock().unwrap() = Some(l);
        assert_eq!(in_words("click | 2"), "click | Continue and pay");
        assert_eq!(in_words("click | 4"), "follow | Next page");
        assert_eq!(in_words("read"), "read");
        assert_eq!(in_words("type | 3 | SAVE10"), "type | Voucher");
        assert_eq!(in_words("type | 3 | SAVE10 | enter"), "submit | Voucher");
        assert_eq!(in_words("type | Search | tea | enter"), "type | Search");
    }

    #[test]
    fn the_page_reads_as_a_list() {
        let mut asked = page();
        asked.said = vec![Said {
            asks: true,
            text: "Really delete?".into(),
        }];
        let s = describe(&asked, 1);
        assert!(s.contains("asked “Really delete?” and got no"));
        let s = describe(&page(), 1);
        assert!(s.contains("[2] button “Continue and pay”"));
        assert!(s.contains("[5] list “City” = Lahore (Lahore, Karachi)"));
        assert!(s.contains("and 3 more") && s.contains("scrolled 40 %"));
    }
}
