//! Custom Rules & Preflight Auto-Review for Nexo (Phase L / M68).
//!
//! Lets the user define natural-language boundaries and per-action rules with
//! four authority tiers (`auto`, `preauthorized`, `ask`, `never`) stored encrypted
//! in SQLite (`rules.custom`). Every rule is evaluated by [`evaluate_preflight`]
//! alongside `nexonic_permissions::evaluate_authority`, which guarantees two
//! hard safety invariants that custom rules can never weaken:
//! 1. Background monitoring & proactive scans stay strictly read-only.
//! 2. High-impact actions (credentials, permanent deletes, financial/external)
//!    always require explicit user confirmation unless denied outright.

use nexonic_memory_engine::persist::PersistentMemory;
use nexonic_permissions::{
    evaluate_authority, ActionCategory, Actor, AuthorityTier, Decision, ExecutionMode,
    HighImpactAction, Permissions, RuleOutcome,
};
use serde::{Deserialize, Serialize};
use tauri::State;

use crate::learn::store_kv;
use crate::AppState;

pub const RULES_KEY: &str = "rules.custom";
const MAX_RULES: usize = 40;
const MAX_NOTES_CHARS: usize = 600;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CustomRule {
    pub id: String,
    pub title: String,
    pub target_kind: String,
    pub pattern: String,
    pub tier: String,
    pub enabled: bool,
    pub created_at: u64,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct CustomRulesState {
    pub rules: Vec<CustomRule>,
    pub notes: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AutoReviewVerdict {
    pub verdict: String,
    pub tier: String,
    pub read_only: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rule_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rule_title: Option<String>,
    pub reason: String,
    /// Payments, deletion, credentials, permission changes or outside messages:
    /// always confirmed by the user, even in Watch mode (M91).
    #[serde(default)]
    pub high_impact: bool,
}

fn clean_inline(raw: &str) -> String {
    raw.split_whitespace().collect::<Vec<_>>().join(" ")
}

pub fn normalize_tier(raw: &str) -> Result<&'static str, String> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "auto" | "auto_run" | "autorun" => Ok("auto"),
        "preauthorized" | "pre_authorized" | "prompt" => Ok("preauthorized"),
        "ask" | "ask_every_time" => Ok("ask"),
        "never" | "never_allow" | "block" => Ok("never"),
        other => Err(format!("Unsupported authority tier: {other}")),
    }
}

pub fn normalize_target_kind(raw: &str) -> Result<&'static str, String> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "all" | "*" | "" => Ok("all"),
        "read_file" | "list_folder" | "find_file" | "fetch_web" | "web_search" | "web_find"
        | "browse_web" | "calendar" | "see_screen" | "screen_ui" | "camera_detect"
        | "send_email" | "system_setting" | "file_op" | "clipboard" | "action" | "background"
        | "search_files" | "research" | "browser" | "document" | "sheet" | "mcp" | "undo"
        | "show" | "email" | "page" | "goal" | "remind" | "schedule" | "reminders" | "watch" => {
            Ok(match raw.trim().to_ascii_lowercase().as_str() {
                "read_file" => "read_file",
                "list_folder" => "list_folder",
                "find_file" => "find_file",
                "fetch_web" => "fetch_web",
                "web_search" => "web_search",
                "web_find" => "web_find",
                "browse_web" => "browse_web",
                "calendar" => "calendar",
                "see_screen" => "see_screen",
                "screen_ui" => "screen_ui",
                "camera_detect" => "camera_detect",
                "send_email" => "send_email",
                "system_setting" => "system_setting",
                "file_op" => "file_op",
                "clipboard" => "clipboard",
                "action" => "action",
                "search_files" => "search_files",
                "research" => "research",
                "browser" => "browser",
                "document" => "document",
                "sheet" => "sheet",
                "mcp" => "mcp",
                "undo" => "undo",
                "show" => "show",
                "email" => "email",
                "page" => "page",
                "goal" => "goal",
                "remind" => "remind",
                "schedule" => "schedule",
                "reminders" => "reminders",
                "watch" => "watch",
                _ => "background",
            })
        }
        other => Err(format!("Unsupported rule target kind: {other}")),
    }
}

fn to_authority_tier(raw: &str) -> AuthorityTier {
    match raw {
        "auto" => AuthorityTier::AutoRun,
        "preauthorized" => AuthorityTier::PreAuthorized,
        "never" => AuthorityTier::NeverAllow,
        _ => AuthorityTier::AskEveryTime,
    }
}

fn tier_label(t: AuthorityTier) -> &'static str {
    match t {
        AuthorityTier::AutoRun => "auto",
        AuthorityTier::PreAuthorized => "preauthorized",
        AuthorityTier::AskEveryTime => "ask",
        AuthorityTier::NeverAllow => "never",
    }
}

/// M109: true when a step only looks or reads (Perception), not changes.
pub(crate) fn is_read_only(kind: &str, target: &str) -> bool {
    classify_action(kind, target) == ActionCategory::ReadOnly
}

