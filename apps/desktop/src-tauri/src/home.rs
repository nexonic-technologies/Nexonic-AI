//! Nexo Home (M115): a computer that is always there for you.
//!
//! **A computer with a screen** (a spare Mac, a PC in the office): one switch in Settings › Phone
//! keeps it awake, opens Nexonic AI at login and keeps the permissions after a restart.
//!
//! **A server without one**: `nexonic-ai-desktop --home` runs without windows. The phone sends the tasks,
//! Nexo works on them and on the long goals, and everything that changes something waits for a yes
//! on the phone. `nexonic-ai-desktop --home-setup` asks for the brain, the relay and the permissions in
//! the terminal. Secrets are files only this user can read, as such a server has no key store.

use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};
use std::time::Duration;

use tauri::{AppHandle, Manager};

use crate::agent::{self, Call};
use crate::{remote, AppState};

const KEY: &str = "home.on";
const ROUNDS: usize = 10;

fn arg(name: &str) -> bool {
    cfg!(not(any(target_os = "android", target_os = "ios"))) && std::env::args().any(|a| a == name)
}

/// Running without windows.
pub fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| arg("--home") || arg("--home-setup"))
}

// ---------- tasks from the phone ----------

struct Waiting {
    task: String,
    /// What Nexo said so far and what came of each step, for the last word.
    so_far: Vec<String>,
    asks: Vec<Call>,
    led: bool,
}

static WAITING: Mutex<Option<HashMap<String, Waiting>>> = Mutex::new(None);

fn words(c: &Call) -> String {
    // The phone sends these words back, without spaces at the end: they must be the same then.
    let t: String = c.target.chars().take(300).collect();
    format!("{}: {}", c.kind.replace('_', " "), t.trim())
        .trim()
        .to_string()
}

/// One request and how it ended.
struct Said {
    dev: String,
    at: u64,
    text: String,
    answer: String,
    /// The answer may hold words from outside.
    led: bool,
}

/// What was said lately from each phone or chat, so "and tomorrow?" is understood.
static TALK: Mutex<Vec<Said>> = Mutex::new(Vec::new());
const TALK_FOR: u64 = 3 * 3600;

/// A task as it goes on: what came before it, and whether that came from outside.
struct Going<'a> {
    task: &'a str,
    /// What the user said before.
    said: &'a str,
    before: Vec<String>,
    led: bool,
}

fn finish(id: &str, state: &str, outcome: &str, led: bool) {
    if let Some(t) = remote::task(id).filter(|_| state == "done") {
        let mut all = TALK.lock().unwrap_or_else(|e| e.into_inner());
        all.push(Said {
            dev: t.device,
            at: crate::now_secs(),
            text: t.text,
            answer: outcome.chars().take(800).collect(),
            led,
        });
        let extra = all.len().saturating_sub(60);
        all.drain(..extra);
    }
    remote::update_task(id, |t| {
        t.state = state.into();
        t.ask = None;
        t.outcome = outcome.chars().take(4000).collect();
    });
}

pub fn start_task(app: &AppHandle, id: &str, text: &str) {
    let (app, id, text) = (app.clone(), id.to_string(), text.to_string());
    std::thread::spawn(move || {
        // One at a time: the brain answers one question after the other anyway.
        static TURN: Mutex<()> = Mutex::new(());
        let _turn = TURN.lock().unwrap_or_else(|e| e.into_inner());
        let dev = remote::task(&id).map(|t| t.device).unwrap_or_default();
        let (mut said, mut talk, mut led) = (String::new(), String::new(), false);
        {
            let mut all = TALK.lock().unwrap_or_else(|e| e.into_inner());
            all.retain(|t| crate::now_secs().saturating_sub(t.at) < TALK_FOR);
            let mine: Vec<&Said> = all.iter().filter(|t| t.dev == dev).collect();
            for t in &mine[mine.len().saturating_sub(6)..] {
                said.push_str(&format!("{}\n", t.text));
                talk.push_str(&format!("User: {}\nYou: {}\n", t.text, t.answer));
                led |= t.led;
            }
        }
        let before = if talk.is_empty() {
            String::new()
        } else {
            format!("What you two said before that:\n{talk}\n")
        };
        let ask = format!(
            "The user sent this from their phone and is not at this computer:\n{text}\n\n\
             {before}This computer has no screen: ACTION: lines do not work, TOOL: lines do. Work on it until it is done, then answer in a few short sentences. \
             Steps that change something or write to someone wait for the user's yes on the phone; name them with their TOOL: line."
        );
        let going = Going {
            task: &text,
            said: &said,
            before: Vec::new(),
            led,
        };
        run(&app, &id, &ask, going);
    });
}

