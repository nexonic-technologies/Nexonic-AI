//! Working inside your real browser and documents (M106, macOS).
//!
//! - `TOOL: browser read` — URL, title and text of the open tab in your browser
//!   (Safari, Chrome, Arc, Brave or Edge, whichever is running).
//! - `TOOL: browser open | <https://…>` — opens it in a new tab there.
//! - `TOOL: browser click | <visible text>` — clicks the link or button with that text.
//! - `TOOL: browser fill | <field label or placeholder> | <text>` — types into a form field.
//! - `TOOL: document read` — the text of the open Word, Pages or TextEdit document.
//! - `TOOL: document replace | <old text> | <new text>` — replaces text in it
//!   (Word keeps formatting; Pages and TextEdit get plain text).
//! - `TOOL: sheet read | <A1:D20>` — cell values from Excel or Numbers.
//! - `TOOL: sheet set | <B2> | <value>` — sets one cell.
//!
//! Every value reaches the script through an environment variable, never spliced
//! into AppleScript; page scripts get their arguments as a JSON literal. Reading
//! runs on its own; changes go through Auto-review (they ask unless a rule allows).

#[cfg(target_os = "macos")]
use std::process::Command;

#[cfg(any(test, target_os = "macos"))]
const BROWSERS: &[&str] = &[
    "Google Chrome",
    "Safari",
    "Arc",
    "Brave Browser",
    "Microsoft Edge",
];

/// Splits `click | Sign in` into ("click", ["Sign in"]).
pub fn split(target: &str) -> (String, Vec<String>) {
    let mut parts = target.split('|').map(|p| p.trim().to_string());
    let verb = parts.next().unwrap_or_default().to_lowercase();
    (verb, parts.filter(|p| !p.is_empty()).collect())
}

/// Page script for a browser verb, with its arguments as a JSON literal.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub fn page_script(verb: &str, args: &[String]) -> Result<String, String> {
    // Without a name the first link or field of the page would match.
    if matches!(verb, "click" | "fill") && args.is_empty() {
        return Err(format!(
            "Say what to {verb}, e.g. `browser {verb} | {}`.",
            if verb == "click" {
                "Next page"
            } else {
                "Search | red shoes"
            }
        ));
    }
    let a = serde_json::to_string(args).map_err(|e| e.to_string())?;
    let body = match verb {
        "read" => "return JSON.stringify({url: location.href, title: document.title, text: (document.body ? document.body.innerText : '').slice(0, 20000)});",
        "click" => r#"
const want = (a[0] || '').trim().toLowerCase();
const els = Array.from(document.querySelectorAll('a,button,[role=button],[role=link],[role=tab],[role=menuitem],input[type=submit],input[type=button],summary,label'));
const name = (e) => ((e.innerText || e.value || e.getAttribute('aria-label') || e.title || '') + '').trim().replace(/\s+/g, ' ');
const vis = (e) => { const r = e.getBoundingClientRect(); return r.width > 0 && r.height > 0; };
let el = els.find((e) => vis(e) && name(e).toLowerCase() === want) || els.find((e) => vis(e) && name(e).toLowerCase().includes(want));
if (!el) return JSON.stringify({ok: false, msg: 'Nothing called "' + a[0] + '" on this page.'});
el.scrollIntoView({block: 'center'}); el.click();
return JSON.stringify({ok: true, msg: 'Clicked "' + name(el).slice(0, 80) + '"'});"#,
        "fill" => r#"
const want = (a[0] || '').trim().toLowerCase(); const value = a[1] || '';
const fields = Array.from(document.querySelectorAll('input:not([type=hidden]):not([type=password]),textarea,[contenteditable=true]'));
const labelOf = (e) => {
  const l = (e.id && document.querySelector('label[for="' + CSS.escape(e.id) + '"]')) || e.closest('label');
  return [l ? l.innerText : '', e.getAttribute('aria-label'), e.placeholder, e.name, e.title].filter(Boolean).join(' ').trim().toLowerCase();
};
const el = fields.find((e) => labelOf(e) === want) || fields.find((e) => labelOf(e).includes(want));
if (!el) return JSON.stringify({ok: false, msg: 'No field called "' + a[0] + '" on this page.'});
el.focus();
if (el.isContentEditable) { el.textContent = value; } else {
  const proto = el.tagName === 'TEXTAREA' ? HTMLTextAreaElement.prototype : HTMLInputElement.prototype;
  Object.getOwnPropertyDescriptor(proto, 'value').set.call(el, value);
}
el.dispatchEvent(new Event('input', {bubbles: true})); el.dispatchEvent(new Event('change', {bubbles: true}));
return JSON.stringify({ok: true, msg: 'Filled "' + a[0] + '"'});"#,
        other => return Err(format!("Unknown browser step: {other}. Use read, open, click or fill.")),
    };
    Ok(format!("(function(a){{{body}}})({a})"))
}