fn classify_action(kind: &str, target: &str) -> ActionCategory {
    let lower_k = kind.trim().to_ascii_lowercase();
    let lower_t = target.trim().to_ascii_lowercase();
    let combined = format!("{lower_k} {lower_t}");

    const CREDENTIAL_CUES: &[&str] = &[
        "password",
        "keychain",
        ".ssh",
        "id_rsa",
        "credential",
        "api_key",
        "api key",
        "apikey",
        "private key",
    ];
    // Whole words: "secretary" is not a secret and "alarm clock" does not run `rm`.
    const CREDENTIAL_WORDS: &[&str] = &["token", "tokens", "secret", "secrets"];
    const DELETE_WORDS: &[&str] = &[
        "rm", "rmdir", "delete", "deletes", "deleting", "erase", "erases", "erasing", "wipe",
        "wipes", "wiping", "unlink", "purge", "purges", "purging",
    ];
    const FINANCE_WORDS: &[&str] = &[
        "checkout",
        "purchase",
        "purchases",
        "payment",
        "payments",
        "wire",
        "transfer",
        "transfers",
        "billing",
    ];
    const EXTERNAL_WORDS: &[&str] = &["slack", "teams", "webhook", "webhooks"];
    const EXTERNAL_CUES: &[&str] = &["send email", "post external"];
    let all_words: Vec<&str> = combined
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .collect();
    let says = |list: &[&str]| all_words.iter().any(|w| list.contains(w));
    let names_credentials =
        CREDENTIAL_CUES.iter().any(|c| combined.contains(c)) || says(CREDENTIAL_WORDS);

    // Looking something up never deletes, pays or sends, whatever the words are
    // ("how do I delete a page"). Opening something that names credentials still asks.
    match lower_k.as_str() {
        "web_search" | "research" | "search_files" | "calendar" | "see_screen" | "screen_ui"
        | "camera_detect" | "background" | "proactive" | "show" | "email" => {
            return ActionCategory::ReadOnly
        }
        // A reminder is only a note to yourself; planning a task or removing one is a change.
        "remind" => return ActionCategory::ReadOnly,
        "schedule" | "watch" => return ActionCategory::Mutating,
        "reminders" => {
            return if matches!(lower_t.as_str(), "" | "list") {
                ActionCategory::ReadOnly
            } else {
                ActionCategory::Mutating
            }
        }
        "read_file" | "list_folder" | "find_file" | "fetch_web" | "web_find" | "browse_web"
            if !names_credentials =>
        {
            return ActionCategory::ReadOnly;
        }
        _ => {}
    }

    let setting_key = target
        .split(['|', '='])
        .next()
        .unwrap_or("")
        .trim()
        .to_ascii_lowercase();
    if lower_k == "file_op"
        && matches!(
            setting_key.replace([' ', '-'], "_").as_str(),
            "trash" | "delete" | "remove" | "recycle"
        )
    {
        // Recoverable (Trash), but still always asked: never auto-run by a rule.
        return ActionCategory::HighImpact(HighImpactAction::PermanentDeletion);
    }
    if lower_k == "system_setting" && matches!(setting_key.as_str(), "access" | "permissions") {
        return ActionCategory::HighImpact(HighImpactAction::SecuritySettingChange);
    }
    if names_credentials {
        return ActionCategory::HighImpact(HighImpactAction::SecuritySettingChange);
    }
    if says(DELETE_WORDS) {
        return ActionCategory::HighImpact(HighImpactAction::PermanentDeletion);
    }
    if says(FINANCE_WORDS) {
        return ActionCategory::HighImpact(HighImpactAction::FinancialTransaction);
    }
    if lower_k == "send_email"
        || says(EXTERNAL_WORDS)
        || EXTERNAL_CUES.iter().any(|c| combined.contains(c))
    {
        return ActionCategory::HighImpact(HighImpactAction::SensitiveExternalMessage);
    }

    // Clicking or pressing buttons in another app (M91 Watch mode): the words on
    // the control decide. Sending, buying, publishing or signing out always ask.
    if matches!(lower_k.as_str(), "action" | "click" | "press" | "type") {
        const OUTSIDE_WORDS: &[&str] = &[
            "send", "post", "publish", "submit", "reply", "tweet", "share", "invite", "message",
        ];
        const MONEY_WORDS: &[&str] = &[
            "buy",
            "order",
            "pay",
            "subscribe",
            "donate",
            "checkout",
            "upgrade",
        ];
        const RISKY_WORDS: &[&str] = &[
            "delete",
            "remove",
            "uninstall",
            "format",
            "erase",
            "reset",
            "sign out",
            "log out",
            "logout",
        ];
        let words: Vec<&str> = lower_t
            .split(|c: char| !c.is_alphanumeric())
            .filter(|w| !w.is_empty())
            .collect();
        let has = |list: &[&str]| {
            list.iter().any(|w| {
                if w.contains(' ') {
                    lower_t.contains(w)
                } else {
                    words.contains(w)
                }
            })
        };
        if lower_k != "type" && has(MONEY_WORDS) {
            return ActionCategory::HighImpact(HighImpactAction::FinancialTransaction);
        }
        if lower_k != "type" && has(OUTSIDE_WORDS) {
            return ActionCategory::HighImpact(HighImpactAction::SensitiveExternalMessage);
        }
        if lower_k != "type" && has(RISKY_WORDS) {
            return ActionCategory::HighImpact(HighImpactAction::PermanentDeletion);
        }
        // Pressing Return/Enter can send a message or submit a form.
        if lower_k == "press" && words.iter().any(|w| matches!(*w, "return" | "enter")) {
            return ActionCategory::HighImpact(HighImpactAction::SensitiveExternalMessage);
        }
    }

    // M114: Nexo's own browser. Looking is reading; a click is judged by the words on it.
    if lower_k == "page" {
        let (verb, rest) = lower_t
            .split_once(|c: char| c == '|' || c.is_whitespace())
            .map_or((lower_t.as_str(), ""), |(v, r)| {
                (v, r.trim_matches(['|', ' ']))
            });
        return match verb {
            "open" | "read" | "scroll" | "back" | "show" | "hide" => ActionCategory::ReadOnly,
            // Following a link only opens the next page, unless its words say more.
            "follow" => match classify_action("click", rest) {
                ActionCategory::HighImpact(h) => ActionCategory::HighImpact(h),
                _ => ActionCategory::ReadOnly,
            },
            "click" => match classify_action("click", rest) {
                ActionCategory::HighImpact(h) => ActionCategory::HighImpact(h),
                _ => ActionCategory::Mutating,
            },
            // Sending a form, and filling in a password, are asked about every time.
            "submit" => ActionCategory::HighImpact(HighImpactAction::SensitiveExternalMessage),
            "sign" | "signin" | "log" | "login" => {
                ActionCategory::HighImpact(HighImpactAction::SecuritySettingChange)
            }
            _ => ActionCategory::Mutating,
        };
    }

    // M106: browser / document / sheet tools — reads are read-only; a browser
    // click is judged by the words on the control, like any click.
    if matches!(lower_k.as_str(), "browser" | "document" | "sheet") {
        let mut parts = lower_t.split('|').map(str::trim);
        let verb = parts.next().unwrap_or("");
        if verb == "read" {
            return ActionCategory::ReadOnly;
        }
        if lower_k == "browser" && verb == "click" {
            return match classify_action("click", parts.next().unwrap_or("")) {
                ActionCategory::HighImpact(h) => ActionCategory::HighImpact(h),
                _ => ActionCategory::Mutating,
            };
        }
        return ActionCategory::Mutating;
    }
    // M102: connected-app tools are judged by the tool's own name.
    if lower_k == "mcp" {
        return classify_mcp(&lower_t);
    }
    ActionCategory::Mutating
}

