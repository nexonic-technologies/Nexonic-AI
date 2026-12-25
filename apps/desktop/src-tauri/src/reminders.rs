//! Reminders and tasks at a time, set by asking (M116): "remind me tomorrow at five to call Ali",
//! "every weekday at eight sum up my unread email".
//!
//! They are the same list as in the Activity Center (`routines`), checked by background.rs.
//!
//! `TOOL: remind <when> | <text> | <repeat>`, `TOOL: schedule <when> | <task> | <repeat>`,
//! `TOOL: reminders`, `TOOL: reminders cancel | <number or words>`.

use std::sync::atomic::{AtomicU64, Ordering};

use jiff::civil::{Date, DateTime, Time, Weekday};
use jiff::{ToSpan, Zoned};
use nexonic_memory_engine::persist::PersistentMemory;
use tauri::{AppHandle, Emitter, Manager};

use crate::background::{Routine, ROUTINES_KEY};
use crate::AppState;

const MAX: usize = 100;
const HOW: &str =
    "Say when, like: in 20 minutes, 17:00, tomorrow 9:00, monday 08:30 or 2026-12-28 09:00.";
const MORNING: Time = Time::constant(9, 0, 0, 0);

/// "17:00", "5pm", "5:30 pm", "17.30" → a time.
fn time_of(text: &str) -> Option<Time> {
    let t = text
        .trim()
        .trim_start_matches("at ")
        .trim()
        .replace('.', ":");
    let (digits, half) = if let Some(d) = t.strip_suffix("pm") {
        (d.trim(), Some(12))
    } else if let Some(d) = t.strip_suffix("am") {
        (d.trim(), Some(0))
    } else {
        (t.as_str(), None)
    };
    let (h, m) = match digits.split_once(':') {
        Some((h, m)) if m.len() == 2 => (h, m),
        None if half.is_some() => (digits, "00"),
        _ => return None,
    };
    let (mut h, m): (i8, i8) = (h.parse().ok()?, m.parse().ok()?);
    if let Some(add) = half {
        if !(1..=12).contains(&h) {
            return None;
        }
        h = h % 12 + add;
    }
    Time::new(h, m, 0, 0).ok()
}

fn weekday_of(word: &str) -> Option<Weekday> {
    Some(match word {
        "mon" | "monday" => Weekday::Monday,
        "tue" | "tues" | "tuesday" => Weekday::Tuesday,
        "wed" | "wednesday" => Weekday::Wednesday,
        "thu" | "thur" | "thurs" | "thursday" => Weekday::Thursday,
        "fri" | "friday" => Weekday::Friday,
        "sat" | "saturday" => Weekday::Saturday,
        "sun" | "sunday" => Weekday::Sunday,
        _ => return None,
    })
}