/// The first value in a `sheet read` answer (`"x"`, `42` or `[["x"]]`) as text.
pub fn first_value(json: &str) -> String {
    fn first(v: &serde_json::Value) -> String {
        match v {
            serde_json::Value::Array(a) => a.first().map(first).unwrap_or_default(),
            serde_json::Value::String(s) => s.clone(),
            serde_json::Value::Null => String::new(),
            other => other.to_string(),
        }
    }
    serde_json::from_str::<serde_json::Value>(json.trim())
        .map(|v| first(&v))
        .unwrap_or_default()
}

/// Excel/Numbers cell or range like `B2` or `A1:D20`.
pub fn valid_range(r: &str) -> bool {
    let ok = |c: &str| {
        let letters = c.chars().take_while(|ch| ch.is_ascii_alphabetic()).count();
        let digits = &c[letters..];
        (1..=3).contains(&letters)
            && !digits.is_empty()
            && digits.len() <= 7
            && digits.chars().all(|d| d.is_ascii_digit())
    };
    let r = r.trim();
    match r.split_once(':') {
        Some((a, b)) => ok(a) && ok(b),
        None => ok(r),
    }
}

#[cfg(target_os = "macos")]
fn jxa(script: &str, env: &[(&str, &str)]) -> Result<String, String> {
    let mut cmd = Command::new("osascript");
    cmd.args(["-l", "JavaScript", "-e", script]);
    for (k, v) in env {
        cmd.env(k, v);
    }
    let out = cmd
        .output()
        .map_err(|e| format!("Could not run the automation: {e}"))?;
    if out.status.success() {
        Ok(String::from_utf8_lossy(&out.stdout).trim().to_string())
    } else {
        let err = String::from_utf8_lossy(&out.stderr).trim().to_string();
        Err(if err.contains("-1743") || err.contains("Not authorized") {
            "macOS asked whether Nexonic AI may control that app: allow it in System Settings › Privacy & Security › Automation.".into()
        } else if err.contains("JavaScript")
            && (err.contains("Apple Events") || err.contains("turned off"))
        {
            "Turn on “Allow JavaScript from Apple Events” in the browser (Safari: Develop menu; Chrome: View › Developer).".into()
        } else if err.is_empty() {
            "The app did not answer.".into()
        } else {
            format!("The app said: {}", err.lines().last().unwrap_or(&err))
        })
    }
}

/// JXA prelude: `env(name)` reads an environment variable.
#[cfg(target_os = "macos")]
const ENV_JS: &str = "ObjC.import('Foundation'); const env = (k) => { const v = $.NSProcessInfo.processInfo.environment.objectForKey(k); return v ? v.js : ''; };\n";

#[cfg(target_os = "macos")]
fn running_browser() -> Result<String, String> {
    let list = serde_json::to_string(BROWSERS).map_err(|e| e.to_string())?;
    let script = format!("const se = Application('System Events'); const names = {list}; names.find((n) => se.processes.whose({{name: n}}).length > 0) || ''");
    let name = jxa(&script, &[])?;
    if name.is_empty() {
        Err("No supported browser is open (Safari, Chrome, Arc, Brave or Edge).".into())
    } else {
        Ok(name)
    }
}