/// `server.tool | {args}`: read-like tools are read-only; ones that send, pay or delete are
/// high impact; anything else changes something and asks.
fn classify_mcp(target: &str) -> ActionCategory {
    let name = target
        .split('|')
        .next()
        .unwrap_or("")
        .split('.')
        .nth(1)
        .unwrap_or("")
        .trim()
        .to_ascii_lowercase();
    let words: Vec<&str> = name
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|w| !w.is_empty())
        .collect();
    let has = |list: &[&str]| words.iter().any(|w| list.contains(w));
    if has(&[
        "pay", "payment", "purchase", "buy", "order", "transfer", "charge", "refund", "checkout",
    ]) {
        return ActionCategory::HighImpact(HighImpactAction::FinancialTransaction);
    }
    if has(&[
        "delete", "remove", "trash", "archive", "destroy", "drop", "purge", "close",
    ]) {
        return ActionCategory::HighImpact(HighImpactAction::PermanentDeletion);
    }
    if has(&[
        "send", "post", "reply", "message", "publish", "invite", "share", "comment", "forward",
        "email", "tweet", "notify",
    ]) {
        return ActionCategory::HighImpact(HighImpactAction::SensitiveExternalMessage);
    }
    let first = words.first().copied().unwrap_or("");
    if matches!(
        first,
        "list"
            | "get"
            | "search"
            | "read"
            | "find"
            | "fetch"
            | "query"
            | "describe"
            | "show"
            | "lookup"
            | "view"
            | "count"
            | "check"
            | "status"
    ) {
        return ActionCategory::ReadOnly;
    }
    ActionCategory::Mutating
}

/// The name of a permission as its switch shows it.
fn capability_name(cap: nexonic_permissions::Capability) -> &'static str {
    use nexonic_permissions::Capability;
    match cap {
        Capability::Camera => "Camera",
        Capability::Microphone => "Microphone",
        Capability::Screen => "Screen",
        Capability::Applications => "Applications",
        Capability::WebsiteContext => "Website context",
        Capability::FilesAndFolders => "Files & Folders",
        Capability::ComputerAutomation => "Computer automation",
        Capability::BackgroundReasoning => "Background reasoning",
        _ => "A permission this needs",
    }
}