fn run(app: &AppHandle, id: &str, ask: &str, going: Going<'_>) {
    let Going {
        task,
        said,
        before,
        led,
    } = going;
    let show = |steps: &[String]| {
        remote::update_task(id, |t| {
            t.steps = before
                .iter()
                .chain(steps)
                .take(40)
                .map(|s| s.chars().take(160).collect())
                .collect();
        });
    };
    let work = agent::Work {
        task: ask,
        given: &format!("{said}{task}"),
        led,
        report: false,
    };
    match agent::work(app, work, ROUNDS, &mut |s| show(s)) {
        Err(e) => finish(id, "failed", &e, led),
        Ok(o) => {
            show(&o.steps);
            let said = agent::prose(&o.reply);
            if o.proposals.is_empty() {
                let last = if said.is_empty() { "Done." } else { &said };
                return finish(id, "done", last, o.led);
            }
            let first = words(&o.proposals[0]);
            let mut so_far = before.clone();
            so_far.extend(o.steps);
            WAITING
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .get_or_insert_with(HashMap::new)
                .insert(
                    id.to_string(),
                    Waiting {
                        task: task.into(),
                        so_far,
                        asks: o.proposals,
                        led: o.led,
                    },
                );
            remote::update_task(id, |t| {
                t.state = "waiting".into();
                t.ask = Some(first);
                t.outcome = said;
            });
        }
    }
}

/// A planned task ("every weekday at eight …") on a computer without windows: done alone, and the
/// report goes to Telegram. Steps that need a yes wait there.
pub fn planned(app: &AppHandle, text: &str) {
    if !crate::telegram::planned(app, text) {
        let _ = remote::start(app, "planned", text);
    }
}

/// The phone said yes or no to the step that waited.
pub fn answer(app: &AppHandle, id: &str, ask: &str, yes: bool) {
    let taken = {
        let mut all = WAITING.lock().unwrap_or_else(|e| e.into_inner());
        all.as_mut().and_then(|all| {
            let w = all.get_mut(id)?;
            if w.asks.first().map(words).as_deref() != Some(ask) {
                return None;
            }
            Some(w.asks.remove(0))
        })
    };
    let Some(call) = taken else { return };
    let (app, id) = (app.clone(), id.to_string());
    std::thread::spawn(move || {
        let what = words(&call);
        let line = if !yes {
            format!("The user said no to: {what}")
        } else {
            match agent::run_tool(&app, &call) {
                Ok(o) => format!(
                    "Done after the user's yes: {what} → {}",
                    o.content.chars().take(600).collect::<String>()
                ),
                Err(e) => format!("After the user's yes this did not work: {what} ({e})"),
            }
        };
        let next = {
            let mut all = WAITING.lock().unwrap_or_else(|e| e.into_inner());
            let Some(all) = all.as_mut() else { return };
            let Some(w) = all.get_mut(&id) else { return };
            w.so_far.push(line);
            match w.asks.first() {
                Some(c) => Ok(words(c)),
                None => match all.remove(&id) {
                    Some(w) => Err(w),
                    None => return,
                },
            }
        };
        match next {
            Ok(ask) => {
                remote::update_task(&id, |t| {
                    t.state = "waiting".into();
                    t.ask = Some(ask);
                });
            }
            Err(w) => {
                let ask = format!(
                    "The user sent this from their phone:\n{}\n\nWhat happened so far:\n{}\n\n\
                     If something is left to do, go on with TOOL: lines. Otherwise say in a few short sentences how it ended.",
                    w.task,
                    w.so_far.join("\n")
                );
                let going = Going {
                    task: &w.task,
                    said: "",
                    before: w.so_far,
                    led: w.led,
                };
                run(&app, &id, &ask, going);
            }
        }
    });
}

// ---------- without windows ----------

pub fn start(app: &AppHandle) {
    if arg("--home-setup") {
        let done = setup(app);
        if let Err(e) = &done {
            eprintln!("\nThat did not work: {e}");
        }
        std::process::exit(i32::from(done.is_err()));
    }
    let app = app.clone();
    std::thread::spawn(move || {
        let state = app.state::<AppState>();
        if let Some(e) = state.storage_error() {
            eprintln!("The memory could not be opened, so nothing is kept: {e}");
        }
        std::thread::sleep(Duration::from_secs(2));
        let (new, at) = remote::overview(&state);
        println!("Nexo Home is running. Address: {}", at.join("  or  "));
        if let Some(how) = crate::telegram::to_link(&state) {
            println!("{how}");
        }
        if new || arg("--pair") {
            match remote::open_pairing(Duration::from_secs(15 * 60)) {
                Ok(code) => println!(
                    "To connect a phone: Settings, Phone, enter the address and this code within 15 minutes: {code}"
                ),
                Err(e) => eprintln!("{e}"),
            }
        }
    });
}

fn prompt(text: &str) -> Result<String, String> {
    use std::io::Write;
    print!("{text}");
    let _ = std::io::stdout().flush();
    let mut line = String::new();
    let n = std::io::stdin()
        .read_line(&mut line)
        .map_err(|e| e.to_string())?;
    if n == 0 {
        return Err("no answer".into());
    }
    Ok(line.trim().to_string())
}