/// `TOOL: browser …` → (title, content).
pub fn browser(target: &str) -> Result<(String, String), String> {
    let (verb, args) = split(target);
    #[cfg(target_os = "macos")]
    {
        let app = running_browser()?;
        if verb == "open" {
            let url = crate::computer::web_link(args.first().map(String::as_str).unwrap_or(""))?;
            let script = format!(
                "{ENV_JS}const b = Application(env('NEXO_APP')); b.activate(); const u = env('NEXO_URL');
                 if (env('NEXO_APP') === 'Safari') {{ const w = b.windows[0]; const t = b.Tab({{url: u}}); w.tabs.push(t); w.currentTab = t; }}
                 else {{ const w = b.windows[0]; w.tabs.push(b.Tab({{url: u}})); }} 'ok'"
            );
            jxa(
                &script,
                &[("NEXO_APP", app.as_str()), ("NEXO_URL", url.as_str())],
            )?;
            return Ok((
                format!("{app} · opened"),
                format!("Opened {url} in a new {app} tab."),
            ));
        }
        let page = page_script(&verb, &args)?;
        let script = format!(
            "{ENV_JS}const n = env('NEXO_APP'); const b = Application(n); const js = env('NEXO_JS');
             n === 'Safari' ? b.doJavaScript(js, {{in: b.windows[0].currentTab}}) : b.windows[0].activeTab.execute({{javascript: js}})"
        );
        let out = jxa(
            &script,
            &[("NEXO_APP", app.as_str()), ("NEXO_JS", page.as_str())],
        )?;
        let v: serde_json::Value =
            serde_json::from_str(&out).map_err(|_| "The page gave no answer.".to_string())?;
        if verb == "read" {
            let title = v["title"].as_str().unwrap_or("");
            let url = v["url"].as_str().unwrap_or("");
            return Ok((
                format!("{app} · {}", if title.is_empty() { url } else { title }),
                format!("{url}\n\n{}", v["text"].as_str().unwrap_or("")),
            ));
        }
        let msg = v["msg"].as_str().unwrap_or("Done").to_string();
        if v["ok"].as_bool() == Some(true) {
            Ok((format!("{app} · {verb}"), msg))
        } else {
            Err(msg)
        }
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = (verb, args);
        Err(
            "Working inside your browser is on macOS for now; use Watch mode or browse here."
                .into(),
        )
    }
}

/// `TOOL: document …` → (title, content).
pub fn document(target: &str) -> Result<(String, String), String> {
    let (verb, args) = split(target);
    #[cfg(target_os = "macos")]
    {
        let (old, new) = match verb.as_str() {
            "read" => (String::new(), String::new()),
            "replace" if args.len() == 2 && !args[0].is_empty() => {
                (args[0].clone(), args[1].clone())
            }
            "replace" => {
                return Err("Write it as: document replace | <old text> | <new text>".into())
            }
            other => {
                return Err(format!(
                    "Unknown document step: {other}. Use read or replace."
                ))
            }
        };
        let script = format!(
            "{ENV_JS}const se = Application('System Events');
             const app = ['Microsoft Word', 'Pages', 'TextEdit'].find((n) => se.processes.whose({{name: n}}).length > 0);
             if (!app) throw new Error('No Word, Pages or TextEdit document is open.');
             const verb = env('NEXO_VERB'), oldT = env('NEXO_OLD'), newT = env('NEXO_NEW');
             let text = '', did = '';
             if (app === 'Microsoft Word') {{
               const w = Application('Microsoft Word'); const d = w.activeDocument;
               if (verb === 'read') text = d.textObject.content();
               else {{
                 const before = d.textObject.content();
                 if (!before.includes(oldT)) throw new Error('That text is not in the document.');
                 const f = d.textObject.findObject; f.clearFormatting(); f.replacement.clearFormatting();
                 w.executeFind(f, {{findText: oldT, replaceWith: newT, replace: 'replace all', matchCase: true}});
                 did = 'Replaced in ' + d.name();
               }}
             }} else if (app === 'Pages') {{
               const d = Application('Pages').documents[0];
               text = d.bodyText();
               if (verb !== 'read') {{ if (!text.includes(oldT)) throw new Error('That text is not in the document.'); d.bodyText = text.split(oldT).join(newT); did = 'Replaced in ' + d.name(); }}
             }} else {{
               const d = Application('TextEdit').documents[0];
               text = d.text();
               if (verb !== 'read') {{ if (!text.includes(oldT)) throw new Error('That text is not in the document.'); d.text = text.split(oldT).join(newT); did = 'Replaced in ' + d.name(); }}
             }}
             JSON.stringify({{app: app, text: String(text).slice(0, 30000), did: did}})"
        );
        let out = jxa(
            &script,
            &[
                ("NEXO_VERB", verb.as_str()),
                ("NEXO_OLD", old.as_str()),
                ("NEXO_NEW", new.as_str()),
            ],
        )?;
        let v: serde_json::Value =
            serde_json::from_str(&out).map_err(|_| "The document gave no answer.".to_string())?;
        let app = v["app"].as_str().unwrap_or("Document");
        if verb == "read" {
            Ok((
                format!("{app} · document"),
                v["text"].as_str().unwrap_or("").to_string(),
            ))
        } else {
            Ok((
                format!("{app} · replaced"),
                format!(
                    "{} “{}” → “{}”.",
                    v["did"].as_str().unwrap_or("Replaced"),
                    old,
                    new
                ),
            ))
        }
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = (verb, args);
        Err("Editing Word, Pages or TextEdit documents directly is on macOS for now.".into())
    }
}