fn required_capability(kind: &str, mode: ExecutionMode) -> Option<nexonic_permissions::Capability> {
    use nexonic_permissions::Capability;
    if mode == ExecutionMode::BackgroundReadOnly {
        return Some(Capability::BackgroundReasoning);
    }
    match kind.trim().to_ascii_lowercase().as_str() {
        "read_file" | "list_folder" | "find_file" | "search_files" => {
            Some(Capability::FilesAndFolders)
        }
        "fetch_web" | "web_search" | "web_find" | "browse_web" | "research" | "page" => {
            Some(Capability::WebsiteContext)
        }
        "calendar" | "email" => Some(Capability::Applications),
        "see_screen" | "screen_ui" | "show" => Some(Capability::Screen),
        "camera_detect" => Some(Capability::Camera),
        "send_email" | "system_setting" | "file_op" | "undo" | "action" | "type" | "press"
        | "click" | "app" | "url" | "file" | "folder" => Some(Capability::ComputerAutomation),
        "clipboard" | "mcp" | "browser" | "document" | "sheet" => Some(Capability::Applications),
        "background" | "proactive" | "goal" => Some(Capability::BackgroundReasoning),
        _ => None,
    }
}

/// Steps on the computer itself, which the "Desktop actions" rules cover.
fn is_desktop_action(kind: &str) -> bool {
    matches!(
        kind,
        "action"
            | "app"
            | "url"
            | "file"
            | "folder"
            | "reveal"
            | "settings"
            | "type"
            | "press"
            | "keys"
            | "click"
            | "double"
            | "right"
            | "scroll"
            | "workflow"
    )
}

/// The user's "never" rules hold for desktop steps too, however they were started.
pub(crate) fn refuse_if_never(state: &AppState, kind: &str, target: &str) -> Result<(), String> {
    let rules = {
        let mem = state.memory.lock().map_err(|e| e.to_string())?;
        load_rules(&mem)
    };
    match rules.rules.iter().find(|r| {
        to_authority_tier(&r.tier) == AuthorityTier::NeverAllow && rule_matches(r, kind, target)
    }) {
        Some(r) => Err(format!("Blocked by Custom Rule \"{}\".", r.title)),
        None => Ok(()),
    }
}

fn rule_matches(rule: &CustomRule, kind: &str, target: &str) -> bool {
    if !rule.enabled {
        return false;
    }
    let rk = rule.target_kind.to_ascii_lowercase();
    let kind_l = kind.trim().to_ascii_lowercase();
    if rk != "all" && rk != kind_l && !(rk == "action" && is_desktop_action(&kind_l)) {
        return false;
    }
    let pat = rule.pattern.trim().to_ascii_lowercase();
    if pat.is_empty() || pat == "*" {
        return true;
    }
    target.to_ascii_lowercase().contains(&pat) || kind_l.contains(&pat)
}

fn prompt_preauthorizes(prompt: &str, kind: &str, target: &str) -> bool {
    let p = prompt.trim().to_ascii_lowercase();
    if p.is_empty() {
        return false;
    }
    let has_grant_phrase = [
        "automatically",
        "without asking",
        "auto run",
        "go ahead and",
        "feel free to",
        "allowed to",
    ]
    .iter()
    .any(|phrase| p.contains(phrase));
    if !has_grant_phrase {
        return false;
    }
    let t = target.trim().to_ascii_lowercase();
    let k = kind.trim().to_ascii_lowercase().replace('_', " ");
    (!t.is_empty() && p.contains(&t)) || p.contains(&k)
}