/// Like `prompt`, without showing what is typed.
fn secret(text: &str) -> Result<zeroize::Zeroizing<String>, String> {
    let echo = |on: &str| {
        let _ = std::process::Command::new("stty")
            .arg(on)
            .stdin(std::process::Stdio::inherit())
            .stderr(std::process::Stdio::null())
            .status();
    };
    echo("-echo");
    let got = prompt(text);
    echo("echo");
    println!();
    got.map(zeroize::Zeroizing::new)
}

fn setup(app: &AppHandle) -> Result<(), String> {
    use nexonic_model_router::PROVIDERS;
    let state = app.state::<AppState>();
    if let Some(e) = state.storage_error() {
        return Err(e.to_string());
    }
    println!("\nNexo Home on this computer\n\n1. Which brain should Nexo use?");
    println!("   0  Ollama on this computer (free, private)");
    for (i, p) in PROVIDERS.iter().enumerate() {
        println!("   {}  {} (key: {})", i + 1, p.name, p.key_url);
    }
    let pick: usize = prompt("   Number: ")?
        .parse()
        .map_err(|_| "type one of the numbers")?;
    if pick == 0 {
        let model = prompt("   Model you pulled in Ollama (for example qwen3:8b): ")?;
        crate::brain::choose(app, "ollama", None, &model)?;
    } else {
        let p = PROVIDERS.get(pick - 1).ok_or("type one of the numbers")?;
        let key = secret("   API key (stays hidden): ")?;
        let model = prompt(&format!("   Model, or Enter for {}: ", p.default_model))?;
        crate::brain::choose(app, p.id, Some(&key), &model)?;
    }

    println!(
        "\n2. What may Nexo do here on its own? Changes always wait for your yes on the phone."
    );
    println!(
        "   It can use the web, your connected apps, email and calendar, and work on long goals."
    );
    let files = prompt("   May it also read and change files in this user's folder? (y/N) ")?;
    crate::allow_for_home(&state, files.eq_ignore_ascii_case("y"))?;

    println!("\n3. Reaching it from anywhere (optional): the address of your relay, see docs/NEXO_HOME.md.");
    let relay = prompt("   Relay address, or Enter for only this network: ")?;
    if !relay.is_empty() {
        let password = secret("   Password of the relay, or Enter: ")?;
        remote::set_relay(app, &relay, &password)?;
    }
    println!("\n4. Talking to it on Telegram (optional): make a bot with @BotFather and paste its token.");
    println!("   Telegram can read those messages; the Nexo Android app is the private way.");
    let token = secret("   Token, or Enter to skip: ")?;
    if !token.is_empty() {
        let set = crate::telegram::set_up(app, &token)?;
        println!(
            "   @{} is ready. The code to link it comes when Nexo Home starts.",
            set.bot
        );
    }
    remote::switch_on(&state)?;
    let me = std::env::args().next().unwrap_or_default();
    println!("\nReady. Start it with: {me} --home\nIt then shows the code for your phone.");
    Ok(())
}

// ---------- a computer with a screen ----------

#[cfg(not(any(target_os = "android", target_os = "ios")))]
static AWAKE: Mutex<Option<keepawake::KeepAwake>> = Mutex::new(None);

fn wanted(state: &AppState) -> bool {
    state
        .memory
        .lock()
        .ok()
        .map(|m| crate::learn::load_kv(&m, KEY))
        .unwrap_or_default()
}

/// Keeps the computer from falling asleep while it serves as Nexo Home (the screen may go off).
pub fn stay_awake(app: &AppHandle) {
    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    {
        let on = wanted(&app.state::<AppState>());
        let mut held = AWAKE.lock().unwrap_or_else(|e| e.into_inner());
        if on && held.is_none() {
            match keepawake::Builder::default()
                .idle(true)
                .sleep(true)
                .display(false)
                .reason("Nexo Home is on")
                .app_name("Nexonic AI")
                .app_reverse_domain("com.nexonictechnologies.ai")
                .create()
            {
                Ok(k) => *held = Some(k),
                Err(e) => eprintln!("[nexonic] cannot keep the computer awake: {e}"),
            }
        } else if !on {
            *held = None;
        }
    }
    #[cfg(any(target_os = "android", target_os = "ios"))]
    let _ = app;
}

#[tauri::command]
pub fn home_state(app: AppHandle) -> bool {
    wanted(&app.state::<AppState>())
}

/// Switches this computer to always ready, or back.
#[tauri::command]
pub async fn home_set(app: AppHandle, on: bool) -> Result<bool, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<AppState>();
        {
            let mut mem = state.memory.lock().map_err(|e| e.to_string())?;
            crate::learn::store_kv(&mut mem, KEY, &on)?;
        }
        stay_awake(&app);
        crate::settled(&state, Some(on))?;
        crate::background::background_set(app.clone(), app.state(), Some(true), Some(on))?;
        Ok(on)
    })
    .await
    .map_err(|e| e.to_string())?
}
