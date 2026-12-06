//! M89: read JavaScript-heavy websites with a hidden in-app browser window.
//!
//! Many sites render their content with JavaScript, so a plain HTTP fetch returns
//! an empty shell. `browse_page` opens the public page in an invisible webview,
//! waits for it to render, and reads `document.body.innerText`.
//!
//! Safety:
//! - only public http(s) pages (same `web_url` + DNS checks as `fetch_web`);
//!   every later navigation (redirects, scripts) must stay on public hosts too;
//! - the window has **no** Tauri capability (`capabilities/default.json` only lists
//!   `main` and `ambient`), so the page can never call app commands;
//! - the text comes back through a navigation to the private
//!   `nexonic-extract://` scheme that is intercepted and cancelled here, and the
//!   window is always closed afterwards (also on timeout).

// Android/iOS use the plain page reader, so the hidden-window helpers below are
// only compiled into desktop builds (and tests).
#![cfg_attr(
    any(target_os = "android", target_os = "ios"),
    allow(dead_code, unused_imports)
)]

use crate::context::{is_public_host, resolve_public_host, web_url, ContextText};

/// How much page text is kept.
pub const MAX_PAGE_CHARS: usize = 40_000;

/// Scheme the extraction script navigates to; never loaded, only intercepted.
const EXTRACT_SCHEME: &str = "nexonic-extract";

/// Runs inside the page once it has loaded: waits for client-side rendering, then
/// hands title + visible text back by navigating to `nexonic-extract://`.
pub const EXTRACT_JS: &str = r#"(function () {
  if (window.__nexoExtract) return;
  window.__nexoExtract = true;
  setTimeout(function () {
    var text = "";
    try {
      var body = document.body ? document.body.innerText : "";
      text = (document.title || "") + "\n\n" + body;
      text = text.replace(/\n{3,}/g, "\n\n").slice(0, 40000);
    } catch (e) {
      text = "";
    }
    var data = JSON.stringify({ u: String(location.href), t: text });
    location.href = "nexonic-extract://page/?d=" + encodeURIComponent(data);
  }, 2200);
})();"#;

#[derive(Debug, serde::Deserialize)]
struct Extracted {
    u: String,
    t: String,
}

/// Decodes the payload of an intercepted `nexonic-extract://page/?d=…` URL.
pub fn parse_extract_url(url: &reqwest::Url) -> Option<(String, String)> {
    if url.scheme() != EXTRACT_SCHEME {
        return None;
    }
    let raw = url
        .query_pairs()
        .find(|(k, _)| k == "d")
        .map(|(_, v)| v.into_owned())?;
    let ex: Extracted = serde_json::from_str(&raw).ok()?;
    Some((ex.u, ex.t.chars().take(MAX_PAGE_CHARS).collect()))
}

/// Navigation policy for the hidden window: public http(s) pages only.
pub fn navigation_allowed(url: &reqwest::Url) -> bool {
    matches!(url.scheme(), "http" | "https")
        && url.username().is_empty()
        && url.password().is_none()
        && url.host_str().is_some_and(is_public_host)
}

/// Turns the extracted text into tool context.
pub fn to_context(final_url: &str, text: String) -> ContextText {
    let clean = text.trim().to_string();
    let truncated = clean.chars().count() >= MAX_PAGE_CHARS;
    let host = reqwest::Url::parse(final_url)
        .ok()
        .and_then(|u| u.host_str().map(str::to_string))
        .unwrap_or_else(|| final_url.to_string());
    ContextText {
        label: format!("Browser · {host}"),
        text: if clean.is_empty() {
            "The page loaded but showed no readable text.".into()
        } else {
            clean
        },
        truncated,
        preview: None,
    }
}