/// Evaluates whether an action or background operation is allowed, needs confirmation,
/// or is denied under current permissions, execution mode, and Custom Rules.
pub fn evaluate_preflight(
    perms: &mut Permissions,
    rules_state: &CustomRulesState,
    mode: ExecutionMode,
    kind: &str,
    target: &str,
    user_prompt: &str,
) -> AutoReviewVerdict {
    if perms.is_stopped() {
        return AutoReviewVerdict {
            verdict: "deny".into(),
            tier: "never".into(),
            read_only: mode == ExecutionMode::BackgroundReadOnly,
            rule_id: None,
            rule_title: None,
            reason: "Emergency Stop is active. Resume permissions before Nexo can run tools."
                .into(),
            high_impact: false,
        };
    }

    // "click | 3" on a page is judged by the words of number 3.
    let said = (kind == "page").then(|| crate::web::in_words(target));
    let target = said.as_deref().unwrap_or(target);
    let category = classify_action(kind, target);
    let is_read_only = matches!(category, ActionCategory::ReadOnly);

    if mode == ExecutionMode::BackgroundReadOnly && !is_read_only {
        return AutoReviewVerdict {
            verdict: "deny".into(),
            tier: "never".into(),
            read_only: false,
            rule_id: None,
            rule_title: None,
            reason: "Blocked: background scans are strictly read-only and cannot modify state."
                .into(),
            high_impact: matches!(category, ActionCategory::HighImpact(_)),
        };
    }

    if let Some(cap) = required_capability(kind, mode) {
        let scope_arg = if target.trim().is_empty() {
            None
        } else {
            Some(target.trim())
        };
        if matches!(
            perms.check(&Actor::Agent("nexo".into()), cap, scope_arg),
            Decision::Denied(_)
        ) {
            return AutoReviewVerdict {
                verdict: "deny".into(),
                tier: "never".into(),
                read_only: is_read_only,
                rule_id: None,
                rule_title: None,
                reason: format!(
                    "{} is off, so this was not done. Turn it on in {}, or choose Full RW at the top.",
                    capability_name(cap),
                    crate::see::switch_at(cap)
                ),
                high_impact: matches!(category, ActionCategory::HighImpact(_)),
            };
        }
    }

    // Strictest matching rule wins (NeverAllow > AskEveryTime > PreAuthorized > AutoRun).
    let mut matched: Option<&CustomRule> = None;
    let mut best_tier = if mode == ExecutionMode::BackgroundReadOnly {
        AuthorityTier::AutoRun
    } else {
        AuthorityTier::AskEveryTime
    };

    for rule in &rules_state.rules {
        if rule_matches(rule, kind, target) {
            let t = to_authority_tier(&rule.tier);
            if matched.is_none() || t >= best_tier {
                best_tier = t;
                matched = Some(rule);
            }
        }
    }

    let preauthorized = prompt_preauthorizes(user_prompt, kind, target);
    let outcome = evaluate_authority(perms.is_stopped(), mode, category, best_tier, preauthorized);

    let (verdict, reason) = match outcome {
        RuleOutcome::Allow => (
            "allow",
            match matched {
                Some(r) => format!("Allowed by Custom Rule \"{}\".", r.title),
                None => "Allowed (read-only background check).".into(),
            },
        ),
        RuleOutcome::NeedsConfirmation => {
            let msg = if matches!(category, ActionCategory::HighImpact(_)) {
                "Safety invariant: high-impact operations always require explicit confirmation."
                    .into()
            } else if let Some(r) = matched {
                format!(
                    "Custom Rule \"{}\" requires your confirmation first.",
                    r.title
                )
            } else {
                "Awaiting your confirmation before running this action.".into()
            };
            ("ask", msg)
        }
        RuleOutcome::Deny(_) => (
            "deny",
            match matched {
                Some(r) => format!("Blocked by Custom Rule \"{}\".", r.title),
                None => "Blocked by safety policy.".into(),
            },
        ),
    };

    AutoReviewVerdict {
        verdict: verdict.into(),
        tier: tier_label(best_tier).into(),
        read_only: is_read_only,
        rule_id: matched.map(|r| r.id.clone()),
        rule_title: matched.map(|r| r.title.clone()),
        reason,
        high_impact: matches!(category, ActionCategory::HighImpact(_)),
    }
}

pub fn load_rules(mem: &PersistentMemory) -> CustomRulesState {
    let mut st: CustomRulesState = mem
        .get_value(RULES_KEY)
        .ok()
        .flatten()
        .and_then(|raw| serde_json::from_str(&raw).ok())
        .unwrap_or_default();
    st.notes = clean_inline(&st.notes)
        .chars()
        .take(MAX_NOTES_CHARS)
        .collect();
    st
}

pub fn save_rules(mem: &mut PersistentMemory, state: &CustomRulesState) -> Result<(), String> {
    store_kv(mem, RULES_KEY, state)
}

pub fn rules_prompt_section(mem: &PersistentMemory) -> Option<String> {
    let st = load_rules(mem);
    let active: Vec<String> = st
        .rules
        .iter()
        .filter(|r| r.enabled)
        .take(8)
        .map(|r| {
            let scope = if r.pattern.trim().is_empty() {
                r.target_kind.clone()
            } else {
                format!("{} ({})", r.target_kind, r.pattern)
            };
            format!("- [{}] {} -> {}", r.tier, scope, r.title)
        })
        .collect();
    if active.is_empty() && st.notes.trim().is_empty() {
        return None;
    }
    let mut parts = vec![String::from(
        "User Custom Rules & boundaries (background checks stay read-only; security/deletes/payments always confirm):",
    )];
    if !active.is_empty() {
        parts.push(active.join("\n"));
    }
    if !st.notes.trim().is_empty() {
        parts.push(format!("Notes: {}", st.notes.trim()));
    }
    Some(format!("\n\n{}", parts.join("\n")))
}

pub(crate) fn rules_prompt(state: &AppState) -> Option<String> {
    state
        .memory
        .lock()
        .ok()
        .and_then(|m| rules_prompt_section(&m))
}

