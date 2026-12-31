//! Nexo on Telegram (M117): talk to your computer from anywhere, without a server of your own.
//!
//! You make your own bot with @BotFather and give its token to the app (kept in the system's key
//! store). Your computer asks Telegram for new messages; nothing connects to your computer. The
//! bot answers one person only: whoever sends the one-time code shown in Settings › Phone.
//!
//! A message becomes a task like one from the paired phone. Steps that need a yes come with two
//! buttons; goals, reminders and watched pages tell their news there. Unlike the paired app these
//! messages are not end-to-end encrypted: Telegram can read them, and the settings say so.

use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use tauri::{AppHandle, Emitter, Manager};

use crate::keychain::{delete_provider_key, load_provider_key, save_provider_key};
use crate::{now_secs, remote, AppState};

const KEY: &str = "telegram.prefs";
const SLOT: &str = "telegram-bot";
const DEVICE: &str = "telegram";
const POLL_SECS: u64 = 25;
const CODE_FOR: Duration = Duration::from_secs(10 * 60);
/// Telegram takes at most 4,096 characters.
const MAX_TEXT: usize = 3_900;
/// A message that waited longer for this computer is not carried out any more.
const STALE_SECS: u64 = 60 * 60;
const HELP: &str = "Write what you need, like “find my rent contract and tell me when it ends”. I ask before I send, change or delete anything.\n\n/goals – long goals and what they wait for\n/goal <what> – start a long goal\n/reminders – your reminders\n/ideas – I look for things I could do for you (/ideas on: a few times a day)\n/help – this text";

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct Prefs {
    /// The bot's name; "" when none is set up.
    bot: String,
    /// The one chat the bot answers, 0 before it is linked.
    chat: i64,
    who: String,
    /// Tell news of goals, reminders and watched pages there.
    news: bool,
}

