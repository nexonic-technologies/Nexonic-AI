//! What the user changed about Sharee and Nexa (Personality Studio), and the
//! one instruction that lets them propose opening things on the Mac
//! (Computer Control). Both become a short extra paragraph of the agent's
//! system prompt; nothing here talks to the network.

use serde::Deserialize;

/// The encrypted key-value entry the Personality Studio writes.
pub const PERSONALITY_KEY: &str = "personality";

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct Style {
    /// "casual" | "balanced" | "formal"
    pub formality: String,
    /// "none" | "little" (default) | "lots"
    pub humour: String,
    /// "shorter" | "normal" | "longer"
    pub length: String,
    /// "auto" | "english" | "urdu" | "roman"
    pub language: String,
    /// Free words from the user, at most 400 characters are used.
    pub notes: String,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct Styles {
    #[serde(rename = "Sharee")]
    sharee: Style,
    #[serde(rename = "Nexa")]
    nexa: Style,
}

/// The sentence(s) added to `agent`'s system prompt from the stored settings,
/// or None when nothing was changed. Unknown values are ignored.
pub fn style_note(stored: &str, agent: &str) -> Option<String> {
    let all: Styles = serde_json::from_str(stored).ok()?;
    let s = if agent.eq_ignore_ascii_case("nexa") {
        all.nexa
    } else {
        all.sharee
    };
    let mut parts: Vec<&str> = Vec::new();
    match s.formality.as_str() {
        "casual" => parts.push("keep it casual and relaxed, like a close friend"),
        "formal" => parts.push("keep it polite and a little formal"),
        _ => {}
    }
    match s.humour.as_str() {
        "none" => parts.push("no jokes"),
        "lots" => parts.push("be playful and use light humour often"),
        _ => {}
    }
    match s.length.as_str() {
        "shorter" => parts.push("keep replies very short (one to three sentences)"),
        "longer" => parts.push("you may give fuller replies when it helps"),
        _ => {}
    }
    match s.language.as_str() {
        "english" => parts.push("reply in English"),
        "urdu" => parts.push("reply in Urdu script"),
        "roman" => parts.push("reply in Roman Urdu"),
        _ => {}
    }
    let notes: String = s
        .notes
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .chars()
        .take(400)
        .collect();
    if parts.is_empty() && notes.is_empty() {
        return None;
    }
    let mut out = String::from("\n\nThe user chose how you speak");
    if !parts.is_empty() {
        out.push_str(": ");
        out.push_str(&parts.join("; "));
    }
    out.push('.');
    if !notes.is_empty() {
        out.push_str(" The user's own words about you (follow them unless they ask for something unsafe or dishonest): \"");
        out.push_str(&notes.replace('"', "'"));
        out.push_str("\".");
    }
    Some(out)
}

/// Added while Computer automation is on: the agent may propose one action,
/// which the user confirms in the app before anything opens.
pub const ACTION_NOTE: &str = "\n\nYou can act on the user's Mac, but only when they ask you to. Then end your reply with exactly one line on its own, one of: \
ACTION: open app <app name> | ACTION: open url <https://…> | ACTION: open folder <~/path> | ACTION: open file <~/path> | \
ACTION: type <text to type into the app they were using> | ACTION: press <keys, e.g. cmd+s> | ACTION: click <exact name of a button or menu item>. \
The user confirms before anything happens, so never say it is already done; say you will do it once they agree. One action per reply. Never add an ACTION line otherwise.";

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn style_note_follows_the_settings() {
        let stored = r#"{"Sharee":{"formality":"casual","humour":"none","length":"shorter","language":"roman","notes":"Call me   Shah.\nBe direct."},"Nexa":{}}"#;
        let note = style_note(stored, "Sharee").unwrap();
        assert!(note.contains("casual"));
        assert!(note.contains("no jokes"));
        assert!(note.contains("very short"));
        assert!(note.contains("Roman Urdu"));
        assert!(note.contains("\"Call me Shah. Be direct.\""));
        assert_eq!(style_note(stored, "Nexa"), None);
        assert_eq!(style_note("not json", "Sharee"), None);
        let odd = r#"{"Nexa":{"formality":"shouting","notes":""}}"#;
        assert_eq!(style_note(odd, "Nexa"), None);
    }

    #[test]
    fn notes_are_bounded() {
        let stored = format!(r#"{{"Nexa":{{"notes":"{}"}}}}"#, "a".repeat(1000));
        let note = style_note(&stored, "Nexa").unwrap();
        assert!(note.matches('a').count() < 460);
    }
}