pub fn add_rule_in_mem(
    mem: &mut PersistentMemory,
    title: &str,
    target_kind: &str,
    pattern: &str,
    tier: &str,
    now_secs: u64,
) -> Result<CustomRulesState, String> {
    let clean_title = clean_inline(title);
    if clean_title.chars().count() < 3 || clean_title.chars().count() > 64 {
        return Err("Rule title must be between 3 and 64 characters.".into());
    }
    let kind = normalize_target_kind(target_kind)?;
    let norm_tier = normalize_tier(tier)?;
    let clean_pat: String = clean_inline(pattern).chars().take(80).collect();

    let mut st = load_rules(mem);
    if st.rules.len() >= MAX_RULES {
        return Err(format!("Maximum of {MAX_RULES} custom rules reached."));
    }
    let id = format!("rule_{}_{}", now_secs, st.rules.len());
    st.rules.push(CustomRule {
        id,
        title: clean_title,
        target_kind: kind.into(),
        pattern: clean_pat,
        tier: norm_tier.into(),
        enabled: true,
        created_at: now_secs,
    });
    save_rules(mem, &st)?;
    Ok(st)
}

#[tauri::command]
pub fn rules_state(state: State<'_, AppState>) -> CustomRulesState {
    state
        .memory
        .lock()
        .ok()
        .map(|m| load_rules(&m))
        .unwrap_or_default()
}

#[tauri::command]
pub fn rules_add(
    state: State<'_, AppState>,
    title: String,
    target_kind: String,
    pattern: String,
    tier: String,
) -> Result<CustomRulesState, String> {
    let mut mem = state.memory.lock().map_err(|e| e.to_string())?;
    add_rule_in_mem(
        &mut mem,
        &title,
        &target_kind,
        &pattern,
        &tier,
        crate::now_secs(),
    )
}

#[tauri::command]
pub fn rules_toggle(
    state: State<'_, AppState>,
    id: String,
    enabled: bool,
) -> Result<CustomRulesState, String> {
    let mut mem = state.memory.lock().map_err(|e| e.to_string())?;
    let mut st = load_rules(&mem);
    if let Some(r) = st.rules.iter_mut().find(|r| r.id == id) {
        r.enabled = enabled;
    }
    save_rules(&mut mem, &st)?;
    Ok(st)
}

#[tauri::command]
pub fn rules_set_tier(
    state: State<'_, AppState>,
    id: String,
    tier: String,
) -> Result<CustomRulesState, String> {
    let norm = normalize_tier(&tier)?;
    let mut mem = state.memory.lock().map_err(|e| e.to_string())?;
    let mut st = load_rules(&mem);
    if let Some(r) = st.rules.iter_mut().find(|r| r.id == id) {
        r.tier = norm.into();
    }
    save_rules(&mut mem, &st)?;
    Ok(st)
}

#[tauri::command]
pub fn rules_delete(state: State<'_, AppState>, id: String) -> Result<CustomRulesState, String> {
    let mut mem = state.memory.lock().map_err(|e| e.to_string())?;
    let mut st = load_rules(&mem);
    st.rules.retain(|r| r.id != id);
    save_rules(&mut mem, &st)?;
    Ok(st)
}

#[tauri::command]
pub fn rules_set_notes(
    state: State<'_, AppState>,
    notes: String,
) -> Result<CustomRulesState, String> {
    let mut mem = state.memory.lock().map_err(|e| e.to_string())?;
    let mut st = load_rules(&mem);
    st.notes = clean_inline(&notes).chars().take(MAX_NOTES_CHARS).collect();
    save_rules(&mut mem, &st)?;
    Ok(st)
}

#[tauri::command]
pub fn rules_preflight(
    state: State<'_, AppState>,
    mode: String,
    kind: String,
    target: String,
    prompt: String,
) -> Result<AutoReviewVerdict, String> {
    let exec_mode = match mode.trim().to_ascii_lowercase().as_str() {
        "background" | "background_read_only" => ExecutionMode::BackgroundReadOnly,
        _ => ExecutionMode::Interactive,
    };
    let st = {
        let mem = state.memory.lock().map_err(|e| e.to_string())?;
        load_rules(&mem)
    };
    let mut perms = state.permissions.lock().map_err(|e| e.to_string())?;
    Ok(evaluate_preflight(
        &mut perms, &st, exec_mode, &kind, &target, &prompt,
    ))
}

#[cfg(test)]
mod tests {

    #[test]
    fn steps_in_nexos_browser_are_judged() {
        let c = |t: &str| classify_action("page", t);
        for t in [
            "open | https://a.b",
            "read 2",
            "follow | Next page",
            "scroll | down",
        ] {
            assert!(matches!(c(t), ActionCategory::ReadOnly), "{t}");
        }
        for t in ["click | Menu", "type | City"] {
            assert!(matches!(c(t), ActionCategory::Mutating), "{t}");
        }
        for t in [
            "click | Continue and pay",
            "follow | Delete account",
            "submit | Comment",
            "sign in",
        ] {
            assert!(matches!(c(t), ActionCategory::HighImpact(_)), "{t}");
        }
    }