impl Default for Prefs {
    fn default() -> Self {
        Self {
            bot: String::new(),
            chat: 0,
            who: String::new(),
            news: true,
        }
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TelegramStatus {
    pub bot: String,
    pub who: String,
    pub linked: bool,
    pub news: bool,
    pub on: bool,
    pub note: String,
    /// While linking: the link that opens the bot with the code in it.
    pub link: Option<String>,
    pub code: Option<String>,
}

struct Code {
    code: String,
    until: Instant,
    tries: u32,
}

static CODE: Mutex<Option<Code>> = Mutex::new(None);
static ON: AtomicBool = AtomicBool::new(false);
static NOTE: Mutex<String> = Mutex::new(String::new());
/// Counts up when the settings change, so the old listener ends.
static TURN: AtomicUsize = AtomicUsize::new(0);
/// Questions of goals: the message they were asked in, so a reply to it is the answer.
static ASKED: Mutex<Vec<(i64, String, String)>> = Mutex::new(Vec::new());

fn held<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

fn prefs(state: &AppState) -> Prefs {
    state
        .memory
        .lock()
        .ok()
        .map(|m| crate::learn::load_kv(&m, KEY))
        .unwrap_or_default()
}

fn store(state: &AppState, p: &Prefs) -> Result<(), String> {
    let mut m = state.memory.lock().map_err(|e| e.to_string())?;
    crate::learn::store_kv(&mut m, KEY, p)
}

// ---------- talking to Telegram ----------

fn api() -> String {
    // A stand-in for tests; release builds only know the real one.
    #[cfg(debug_assertions)]
    if let Ok(at) = std::env::var("NEXONIC_TELEGRAM_API") {
        return at;
    }
    "https://api.telegram.org".into()
}

/// "123456789:AA…" as BotFather writes it.
fn looks_like_token(t: &str) -> bool {
    t.split_once(':').is_some_and(|(id, key)| {
        (5..=20).contains(&id.len())
            && id.bytes().all(|b| b.is_ascii_digit())
            && (30..=80).contains(&key.len())
            && key
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
    })
}

struct Trouble {
    code: u64,
    why: String,
    wait: u64,
}

#[derive(Clone)]
struct Bot {
    http: reqwest::blocking::Client,
    token: std::sync::Arc<zeroize::Zeroizing<String>>,
}

impl Bot {
    fn new(token: &str) -> Result<Self, String> {
        Ok(Self {
            http: reqwest::blocking::Client::builder()
                .connect_timeout(Duration::from_secs(10))
                .timeout(Duration::from_secs(POLL_SECS + 15))
                .redirect(reqwest::redirect::Policy::none())
                .build()
                .map_err(|e| e.to_string())?,
            token: std::sync::Arc::new(zeroize::Zeroizing::new(token.to_string())),
        })
    }

    fn saved() -> Option<Self> {
        let t = load_provider_key(SLOT).ok().flatten()?;
        Self::new(&t).ok()
    }

    fn call(&self, method: &str, body: &Value) -> Result<Value, Trouble> {
        // The address holds the token: it must never get into a message.
        let lost = |e: reqwest::Error| Trouble {
            code: 0,
            why: if e.is_timeout() {
                "Telegram did not answer in time.".into()
            } else {
                "Telegram cannot be reached.".into()
            },
            wait: 0,
        };
        let v: Value = self
            .http
            .post(format!("{}/bot{}/{method}", api(), self.token.as_str()))
            .json(body)
            .send()
            .and_then(|r| r.json())
            .map_err(lost)?;
        if v["ok"] == true {
            return Ok(v["result"].clone());
        }
        Err(Trouble {
            code: v["error_code"].as_u64().unwrap_or(0),
            why: v["description"]
                .as_str()
                .unwrap_or("Telegram said no.")
                .chars()
                .take(200)
                .collect(),
            wait: v["parameters"]["retry_after"].as_u64().unwrap_or(0),
        })
    }

    /// Sends a text, in several messages when it is long; the last one carries `more` (buttons).
    fn say(&self, chat: i64, text: &str, more: Option<Value>) -> Option<i64> {
        let parts = parts(text);
        let mut last = None;
        for (i, part) in parts.iter().enumerate() {
            let mut body = json!({"chat_id": chat, "text": part, "link_preview_options": {"is_disabled": true}});
            if let Some(m) = more.as_ref().filter(|_| i + 1 == parts.len()) {
                body["reply_markup"] = m.clone();
            }
            let mut sent = self.call("sendMessage", &body);
            if let Err(t) = &sent {
                if t.code == 429 || t.code == 0 {
                    std::thread::sleep(Duration::from_secs(t.wait.clamp(2, 30)));
                    sent = self.call("sendMessage", &body);
                }
            }
            last = sent.ok().and_then(|m| m["message_id"].as_i64());
        }
        last
    }

    fn edit(&self, chat: i64, message: i64, text: &str) {
        let text: String = text.chars().take(MAX_TEXT).collect();
        let _ = self.call(
            "editMessageText",
            &json!({"chat_id": chat, "message_id": message, "text": text}),
        );
    }
}

/// Cuts a long text at line ends where it can.
fn parts(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut rest = text.trim();
    while let Some((at, _)) = rest.char_indices().nth(MAX_TEXT) {
        let cut = rest[..at]
            .rfind('\n')
            .filter(|c| *c > at / 2)
            .or_else(|| rest[..at].rfind(' ').filter(|c| *c > at / 2))
            .unwrap_or(at);
        out.push(rest[..cut].trim_end().to_string());
        rest = rest[cut..].trim_start();
    }
    if !rest.is_empty() || out.is_empty() {
        out.push(if rest.is_empty() { "…" } else { rest }.to_string());
    }
    out
}

/// Eight letters that stand for a step, so a button only works for the step it was shown with.
fn mark(ask: &str) -> String {
    ring::digest::digest(&ring::digest::SHA256, ask.as_bytes()).as_ref()[..4]
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

fn yes_no(data: &str) -> Value {
    json!({"inline_keyboard": [[
        {"text": "✅ Yes, do it", "callback_data": format!("{data}:y")},
        {"text": "✖️ No", "callback_data": format!("{data}:n")},
    ]]})
}

// ---------- what comes in ----------

fn listen(app: AppHandle, bot: Bot, turn: usize) {
    let mine = || TURN.load(Ordering::Acquire) == turn;
    let note = |text: &str| {
        let ok = text.is_empty();
        let before = std::mem::replace(&mut *held(&NOTE), text.to_string());
        if ON.swap(ok, Ordering::AcqRel) != ok || before != text {
            let _ = app.emit("telegram-changed", ());
        }
    };
    let mut offset = 0i64;
    let mut pause = 2;
    while mine() {
        let got = bot.call(
            "getUpdates",
            &json!({"offset": offset, "timeout": POLL_SECS, "allowed_updates": ["message", "callback_query"]}),
        );
        if !mine() {
            return;
        }
        match got {
            Ok(list) => {
                note("");
                pause = 2;
                for u in list.as_array().into_iter().flatten() {
                    offset = offset.max(u["update_id"].as_i64().unwrap_or(0) + 1);
                    if let Some(m) = u.get("message") {
                        message(&app, &bot, m);
                    } else if let Some(q) = u.get("callback_query") {
                        pressed(&app, &bot, q);
                    }
                }
            }
            Err(t) => {
                note(&match t.code {
                    401 | 404 => {
                        "Telegram does not accept the bot's token. Set the bot up again.".into()
                    }
                    409 => "Another program is using this bot.".to_string(),
                    _ => t.why,
                });
                let until = Instant::now() + Duration::from_secs(pause.max(t.wait.min(120)));
                while mine() && Instant::now() < until {
                    std::thread::sleep(Duration::from_millis(500));
                }
                pause = (pause * 2).min(60);
            }
        }
    }
}

/// Whether these words carry the code that is open right now. Uses up a try.
fn opens(text: &str) -> bool {
    let mut open = held(&CODE);
    let Some(c) = open.as_mut() else { return false };
    if Instant::now() > c.until || c.tries >= 5 {
        *open = None;
        return false;
    }
    let said = remote::normalize_code(text.trim_start_matches("/start"));
    if said.len() != c.code.len() {
        return false;
    }
    c.tries += 1;
    let right = said == c.code;
    if right {
        *open = None;
    }
    right
}

fn message(app: &AppHandle, bot: &Bot, m: &Value) {
    let state = app.state::<AppState>();
    let chat = m["chat"]["id"].as_i64().unwrap_or(0);
    // Groups have other people in them.
    if m["chat"]["type"] != "private" || m["from"]["id"].as_i64() != Some(chat) || chat == 0 {
        return;
    }
    let text = m["text"].as_str().unwrap_or("").trim();
    let mut p = prefs(&state);
    if opens(text) {
        p.chat = chat;
        p.who = m["from"]["first_name"]
            .as_str()
            .unwrap_or("You")
            .chars()
            .take(40)
            .collect();
        if store(&state, &p).is_err() {
            bot.say(chat, "Your computer could not save this. Try again.", None);
            return;
        }
        let _ = app.emit("telegram-changed", ());
        let _ = bot.call(
            "setMyCommands",
            &json!({"commands": [
                {"command": "goals", "description": "Long goals and what they wait for"},
                {"command": "reminders", "description": "Your reminders"},
                {"command": "ideas", "description": "Look for things I could do for you"},
                {"command": "help", "description": "What I can do"},
            ]}),
        );
        let name = crate::personalize::assistant_name(&state);
        bot.say(
            chat,
            &format!("Hello {}, this is {name} on your computer. Only you can talk to me here.\n\n{HELP}", p.who),
            None,
        );
        return;
    }
    // Everyone else hears nothing, not even that there is somebody.
    if chat != p.chat {
        return;
    }
    if text.is_empty() {
        bot.say(chat, "I can only read text messages here for now.", None);
        return;
    }
    if now_secs().saturating_sub(m["date"].as_u64().unwrap_or(0)) > STALE_SECS {
        let short: String = text.chars().take(80).collect();
        bot.say(chat, &format!("Your computer was off when you wrote “{short}”, so I did not do it. Send it again if you still need it."), None);
        return;
    }
    // A reply to a question of a goal is its answer.
    if let Some(to) = m["reply_to_message"]["message_id"].as_i64() {
        let asked = {
            let mut all = held(&ASKED);
            all.iter()
                .position(|(id, _, _)| *id == to)
                .map(|i| all.remove(i))
        };
        if let Some((_, goal, ask)) = asked {
            let said = match crate::goals::decide(app, &goal, &ask, true, text) {
                Ok(()) => "Thank you, I go on with it.".to_string(),
                Err(e) => e,
            };
            bot.say(chat, &said, None);
            return;
        }
    }
    let (command, rest) = text
        .split_once(char::is_whitespace)
        .map_or((text, ""), |(a, b)| (a, b.trim()));
    // "/goals@my_bot" is the same command.
    match command.split('@').next().unwrap_or("") {
        "/start" | "/help" => {
            bot.say(chat, HELP, None);
        }
        "/reminders" => {
            let all = crate::reminders::listed(app);
            let text = if all.is_empty() {
                "There are no reminders. Write “remind me tomorrow at 9 to call Ali”.".to_string()
            } else {
                all.join("\n")
            };
            bot.say(chat, &text, None);
        }
        "/goals" => goals(app, bot, chat),
        "/ideas" => {
            let say = |text: &str| {
                bot.say(chat, text, None);
            };
            match rest.to_ascii_lowercase().as_str() {
                switch @ ("on" | "off") => {
                    let on = switch == "on";
                    say(match crate::ideas::switch(&app.state::<AppState>(), on) {
                        Ok(()) if on => "On: a few times a day I look at what you allowed (unread email, calendar, files, web) and offer what I could do. What I read goes to the brain you chose. /ideas off stops it.",
                        Ok(()) => "Off.",
                        Err(_) => "That could not be saved.",
                    });
                }
                _ => {
                    say("I look around. A moment…");
                    let (app, bot) = (app.clone(), bot.clone());
                    std::thread::spawn(move || {
                        // New ideas come as messages of their own, with buttons.
                        let said = match crate::ideas::look_around(&app) {
                            Ok(0) => "Nothing worth your time right now.".to_string(),
                            Ok(_) => return,
                            Err(e) => e,
                        };
                        bot.say(chat, &said, None);
                    });
                }
            }
        }
        "/goal" if !rest.is_empty() => {
            let title: String = rest.chars().take(60).collect();
            let said = match crate::goals::create(app, &title, rest, 0, None, 0) {
                Ok(g) => format!("Started: {}. I tell you when there is news.", g.title),
                Err(e) => e,
            };
            bot.say(chat, &said, None);
        }
        c if c.starts_with('/') => {
            bot.say(chat, HELP, None);
        }
        _ => match remote::start(app, DEVICE, &text.chars().take(2000).collect::<String>()) {
            Ok(id) => {
                let (app, bot) = (app.clone(), bot.clone());
                std::thread::spawn(move || follow(&app, &bot, chat, &id));
            }
            Err(e) => {
                bot.say(chat, &e, None);
            }
        },
    }
}

/// Shows how a task goes until it is over.
fn follow(app: &AppHandle, bot: &Bot, chat: i64, id: &str) {
    let mut shown: Option<(i64, String)> = None;
    let mut asked = String::new();
    let mut looked = Instant::now();
    let _ = bot.call(
        "sendChatAction",
        &json!({"chat_id": chat, "action": "typing"}),
    );
    loop {
        std::thread::sleep(Duration::from_millis(1200));
        let Some(t) = remote::task(id) else { return };
        // Unlinked meanwhile: nothing more goes out.
        if prefs(&app.state::<AppState>()).chat != chat {
            return;
        }
        let over = matches!(t.state.as_str(), "done" | "failed");
        if !t.steps.is_empty() && (over || looked.elapsed() > Duration::from_secs(3)) {
            looked = Instant::now();
            let from = t.steps.len().saturating_sub(12);
            let list = t.steps[from..]
                .iter()
                .map(|s| format!("• {s}"))
                .collect::<Vec<_>>()
                .join("\n");
            match &shown {
                Some((_, before)) if *before == list => {}
                Some((message, _)) => {
                    let message = *message;
                    bot.edit(chat, message, &list);
                    shown = Some((message, list));
                }
                None => shown = bot.say(chat, &list, None).map(|m| (m, list)),
            }
        }
        match &t.ask {
            Some(ask) if *ask != asked => {
                asked.clone_from(ask);
                let words = if t.outcome.is_empty() {
                    ask.clone()
                } else {
                    format!("{}\n\n{ask}", t.outcome)
                };
                bot.say(chat, &words, Some(yes_no(&format!("t:{id}:{}", mark(ask)))));
            }
            None => asked.clear(),
            _ => {}
        }
        if over {
            let text = match (t.outcome.trim(), t.state.as_str()) {
                ("", "done") => "Done.",
                ("", _) => "That did not work.",
                (o, _) => o,
            };
            bot.say(chat, text, None);
            return;
        }
    }
}

/// Does a planned task and reports it there; false when no chat is linked.
pub fn planned(app: &AppHandle, text: &str) -> bool {
    let chat = prefs(&app.state::<AppState>()).chat;
    let Some(bot) = (chat != 0).then(Bot::saved).flatten() else {
        return false;
    };
    let Ok(id) = remote::start(app, DEVICE, text) else {
        return false;
    };
    let (app, text) = (app.clone(), text.to_string());
    std::thread::spawn(move || {
        bot.say(chat, &format!("⏰ {text}"), None);
        follow(&app, &bot, chat, &id);
    });
    true
}

/// Something Nexo could do, with a button that starts it.
pub fn idea(app: &AppHandle, a: &crate::proactive::ProactiveAdvice) {
    send(
        app,
        |_, bot, chat, (id, text): (String, String)| {
            bot.say(chat, &text, Some(yes_no(&format!("i:{id}"))));
        },
        (a.id.clone(), format!("💡 {}\n{}", a.title, a.body)),
    );
}

/// Every goal that is going on, and what it waits for.
fn goals(app: &AppHandle, bot: &Bot, chat: i64) {
    let view = crate::goals::goals_state(app.clone());
    let going: Vec<_> = view.goals.iter().filter(|g| g.state != "done").collect();
    if going.is_empty() {
        bot.say(
            chat,
            "No goals right now. Start one with /goal and what you want to reach.",
            None,
        );
        return;
    }
    let lines: Vec<String> = going
        .iter()
        .map(|g| {
            let last = g.notes.last().map(|n| format!("\n   {}", n.text));
            format!("• {} ({}){}", g.title, g.state, last.unwrap_or_default())
        })
        .collect();
    let off = if view.off {
        "\n\nBackground reasoning is off on your computer, so they rest."
    } else {
        ""
    };
    bot.say(chat, &format!("{}{off}", lines.join("\n")), None);
    for g in going {
        ask_for(bot, chat, g);
    }
}

fn ask_for(bot: &Bot, chat: i64, g: &crate::goals::Goal) {
    for a in g.asks.iter().filter(|a| a.state == "open") {
        if a.kind == "question" {
            let text = format!("{}\n{}\n\n(Reply to this message.)", g.title, a.target);
            if let Some(m) = bot.say(chat, &text, Some(json!({"force_reply": true}))) {
                let mut all = held(&ASKED);
                all.push((m, g.id.clone(), a.id.clone()));
                let extra = all.len().saturating_sub(50);
                all.drain(..extra);
            }
        } else {
            let text = format!(
                "{}\n{}: {}",
                g.title,
                a.kind.replace('_', " "),
                a.target.chars().take(1500).collect::<String>()
            );
            bot.say(chat, &text, Some(yes_no(&format!("g:{}", a.id))));
        }
    }
}

/// A button was pressed.
fn pressed(app: &AppHandle, bot: &Bot, q: &Value) {
    let chat = prefs(&app.state::<AppState>()).chat;
    if chat == 0 || q["from"]["id"].as_i64() != Some(chat) {
        return;
    }
    let data = q["data"].as_str().unwrap_or("");
    let mut parts = data.split(':');
    let (what, id) = (parts.next().unwrap_or(""), parts.next().unwrap_or(""));
    let third = parts.next().unwrap_or("");
    let yes = data.ends_with(":y");
    let done = match what {
        "t" => remote::task(id)
            .and_then(|t| t.ask)
            .filter(|ask| mark(ask) == third)
            .is_some_and(|ask| remote::settle(app, DEVICE, id, &ask, yes)),
        "g" => {
            // The id of a step starts with the id of its goal.
            let goal = id.split('-').next().unwrap_or("").to_string();
            let open = crate::goals::goals_state(app.clone())
                .goals
                .iter()
                .any(|g| g.id == goal && g.asks.iter().any(|a| a.id == id && a.state == "open"));
            if open {
                let (app, bot, ask) = (app.clone(), bot.clone(), id.to_string());
                std::thread::spawn(move || {
                    if let Err(e) = crate::goals::decide(&app, &goal, &ask, yes, "") {
                        bot.say(chat, &format!("That did not work: {e}"), None);
                    }
                });
            }
            open
        }
        "i" if yes => crate::ideas::take(app, id).is_some_and(|task| planned(app, &task)),
        "i" => crate::ideas::take(app, id).is_some(),
        _ => false,
    };
    let said = match (done, yes) {
        (true, true) => "Yes",
        (true, false) => "No",
        _ => "This does not wait any more",
    };
    let _ = bot.call(
        "answerCallbackQuery",
        &json!({"callback_query_id": q["id"], "text": said}),
    );
    if let (Some(m), Some(text)) = (
        q["message"]["message_id"].as_i64(),
        q["message"]["text"].as_str(),
    ) {
        // Without its buttons, and with what was decided.
        bot.edit(chat, m, &format!("{text}\n\n→ {said}"));
    }
}

// ---------- what goes out ----------

/// Tells news there, when it is set up. Returns at once.
pub fn tell(app: &AppHandle, title: &str, text: &str) {
    send(
        app,
        move |_, bot, chat, (title, text): (String, String)| {
            bot.say(chat, &format!("{title}\n{text}"), None);
        },
        (title.to_string(), text.to_string()),
    );
}

/// News of a goal, with buttons for what it waits for.
pub fn goal_news(app: &AppHandle, id: &str, title: &str, text: &str) {
    let what = (id.to_string(), format!("{title}\n{text}"));
    send(
        app,
        |app, bot, chat, (id, text): (String, String)| {
            let goal = crate::goals::goals_state(app.clone())
                .goals
                .into_iter()
                .find(|g| g.id == id);
            match goal {
                Some(g) if g.asks.iter().any(|a| a.state == "open") => ask_for(bot, chat, &g),
                _ => {
                    bot.say(chat, &text, None);
                }
            }
        },
        what,
    );
}

fn send<T: Send + 'static>(
    app: &AppHandle,
    f: impl FnOnce(&AppHandle, &Bot, i64, T) + Send + 'static,
    what: T,
) {
    let p = prefs(&app.state::<AppState>());
    if p.chat == 0 || !p.news {
        return;
    }
    let app = app.clone();
    std::thread::spawn(move || {
        if let Some(bot) = Bot::saved() {
            f(&app, &bot, p.chat, what);
        }
    });
}

// ---------- settings ----------

/// Starts listening when a bot is set up (at launch and after a change).
pub fn ensure_running(app: &AppHandle) {
    let turn = TURN.fetch_add(1, Ordering::AcqRel) + 1;
    ON.store(false, Ordering::Release);
    held(&NOTE).clear();
    if cfg!(any(target_os = "android", target_os = "ios"))
        || prefs(&app.state::<AppState>()).bot.is_empty()
    {
        return;
    }
    let app = app.clone();
    std::thread::spawn(move || match Bot::saved() {
        Some(bot) => listen(app, bot, turn),
        None => *held(&NOTE) = "The bot's token is missing. Set the bot up again.".into(),
    });
}

fn status(state: &AppState) -> TelegramStatus {
    let p = prefs(state);
    let code = held(&CODE)
        .as_ref()
        .filter(|c| Instant::now() < c.until && c.tries < 5)
        .map(|c| c.code.clone());
    TelegramStatus {
        link: code
            .as_ref()
            .map(|c| format!("https://t.me/{}?start={c}", p.bot)),
        code,
        linked: p.chat != 0,
        who: p.who,
        bot: p.bot,
        news: p.news,
        on: ON.load(Ordering::Acquire),
        note: held(&NOTE).clone(),
    }
}

fn open_code() -> Result<(), String> {
    *held(&CODE) = Some(Code {
        code: remote::normalize_code(&remote::new_code()?),
        until: Instant::now() + CODE_FOR,
        tries: 0,
    });
    Ok(())
}

#[tauri::command]
pub fn telegram_status(state: tauri::State<'_, AppState>) -> TelegramStatus {
    status(&state)
}

/// Saves the bot of this token and opens a code to link a chat with. Blocking.
pub fn set_up(app: &AppHandle, token: &str) -> Result<TelegramStatus, String> {
    let token = zeroize::Zeroizing::new(token.trim().to_string());
    if !looks_like_token(&token) {
        return Err("That is not a bot token. BotFather writes it as 123456789:AA…".into());
    }
    let me = Bot::new(&token)?
        .call("getMe", &json!({}))
        .map_err(|t| match t.code {
            401 | 404 => "Telegram does not know this token. Copy it again from BotFather.".into(),
            _ => t.why,
        })?;
    let bot = me["username"].as_str().unwrap_or("").to_string();
    if bot.is_empty() {
        return Err("Telegram did not say which bot this is.".into());
    }
    save_provider_key(SLOT, &token)?;
    let state = app.state::<AppState>();
    store(
        &state,
        &Prefs {
            bot,
            ..Default::default()
        },
    )?;
    open_code()?;
    ensure_running(app);
    Ok(status(&state))
}

/// What the terminal of a Nexo Home shows: how to link a chat, when that is still to be done.
pub fn to_link(state: &AppState) -> Option<String> {
    let p = prefs(state);
    if p.bot.is_empty() || p.chat != 0 {
        return None;
    }
    open_code().ok()?;
    let s = status(state);
    Some(format!(
        "To talk on Telegram: open {} and press Start within 10 minutes (or send @{} this code: {}).",
        s.link?, s.bot, s.code?
    ))
}

#[tauri::command]
pub async fn telegram_setup(app: AppHandle, token: String) -> Result<TelegramStatus, String> {
    tauri::async_runtime::spawn_blocking(move || set_up(&app, &token))
        .await
        .map_err(|e| e.to_string())?
}

/// "link" (a new code), "forget" (remove the bot), "news on" or "news off".
#[tauri::command]
pub fn telegram_change(
    app: AppHandle,
    state: tauri::State<'_, AppState>,
    what: String,
) -> Result<TelegramStatus, String> {
    let mut p = prefs(&state);
    match what.as_str() {
        "link" if !p.bot.is_empty() => open_code()?,
        "forget" => {
            *held(&CODE) = None;
            store(&state, &Prefs::default())?;
            let _ = delete_provider_key(SLOT);
            ensure_running(&app);
        }
        "news on" | "news off" => {
            p.news = what == "news on";
            store(&state, &p)?;
        }
        _ => return Err("Set up a bot first.".into()),
    }
    Ok(status(&state))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tokens_look_like_botfathers() {
        // Put together here, so that secret scanners do not take this made-up token for a real one.
        assert!(looks_like_token(&format!(
            "123456789:{}",
            "AAEhBOweik6ad9r_QXMENQjcrGbqCr4K-pM"
        )));
        for bad in [
            "",
            "123456789",
            "abc:AAEhBOweik6ad9r_QXMENQjcrGbqCr4K-pM",
            "123456789:short",
            "123456789:AAEhBOweik6ad9r/QXMENQjcrGbqCr4K-pM",
        ] {
            assert!(!looks_like_token(bad), "{bad}");
        }
    }

    #[test]
    fn long_texts_are_cut_between_words() {
        assert_eq!(parts(" hi "), ["hi"]);
        assert_eq!(parts(""), ["…"]);
        let long = "سلام دنیا ".repeat(1_000);
        let all = parts(&long);
        assert_eq!(all.len(), 3);
        assert!(all.iter().all(|p| p.chars().count() <= MAX_TEXT));
        let words = |s: &str| s.split_whitespace().count();
        assert_eq!(all.iter().map(|p| words(p)).sum::<usize>(), words(&long));
        assert_eq!(parts(&"x".repeat(MAX_TEXT + 1)).len(), 2);
    }

    #[test]
    fn only_the_right_code_opens_and_only_once() {
        *held(&CODE) = Some(Code {
            code: "ABCDEFGH2345".into(),
            until: Instant::now() + CODE_FOR,
            tries: 0,
        });
        assert!(!opens("hello"), "ordinary words do not use up a try");
        assert!(!opens("/start ABCDEFGH2346"));
        assert!(opens("/start abcd-efgh-2345"));
        assert!(!opens("/start ABCDEFGH2345"), "used");
        *held(&CODE) = Some(Code {
            code: "ABCDEFGH2345".into(),
            until: Instant::now() + CODE_FOR,
            tries: 0,
        });
        for _ in 0..5 {
            assert!(!opens("ZZZZZZZZZZZZ"));
        }
        assert!(!opens("ABCDEFGH2345"), "too many tries");
    }

    #[test]
    fn a_button_fits_and_belongs_to_its_step() {
        assert_ne!(mark("Send email: a"), mark("Send email: b"));
        let long = format!("g:{}", "g17982000001234-1798200000-10");
        for data in [format!("t:tAbCdEfGh:{}", mark("x")), long] {
            let b = yes_no(&data);
            let d = b["inline_keyboard"][0][0]["callback_data"]
                .as_str()
                .unwrap();
            assert!(d.len() <= 64 && d.ends_with(":y"));
        }
    }
}