/// `TOOL: sheet …` → (title, content).
pub fn sheet(target: &str) -> Result<(String, String), String> {
    let (verb, args) = split(target);
    let range = args.first().cloned().unwrap_or_default();
    if !valid_range(&range) {
        return Err("Give a cell or range like B2 or A1:D20.".into());
    }
    let value = match verb.as_str() {
        "read" => String::new(),
        "set" if range.contains(':') => return Err("Set one cell at a time, like B2.".into()),
        "set" => args
            .get(1)
            .cloned()
            .ok_or("Write it as: sheet set | B2 | <value>")?,
        other => return Err(format!("Unknown sheet step: {other}. Use read or set.")),
    };
    #[cfg(target_os = "macos")]
    {
        let script = format!(
            "{ENV_JS}const se = Application('System Events');
             const app = ['Microsoft Excel', 'Numbers'].find((n) => se.processes.whose({{name: n}}).length > 0);
             if (!app) throw new Error('No Excel or Numbers spreadsheet is open.');
             const verb = env('NEXO_VERB'), range = env('NEXO_RANGE'), val = env('NEXO_VALUE');
             let out = '';
             if (app === 'Microsoft Excel') {{
               const x = Application('Microsoft Excel'); const r = x.activeSheet.ranges[range];
               if (verb === 'read') out = JSON.stringify(r.value()); else {{ r.value = val; out = 'Set ' + range; }}
             }} else {{
               const t = Application('Numbers').documents[0].activeSheet.tables[0];
               if (verb === 'read') out = JSON.stringify(t.ranges[range].cells.value()); else {{ t.cells[range].value = val; out = 'Set ' + range; }}
             }}
             JSON.stringify({{app: app, out: out}})"
        );
        let out = jxa(
            &script,
            &[
                ("NEXO_VERB", verb.as_str()),
                ("NEXO_RANGE", range.as_str()),
                ("NEXO_VALUE", value.as_str()),
            ],
        )?;
        let v: serde_json::Value = serde_json::from_str(&out)
            .map_err(|_| "The spreadsheet gave no answer.".to_string())?;
        let app = v["app"].as_str().unwrap_or("Sheet");
        let body = v["out"].as_str().unwrap_or("").to_string();
        Ok((
            format!("{app} · {verb} {range}"),
            if verb == "set" {
                format!("{body} to “{value}”.")
            } else {
                body
            },
        ))
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = value;
        Err("Working in Excel or Numbers directly is on macOS for now.".into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splits_targets() {
        assert_eq!(
            split("Fill | Email | me@x.com"),
            (
                "fill".to_string(),
                vec!["Email".to_string(), "me@x.com".to_string()]
            )
        );
        assert_eq!(split("read"), ("read".to_string(), vec![]));
    }

    #[test]
    fn page_scripts_carry_arguments_as_json() {
        let js = page_script("click", &["Sign \"in\"');alert(1)//".into()]).unwrap();
        assert!(js.starts_with("(function(a){"));
        assert!(js.ends_with(r#"})(["Sign \"in\"');alert(1)//"])"#));
        assert!(page_script("delete", &[]).is_err());
        assert!(BROWSERS.contains(&"Safari"));
    }

    #[test]
    fn reads_the_first_cell_value() {
        assert_eq!(first_value("\"old\""), "old");
        assert_eq!(first_value("[[\"a\",\"b\"]]"), "a");
        assert_eq!(first_value("42"), "42");
        assert_eq!(first_value("null"), "");
    }

    #[test]
    fn checks_ranges() {
        assert!(valid_range("B2"));
        assert!(valid_range("A1:D20"));
        assert!(valid_range("AA10"));
        assert!(!valid_range("2B"));
        assert!(!valid_range("A1;rm"));
        assert!(sheet("set | A1:B2 | x").is_err());
    }
}