    #[test]
    fn browser_and_document_tools_are_judged() {
        assert!(matches!(
            classify_action("browser", "read"),
            ActionCategory::ReadOnly
        ));
        assert!(matches!(
            classify_action("browser", "click | Place order"),
            ActionCategory::HighImpact(HighImpactAction::FinancialTransaction)
        ));
        assert!(matches!(
            classify_action("browser", "click | Next page"),
            ActionCategory::Mutating
        ));
        assert!(matches!(
            classify_action("document", "replace | a | b"),
            ActionCategory::Mutating
        ));
        assert!(matches!(
            classify_action("sheet", "read | A1:B2"),
            ActionCategory::ReadOnly
        ));
    }

    #[test]
    fn connected_app_tools_are_judged_by_name() {
        assert!(matches!(
            classify_action("mcp", "github.search_issues | {}"),
            ActionCategory::ReadOnly
        ));
        assert!(matches!(
            classify_action("mcp", "notion.get-page | {}"),
            ActionCategory::ReadOnly
        ));
        assert!(matches!(
            classify_action("mcp", "slack.send_message | {}"),
            ActionCategory::HighImpact(HighImpactAction::SensitiveExternalMessage)
        ));
        assert!(matches!(
            classify_action("mcp", "drive.delete_file | {}"),
            ActionCategory::HighImpact(HighImpactAction::PermanentDeletion)
        ));
        assert!(matches!(
            classify_action("mcp", "stripe.create_refund | {}"),
            ActionCategory::HighImpact(HighImpactAction::FinancialTransaction)
        ));
        assert!(matches!(
            classify_action("mcp", "github.create_issue | {}"),
            ActionCategory::Mutating
        ));
    }

    use super::*;
    use nexonic_permissions::{Capability, Scope};

    fn all_granted_perms() -> Permissions {
        let mut p = Permissions::new();
        for cap in [
            Capability::FilesAndFolders,
            Capability::WebsiteContext,
            Capability::Applications,
            Capability::ComputerAutomation,
            Capability::BackgroundReasoning,
        ] {
            p.grant(&Actor::User, cap, Scope::Any).unwrap();
        }
        p
    }

    #[test]
    fn custom_rules_round_trip_and_strictest_rule_wins() {
        let state = AppState::in_memory_for_tests().unwrap();
        let mut mem = state.memory.lock().unwrap();
        let st1 = add_rule_in_mem(
            &mut mem,
            "Auto read Documents",
            "read_file",
            "~/Documents",
            "auto",
            10,
        )
        .unwrap();
        assert_eq!(st1.rules.len(), 1);
        let st2 = add_rule_in_mem(
            &mut mem,
            "Block secrets folder",
            "read_file",
            "~/Documents/Secrets",
            "never",
            11,
        )
        .unwrap();
        assert_eq!(st2.rules.len(), 2);

        let mut perms = all_granted_perms();
        let allow_doc = evaluate_preflight(
            &mut perms,
            &st2,
            ExecutionMode::Interactive,
            "read_file",
            "~/Documents/plan.md",
            "",
        );
        assert_eq!(allow_doc.verdict, "allow");

        // Strictest match wins even when the broader auto rule matches first.
        let deny_secret = evaluate_preflight(
            &mut perms,
            &st2,
            ExecutionMode::Interactive,
            "read_file",
            "~/Documents/Secrets/keys.txt",
            "",
        );
        assert_eq!(deny_secret.verdict, "deny");
        assert_eq!(deny_secret.tier, "never");
    }

    #[test]
    fn auto_review_enforces_background_readonly_and_high_impact_gates() {
        let mut perms = all_granted_perms();
        let st = CustomRulesState {
            rules: vec![CustomRule {
                id: "r1".into(),
                title: "Auto run all actions".into(),
                target_kind: "all".into(),
                pattern: "".into(),
                tier: "auto".into(),
                enabled: true,
                created_at: 1,
            }],
            notes: "Never spend money automatically.".into(),
        };

        // Background mode blocks mutating actions even with AutoRun rule.
        let bg_write = evaluate_preflight(
            &mut perms,
            &st,
            ExecutionMode::BackgroundReadOnly,
            "action",
            "open app Terminal",
            "go ahead and run automatically",
        );
        assert_eq!(bg_write.verdict, "deny");
        assert!(!bg_write.read_only);

        // Background mode allows safe read-only checks.
        let bg_read = evaluate_preflight(
            &mut perms,
            &st,
            ExecutionMode::BackgroundReadOnly,
            "background",
            "focus digest",
            "",
        );
        assert_eq!(bg_read.verdict, "allow");
        assert!(bg_read.read_only);

        // High-impact target cannot skip confirmation even with AutoRun rule + prompt phrase.
        let delete_v = evaluate_preflight(
            &mut perms,
            &st,
            ExecutionMode::Interactive,
            "action",
            "delete old backups",
            "automatically delete old backups",
        );
        assert_eq!(delete_v.verdict, "ask");
    }