/// The moment that is meant, seen from `now`.
fn when(text: &str, now: &Zoned) -> Result<DateTime, String> {
    let t = text
        .trim()
        .trim_end_matches('.')
        .to_ascii_lowercase()
        .replace(", ", " ");
    let here = now.datetime();
    // "in 20 minutes", "2h"
    let span = t.strip_prefix("in ").unwrap_or(&t).trim();
    let digits = span.len() - span.trim_start_matches(|c: char| c.is_ascii_digit()).len();
    if digits > 0 {
        let n: i64 = span[..digits].parse().map_err(|_| HOW)?;
        let minutes = match span[digits..].trim() {
            "m" | "min" | "mins" | "minute" | "minutes" => Some(n),
            "h" | "hour" | "hours" => n.checked_mul(60),
            "d" | "day" | "days" => n.checked_mul(1_440),
            "w" | "week" | "weeks" => n.checked_mul(10_080),
            _ => None,
        };
        if let Some(m) = minutes {
            if !(1..=5 * 366 * 1_440).contains(&m) {
                return Err(HOW.into());
            }
            // Reminders are kept by the minute: never earlier than asked.
            let extra = i64::from(here.second() > 0);
            return now
                .checked_add((m + extra).minutes())
                .map(|z| z.datetime())
                .map_err(|_| HOW.into());
        }
    }
    if let Some(at) = time_of(&t) {
        let today = here.date().to_datetime(at);
        return if today > here {
            Ok(today)
        } else {
            next_day(here.date(), 1).map(|d| d.to_datetime(at))
        };
    }
    let (first, rest) = t.split_once([' ', 't']).unwrap_or((&t, ""));
    if let Ok(day) = first.parse::<Date>() {
        let at = if rest.trim().is_empty() {
            MORNING
        } else {
            // "09:00:00" as models like to write it.
            let r = rest.trim();
            time_of(
                r.strip_suffix(":00")
                    .filter(|r| r.contains(':'))
                    .unwrap_or(r),
            )
            .ok_or(HOW)?
        };
        return Ok(day.to_datetime(at));
    }
    let t = t.trim_start_matches("next ").trim_start_matches("on ");
    let (word, rest) = t.split_once(' ').unwrap_or((t, ""));
    let day = match word {
        "today" => here.date(),
        "tonight" => here.date(),
        "tomorrow" => next_day(here.date(), 1)?,
        w => {
            let want = weekday_of(w).ok_or(HOW)?;
            let ahead = here.date().weekday().until(want);
            next_day(here.date(), if ahead == 0 { 7 } else { ahead.into() })?
        }
    };
    let at = match (rest.trim(), word) {
        ("", "tonight") => Time::constant(20, 0, 0, 0),
        ("", _) => MORNING,
        (r, _) => time_of(r).ok_or(HOW)?,
    };
    Ok(day.to_datetime(at))
}

fn next_day(from: Date, days: i64) -> Result<Date, String> {
    from.checked_add(days.days()).map_err(|_| HOW.into())
}

fn repeat_of(text: &str) -> Result<&'static str, String> {
    Ok(match text.trim().to_ascii_lowercase().as_str() {
        "" | "once" | "one time" | "no" | "none" => "once",
        "daily" | "every day" | "each day" => "daily",
        "weekdays" | "every weekday" | "workdays" => "weekdays",
        "weekly" | "every week" => "weekly",
        _ => return Err("It can repeat daily, weekdays or weekly.".into()),
    })
}

/// `<when> | <text> | <repeat>` → what goes into the list.
fn read(kind: &str, target: &str, now: &Zoned) -> Result<Routine, String> {
    static SEQ: AtomicU64 = AtomicU64::new(0);
    let mut parts = target.split('|').map(str::trim);
    let (at, text) = (parts.next().unwrap_or(""), parts.next().unwrap_or(""));
    let repeat = repeat_of(parts.next().unwrap_or(""))?;
    let text: String = text
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .chars()
        .take(300)
        .collect();
    if text.is_empty() {
        return Err("Say what it is about, after the time and a `|`.".into());
    }
    let at = when(at, now)?;
    let here = now.datetime();
    if repeat == "once" && at <= here {
        return Err("That time has passed already.".into());
    }
    let day = |d: Date| d.weekday().to_sunday_zero_offset() as u32;
    let today_too = match repeat {
        "daily" => true,
        "weekdays" => (1..=5).contains(&day(here.date())),
        "weekly" => at.weekday() == here.weekday(),
        _ => false,
    };
    Ok(Routine {
        id: format!(
            "n{}{}",
            now.timestamp().as_second(),
            SEQ.fetch_add(1, Ordering::Relaxed)
        ),
        kind: kind.into(),
        text,
        time: at.strftime("%H:%M").to_string(),
        repeat: repeat.into(),
        date: (repeat == "once").then(|| at.date().to_string()),
        weekday: (repeat == "weekly").then(|| day(at.date())),
        enabled: true,
        // Its time today has passed: it starts with the next one, not right now.
        last_run: (today_too && at.time() <= here.time()).then(|| here.date().to_string()),
        require_approval: false,
    })
}