#[cfg(not(any(target_os = "android", target_os = "ios")))]
pub async fn browse_page(app: &tauri::AppHandle, raw_url: &str) -> Result<ContextText, String> {
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::sync::mpsc::sync_channel;
    use std::time::Duration;
    use tauri::webview::PageLoadEvent;
    use tauri::{WebviewUrl, WebviewWindowBuilder};

    static NEXT: AtomicU64 = AtomicU64::new(1);

    let url = reqwest::Url::parse(&web_url(raw_url)?).map_err(|e| e.to_string())?;
    {
        let check = url.clone();
        tauri::async_runtime::spawn_blocking(move || resolve_public_host(&check))
            .await
            .map_err(|e| e.to_string())??;
    }

    let label = format!("nexo-browse-{}", NEXT.fetch_add(1, Ordering::Relaxed));
    let (tx, rx) = sync_channel::<(String, String)>(1);
    let window = WebviewWindowBuilder::new(app, &label, WebviewUrl::External(url.clone()))
        .title("Nexo browser")
        .visible(false)
        .focused(false)
        .skip_taskbar(true)
        .inner_size(1280.0, 900.0)
        .on_navigation(move |next| {
            if let Some(found) = parse_extract_url(next) {
                let _ = tx.try_send(found);
                return false;
            }
            navigation_allowed(next)
        })
        .on_page_load(|webview, payload| {
            if matches!(payload.event(), PageLoadEvent::Finished) {
                let _ = webview.eval(EXTRACT_JS);
            }
        })
        .build()
        .map_err(|e| format!("Could not open the in-app browser: {e}"))?;

    let got =
        tauri::async_runtime::spawn_blocking(move || rx.recv_timeout(Duration::from_secs(30)))
            .await
            .map_err(|e| e.to_string())?;
    let _ = window.destroy();
    match got {
        Ok((final_url, text)) => Ok(to_context(&final_url, text)),
        Err(_) => Err("The page took too long to load in the in-app browser.".into()),
    }
}

#[cfg(any(target_os = "android", target_os = "ios"))]
pub async fn browse_page(_app: &tauri::AppHandle, raw_url: &str) -> Result<ContextText, String> {
    // One webview per app on mobile: fall back to the plain page reader.
    crate::context::fetch_website_text(raw_url).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_only_the_private_extract_scheme() {
        let data =
            serde_json::json!({ "u": "https://example.com/a", "t": "Hello\n\nWorld" }).to_string();
        let mut url = reqwest::Url::parse("nexonic-extract://page/").unwrap();
        url.query_pairs_mut().append_pair("d", &data);
        assert_eq!(
            parse_extract_url(&url),
            Some(("https://example.com/a".into(), "Hello\n\nWorld".into()))
        );
        let web =
            reqwest::Url::parse("https://evil.test/?d=%7B%22u%22%3A%22x%22%2C%22t%22%3A%22y%22%7D")
                .unwrap();
        assert_eq!(parse_extract_url(&web), None);
        let junk = reqwest::Url::parse("nexonic-extract://page/?d=not-json").unwrap();
        assert_eq!(parse_extract_url(&junk), None);
    }

    #[test]
    fn hidden_window_only_navigates_to_public_web_pages() {
        let ok = |s: &str| navigation_allowed(&reqwest::Url::parse(s).unwrap());
        assert!(ok("https://example.com/page"));
        assert!(ok("http://news.example.org/"));
        assert!(!ok("http://127.0.0.1:8080/"));
        assert!(!ok("http://localhost/admin"));
        assert!(!ok("http://192.168.1.1/"));
        assert!(!ok("file:///etc/passwd"));
        assert!(!ok("tauri://localhost/index.html"));
        assert!(!ok("https://user:pass@example.com/"));
    }

    #[test]
    fn extract_script_targets_the_intercepted_scheme() {
        assert!(EXTRACT_JS.contains("nexonic-extract://page/?d="));
        assert!(EXTRACT_JS.contains(&MAX_PAGE_CHARS.to_string()));
    }

    #[test]
    fn context_labels_the_host_and_handles_empty_pages() {
        let c = to_context("https://shop.example.com/x", "  Price: $20  ".into());
        assert_eq!(c.label, "Browser · shop.example.com");
        assert_eq!(c.text, "Price: $20");
        assert!(!c.truncated);
        assert!(to_context("https://a.example/", String::new())
            .text
            .contains("no readable text"));
    }
}