    #[test]
    fn preauthorized_rule_respects_prompt_intent_and_prompt_section_formats() {
        let mut perms = all_granted_perms();
        let st = CustomRulesState {
            rules: vec![CustomRule {
                id: "r2".into(),
                title: "Preauth web research".into(),
                target_kind: "fetch_web".into(),
                pattern: "example.com".into(),
                tier: "preauthorized".into(),
                enabled: true,
                created_at: 2,
            }],
            notes: "Check official docs first.".into(),
        };

        let ask_v = evaluate_preflight(
            &mut perms,
            &st,
            ExecutionMode::Interactive,
            "fetch_web",
            "https://example.com/guide",
            "Check the guide",
        );
        assert_eq!(ask_v.verdict, "ask");

        let allow_v = evaluate_preflight(
            &mut perms,
            &st,
            ExecutionMode::Interactive,
            "fetch_web",
            "https://example.com/guide",
            "Feel free to fetch https://example.com/guide automatically",
        );
        assert_eq!(allow_v.verdict, "allow");

        let state = AppState::in_memory_for_tests().unwrap();
        let mut mem = state.memory.lock().unwrap();
        save_rules(&mut mem, &st).unwrap();
        let section = rules_prompt_section(&mem).unwrap();
        assert!(section.contains("Preauth web research"));
        assert!(section.contains("Check official docs first."));
    }

    #[test]
    fn everyday_words_are_not_mistaken_for_risky_ones() {
        let hi = |k: &str, t: &str| matches!(classify_action(k, t), ActionCategory::HighImpact(_));
        // Looking things up is never risky.
        assert!(!hi("web_search", "how to delete a wordpress page"));
        assert!(!hi("web_search", "best platform games"));
        assert!(!hi("research", "wire transfer fees in pakistan"));
        assert!(!hi("search_files", "payment to the electrician"));
        assert!(!hi("fetch_web", "https://example.com/checkout-guide"));
        // Whole words only.
        assert!(!hi("app", "Alarm Clock"));
        assert!(!hi("system_setting", "open_settings | wireless"));
        assert!(!hi("read_file", "~/Documents/secretary.txt"));
        // The real ones still ask.
        assert!(hi("read_file", "~/.ssh/config"));
        assert!(hi("read_file", "~/Documents/my_token.txt"));
        assert!(hi("type", "rm -rf build"));
        assert!(hi("action", "delete old backups"));
        assert!(hi("mcp", "bank.lookup | {\"token\": \"x\"}"));
    }

    #[test]
    fn a_never_rule_for_desktop_actions_covers_every_step() {
        let state = AppState::in_memory_for_tests().unwrap();
        assert!(refuse_if_never(&state, "click", "Send").is_ok());
        {
            let mut mem = state.memory.lock().unwrap();
            add_rule_in_mem(&mut mem, "Hands off", "action", "", "never", 1).unwrap();
        }
        for (k, t) in [
            ("click", "Send"),
            ("type", "hello"),
            ("keys", "cmd+s"),
            ("app", "Mail"),
            ("url", "https://example.com"),
        ] {
            assert!(refuse_if_never(&state, k, t).is_err(), "{k}");
        }
        // Tools have their own rules.
        assert!(refuse_if_never(&state, "read_file", "~/a.txt").is_ok());
        for k in [
            "search_files",
            "research",
            "browser",
            "document",
            "sheet",
            "mcp",
            "undo",
        ] {
            assert_eq!(normalize_target_kind(k).unwrap(), k);
        }
    }

    #[test]
    fn m90_file_trash_and_permission_changes_always_ask() {
        assert!(matches!(
            classify_action("file_op", "trash | ~/Downloads/old.zip"),
            ActionCategory::HighImpact(HighImpactAction::PermanentDeletion)
        ));
        assert!(matches!(
            classify_action("file_op", "move | ~/Downloads/a.pdf | ~/Documents"),
            ActionCategory::Mutating
        ));
        assert!(matches!(
            classify_action("system_setting", "access | full_rw"),
            ActionCategory::HighImpact(HighImpactAction::SecuritySettingChange)
        ));
        assert!(matches!(
            classify_action("clipboard", "read"),
            ActionCategory::Mutating
        ));
        assert!(matches!(
            classify_action("browse_web", "https://example.com"),
            ActionCategory::ReadOnly
        ));
    }

    #[test]
    fn m91_watch_mode_buttons_that_send_buy_or_delete_always_ask() {
        let hi = |k: &str, t: &str| matches!(classify_action(k, t), ActionCategory::HighImpact(_));
        assert!(hi("click", "Send"));
        assert!(hi("click", "Buy now"));
        assert!(hi("click", "Place order"));
        assert!(hi("click", "Sign out"));
        assert!(hi("press", "return"));
        assert!(hi("action", "click Delete"));
        assert!(!hi("click", "Sender details"), "whole words only");
        assert!(!hi("click", "Downloads"));
        assert!(
            !hi("type", "please send me the report"),
            "typing text is not sending"
        );
        assert!(!hi("press", "cmd+t"));
    }
}