fn say(r: &Routine) -> String {
    let day = |n: u32| {
        [
            "Sunday",
            "Monday",
            "Tuesday",
            "Wednesday",
            "Thursday",
            "Friday",
            "Saturday",
        ][n as usize % 7]
    };
    let at = match r.repeat.as_str() {
        "once" => {
            let date = r.date.clone().unwrap_or_default();
            match date.parse::<Date>() {
                Ok(d) => format!("{} {date}", d.strftime("%a")),
                Err(_) => date,
            }
        }
        "daily" => "every day".into(),
        "weekdays" => "on weekdays".into(),
        _ => format!("every {}", day(r.weekday.unwrap_or(1))),
    };
    let what = if r.kind == "ask" { "Task" } else { "Reminder" };
    format!("{what} · {at} at {} · {}", r.time, r.text)
}

fn load(mem: &PersistentMemory) -> Vec<Routine> {
    crate::learn::load_kv(mem, ROUTINES_KEY)
}

fn change<T>(
    app: &AppHandle,
    f: impl FnOnce(&mut Vec<Routine>) -> Result<T, String>,
) -> Result<T, String> {
    let state = app.state::<AppState>();
    let mut mem = state.memory.lock().map_err(|e| e.to_string())?;
    let mut list = load(&mem);
    let out = f(&mut list)?;
    crate::learn::store_kv(&mut mem, ROUTINES_KEY, &list)?;
    drop(mem);
    let _ = app.emit("routines-changed", ());
    Ok(out)
}

/// Sets a reminder (`kind` "remind") or a task Nexo does at a time ("ask").
pub fn add(app: &AppHandle, kind: &str, target: &str) -> Result<String, String> {
    let r = read(kind, target, &Zoned::now())?;
    let said = say(&r);
    change(app, |list| {
        // What is over makes room.
        if list.len() >= MAX {
            list.retain(|r| r.enabled);
        }
        if list.len() >= MAX {
            return Err(format!("There are {MAX} reminders already."));
        }
        list.push(r);
        Ok(())
    })?;
    Ok(format!(
        "Set. {said}. It works while Nexonic AI is running (closing the window is fine)."
    ))
}

fn coming(list: &[Routine]) -> Vec<&Routine> {
    let mut on: Vec<&Routine> = list.iter().filter(|r| r.enabled).collect();
    on.sort_by_key(|r| (r.date.clone().unwrap_or_default(), r.time.clone()));
    on
}

pub fn listed(app: &AppHandle) -> Vec<String> {
    let state = app.state::<AppState>();
    let list = state.memory.lock().map(|m| load(&m)).unwrap_or_default();
    coming(&list).into_iter().map(say).collect()
}

/// `list`, or `cancel | <number in the list, or words of it>`.
pub fn run(app: &AppHandle, target: &str) -> Result<(String, String), String> {
    let (verb, which) = target.split_once('|').unwrap_or((target, ""));
    let (verb, which) = (verb.trim().to_ascii_lowercase(), which.trim());
    if verb == "list" || verb.is_empty() {
        let all = listed(app);
        return Ok((
            format!("Reminders ({})", all.len()),
            if all.is_empty() {
                "There are no reminders.".into()
            } else {
                all.iter()
                    .enumerate()
                    .map(|(n, l)| format!("{}. {l}", n + 1))
                    .collect::<Vec<_>>()
                    .join("\n")
            },
        ));
    }
    if !matches!(verb.as_str(), "cancel" | "remove" | "delete") || which.is_empty() {
        return Err("Use `reminders` or `reminders cancel | <number or words>`.".into());
    }
    let gone = change(app, |list| {
        let id = pick(list, which)?;
        let at = list.iter().position(|r| r.id == id).ok_or("It is gone.")?;
        Ok(say(&list.remove(at)))
    })?;
    Ok(("Reminder removed".into(), format!("Removed: {gone}")))
}

fn pick(list: &[Routine], which: &str) -> Result<String, String> {
    let on = coming(list);
    if let Ok(n) = which.parse::<usize>() {
        return on
            .get(n.wrapping_sub(1))
            .map(|r| r.id.clone())
            .ok_or("There is no reminder with that number.".into());
    }
    let w = which.to_lowercase();
    let hits: Vec<_> = on
        .iter()
        .filter(|r| r.text.to_lowercase().contains(&w))
        .collect();
    match hits.as_slice() {
        [one] => Ok(one.id.clone()),
        [] => Err("There is no such reminder.".into()),
        _ => Err("More than one fits. Use its number from the list.".into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn now() -> Zoned {
        // A Friday.
        "2026-12-25T14:20:30[Asia/Karachi]".parse().unwrap()
    }

    #[test]
    fn times_are_understood_as_people_say_them() {
        for (said, meant) in [
            ("in 20 minutes", "2026-12-25 14:41"),
            ("2h", "2026-12-25 16:21"),
            ("17:00", "2026-12-25 17:00"),
            ("5pm", "2026-12-25 17:00"),
            ("at 5:30 PM", "2026-12-25 17:30"),
            ("9:00", "2026-12-26 09:00"),
            ("12am", "2026-12-26 00:00"),
            ("12 pm", "2026-12-26 12:00"),
            ("tomorrow", "2026-12-26 09:00"),
            ("tomorrow 17:00", "2026-12-26 17:00"),
            ("Tomorrow, 5pm", "2026-12-26 17:00"),
            ("tonight", "2026-12-25 20:00"),
            ("monday 08:30", "2026-12-28 08:30"),
            ("next friday", "2027-01-01 09:00"),
            ("2026-12-28", "2026-12-28 09:00"),
            ("2026-12-28 09:15", "2026-12-28 09:15"),
            ("2026-12-28T09:15:00", "2026-12-28 09:15"),
        ] {
            let got = when(said, &now()).unwrap_or_else(|e| panic!("{said}: {e}"));
            assert_eq!(got.strftime("%Y-%m-%d %H:%M").to_string(), meant, "{said}");
        }
        for bad in [
            "",
            "soon",
            "25:00",
            "13pm",
            "0pm",
            "monkey 9:00",
            "in 0 minutes",
            "99999999999999999999 days",
            "2026-13-01",
            "tomorrow noonish",
        ] {
            assert!(when(bad, &now()).is_err(), "{bad}");
        }
    }

    #[test]
    fn a_reminder_is_what_the_activity_center_keeps() {
        let r = read("remind", "tomorrow 17:00 | Call  Ali", &now()).unwrap();
        assert_eq!(
            (r.time.as_str(), r.repeat.as_str(), r.date.as_deref()),
            ("17:00", "once", Some("2026-12-26"))
        );
        assert_eq!(say(&r), "Reminder · Sat 2026-12-26 at 17:00 · Call Ali");
        let r = read("ask", "monday 8am | Sum up my email | weekly", &now()).unwrap();
        assert_eq!((r.weekday, r.date, r.last_run), (Some(1), None, None));
        // Every day at nine, said in the afternoon: from tomorrow on.
        let r = read("remind", "9:00 | Stretch | daily", &now()).unwrap();
        assert_eq!(r.last_run.as_deref(), Some("2026-12-25"));
        let mut list = [r];
        let today = crate::background::Now {
            day: "2026-12-25".into(),
            weekday: 5,
            secs: 14 * 3600 + 1300,
        };
        let (run, missed) = crate::background::check(&mut list, &today);
        assert!(run.is_empty() && missed.is_empty());

        assert!(read("remind", "2026-12-25 09:00 | x", &now()).is_err());
        assert!(read("remind", "17:00 |", &now()).is_err());
        assert!(read("remind", "17:00 | x | hourly", &now()).is_err());
    }

    #[test]
    fn one_is_found_by_number_or_words() {
        let list: Vec<Routine> = ["tomorrow | Call Ali", "17:00 | Call Sara", "18:00 | Gym"]
            .iter()
            .map(|t| read("remind", t, &now()).unwrap())
            .collect();
        let text = |id: String| list.iter().find(|r| r.id == id).unwrap().text.clone();
        assert_eq!(pick(&list, "1").map(text).unwrap(), "Call Sara");
        assert_eq!(pick(&list, "gym").map(text).unwrap(), "Gym");
        for bad in ["call", "0", "9", "dentist"] {
            assert!(pick(&list, bad).is_err(), "{bad}");
        }
    }
}
