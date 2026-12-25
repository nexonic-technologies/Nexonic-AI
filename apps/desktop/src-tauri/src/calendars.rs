//! The user's calendar on every system (M114).
//!
//! Google, Outlook, iCloud and most others offer a private link to a calendar (an .ics file).
//! Nexo reads those links, works out repeating events, time zones and moved or cancelled dates,
//! and puts them together with the Mac's own Calendar app where there is one. Reading only.

use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use jiff::civil::{Date, DateTime, Weekday};
use jiff::tz::TimeZone;
use jiff::{Span, Timestamp, ToSpan};
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager, State};

use crate::learn::{load_kv, store_kv};
use crate::AppState;

const KEY: &str = "calendar.links";
const MAX_LINKS: usize = 8;
const KEEP: Duration = Duration::from_secs(10 * 60);
const MAX_LINES: usize = 30;

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Link {
    pub id: String,
    pub name: String,
    /// The private address. Kept in the sealed store and never sent back to the interface.
    pub url: String,
}

/// One date of an event.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Occurrence {
    pub start: Timestamp,
    pub end: Timestamp,
    pub all_day: bool,
    pub title: String,
}

// ---------- reading .ics ----------

/// A line `NAME;PARAM=x:value`, already unfolded.
struct Prop<'a> {
    name: String,
    params: &'a str,
    value: &'a str,
}

fn prop(line: &str) -> Option<Prop<'_>> {
    // The first ":" outside quotes ends the parameters.
    let mut quote = false;
    let at = line.char_indices().find_map(|(i, c)| {
        quote ^= c == '"';
        (c == ':' && !quote).then_some(i)
    })?;
    let (head, value) = (&line[..at], &line[at + 1..]);
    let (name, params) = head.split_once(';').unwrap_or((head, ""));
    Some(Prop {
        name: name.to_ascii_uppercase(),
        params,
        value,
    })
}

fn param(params: &str, name: &str) -> Option<String> {
    params.split(';').find_map(|p| {
        let (k, v) = p.split_once('=')?;
        k.eq_ignore_ascii_case(name)
            .then(|| v.trim_matches('"').to_string())
    })
}

fn unfold(text: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for l in text.lines() {
        match (l.strip_prefix([' ', '\t']), out.last_mut()) {
            (Some(rest), Some(last)) => last.push_str(rest),
            _ => out.push(l.to_string()),
        }
    }
    out
}

fn unescape(v: &str) -> String {
    v.replace("\\n", " ")
        .replace("\\N", " ")
        .replace("\\,", ",")
        .replace("\\;", ";")
        .replace("\\\\", "\\")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

/// Outlook writes Windows names for time zones.
fn zone(name: &str) -> Option<TimeZone> {
    const WINDOWS: &[(&str, &str)] = &[
        ("Pakistan Standard Time", "Asia/Karachi"),
        ("India Standard Time", "Asia/Kolkata"),
        ("Arabian Standard Time", "Asia/Dubai"),
        ("Arab Standard Time", "Asia/Riyadh"),
        ("Turkey Standard Time", "Europe/Istanbul"),
        ("GMT Standard Time", "Europe/London"),
        ("Greenwich Standard Time", "Atlantic/Reykjavik"),
        ("W. Europe Standard Time", "Europe/Berlin"),
        ("Romance Standard Time", "Europe/Paris"),
        ("Central Europe Standard Time", "Europe/Budapest"),
        ("Central European Standard Time", "Europe/Warsaw"),
        ("E. Europe Standard Time", "Europe/Chisinau"),
        ("FLE Standard Time", "Europe/Kyiv"),
        ("GTB Standard Time", "Europe/Bucharest"),
        ("Russian Standard Time", "Europe/Moscow"),
        ("South Africa Standard Time", "Africa/Johannesburg"),
        ("Egypt Standard Time", "Africa/Cairo"),
        ("Eastern Standard Time", "America/New_York"),
        ("Central Standard Time", "America/Chicago"),
        ("Mountain Standard Time", "America/Denver"),
        ("US Mountain Standard Time", "America/Phoenix"),
        ("Pacific Standard Time", "America/Los_Angeles"),
        ("Atlantic Standard Time", "America/Halifax"),
        ("E. South America Standard Time", "America/Sao_Paulo"),
        ("Singapore Standard Time", "Asia/Singapore"),
        ("China Standard Time", "Asia/Shanghai"),
        ("Tokyo Standard Time", "Asia/Tokyo"),
        ("Korea Standard Time", "Asia/Seoul"),
        ("Bangladesh Standard Time", "Asia/Dhaka"),
        ("AUS Eastern Standard Time", "Australia/Sydney"),
        ("New Zealand Standard Time", "Pacific/Auckland"),
        ("UTC", "UTC"),
    ];
    let iana = WINDOWS
        .iter()
        .find(|(w, _)| w.eq_ignore_ascii_case(name))
        .map_or(name, |(_, i)| i);
    TimeZone::get(iana).ok()
}

/// A date or time as written, before it is a moment.
#[derive(Debug, Clone)]
struct Wall {
    at: DateTime,
    tz: TimeZone,
    all_day: bool,
}

impl Wall {
    fn read(p: &Prop) -> Option<Self> {
        let v = p.value.trim();
        if v.len() == 8 {
            let d: Date = v.parse().ok()?;
            return Some(Self {
                at: d.to_datetime(jiff::civil::Time::midnight()),
                tz: TimeZone::system(),
                all_day: true,
            });
        }
        let utc = v.ends_with('Z');
        Some(Self {
            at: v.trim_end_matches('Z').parse().ok()?,
            tz: if utc {
                TimeZone::UTC
            } else {
                param(p.params, "TZID")
                    .and_then(|n| zone(&n))
                    .unwrap_or_else(TimeZone::system)
            },
            all_day: false,
        })
    }

    fn moment(&self, at: DateTime) -> Option<Timestamp> {
        at.to_zoned(self.tz.clone()).ok().map(|z| z.timestamp())
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Every {
    Day,
    Week,
    Month,
    Year,
}

/// The parts of RRULE that calendars use.
#[derive(Debug, Clone)]
struct Rule {
    every: Every,
    interval: i32,
    count: Option<usize>,
    until: Option<String>,
    /// (which one in the month, 0 = all; weekday)
    days: Vec<(i8, Weekday)>,
    month_days: Vec<i8>,
    months: Vec<i8>,
    set_pos: Vec<i32>,
    week_start: Weekday,
}

fn weekday(s: &str) -> Option<Weekday> {
    Some(match s {
        "MO" => Weekday::Monday,
        "TU" => Weekday::Tuesday,
        "WE" => Weekday::Wednesday,
        "TH" => Weekday::Thursday,
        "FR" => Weekday::Friday,
        "SA" => Weekday::Saturday,
        "SU" => Weekday::Sunday,
        _ => return None,
    })
}

impl Rule {
    fn read(text: &str) -> Option<Self> {
        let get = |k: &str| {
            text.split(';').find_map(|p| {
                let (n, v) = p.split_once('=')?;
                n.trim().eq_ignore_ascii_case(k).then(|| v.trim())
            })
        };
        let list = |k: &str| -> Vec<&str> { get(k).map_or(vec![], |v| v.split(',').collect()) };
        let numbers = |k: &str| list(k).iter().filter_map(|n| n.parse().ok()).collect();
        Some(Self {
            every: match get("FREQ")?.to_ascii_uppercase().as_str() {
                "DAILY" => Every::Day,
                "WEEKLY" => Every::Week,
                "MONTHLY" => Every::Month,
                "YEARLY" => Every::Year,
                _ => return None,
            },
            interval: get("INTERVAL")
                .and_then(|n| n.parse().ok())
                .unwrap_or(1)
                .clamp(1, 1000),
            count: get("COUNT").and_then(|n| n.parse().ok()),
            until: get("UNTIL").map(str::to_string),
            days: list("BYDAY")
                .iter()
                .filter_map(|d| {
                    let at = d.len().checked_sub(2)?;
                    let n = d.get(..at)?;
                    let n = if n.is_empty() { 0 } else { n.parse().ok()? };
                    Some((n, weekday(d.get(at..)?)?))
                })
                .collect(),
            month_days: numbers("BYMONTHDAY"),
            months: list("BYMONTH")
                .iter()
                .filter_map(|n| n.parse().ok())
                .collect(),
            set_pos: list("BYSETPOS")
                .iter()
                .filter_map(|n| n.parse().ok())
                .collect(),
            week_start: get("WKST").and_then(weekday).unwrap_or(Weekday::Monday),
        })
    }

    /// The dates of one month that fit `BYDAY` / `BYMONTHDAY`, else the day `usual`.
    fn in_month(&self, year: i16, month: i8, usual: i8) -> Vec<Date> {
        let Ok(first) = Date::new(year, month, 1) else {
            return vec![];
        };
        let last = first.days_in_month();
        let day = |n: i8| Date::new(year, month, n).ok();
        let month_day = |d: Date| {
            self.month_days.is_empty()
                || self.month_days.iter().any(|&n| {
                    if n > 0 {
                        d.day() == n
                    } else {
                        d.day() == last + 1 + n
                    }
                })
        };
        if self.days.is_empty() {
            if self.month_days.is_empty() {
                return day(usual).into_iter().collect();
            }
            return (1..=last)
                .filter_map(day)
                .filter(|d| month_day(*d))
                .collect();
        }
        (1..=last)
            .filter_map(day)
            .filter(|d| {
                let nth = (d.day() - 1) / 7 + 1;
                let from_end = -((last - d.day()) / 7 + 1);
                self.days
                    .iter()
                    .any(|&(n, w)| w == d.weekday() && (n == 0 || n == nth || n == from_end))
                    && month_day(*d)
            })
            .collect()
    }

    /// The dates of the `n`th period, in order.
    fn period(&self, start: Date, n: i32) -> Option<Vec<Date>> {
        let step = n.checked_mul(self.interval)?;
        let on_day =
            |d: &Date| self.days.is_empty() || self.days.iter().any(|x| x.1 == d.weekday());
        let on_month = |d: &Date| self.months.is_empty() || self.months.contains(&d.month());
        let mut dates = match self.every {
            Every::Day => {
                let d = start.checked_add(step.days()).ok()?;
                let last = d.days_in_month();
                let fits = self.month_days.is_empty()
                    || self.month_days.iter().any(|&n| {
                        if n > 0 {
                            d.day() == n
                        } else {
                            d.day() == last + 1 + n
                        }
                    });
                vec![d]
                    .into_iter()
                    .filter(|d| on_day(d) && on_month(d) && fits)
                    .collect()
            }
            Every::Week => {
                let back = i32::from(start.weekday().since(self.week_start));
                let monday = start
                    .checked_sub(back.days())
                    .ok()?
                    .checked_add(step.checked_mul(7)?.days())
                    .ok()?;
                (0..7)
                    .filter_map(|i| monday.checked_add(i.days()).ok())
                    .filter(|d| {
                        if self.days.is_empty() {
                            d.weekday() == start.weekday()
                        } else {
                            on_day(d)
                        }
                    })
                    .filter(on_month)
                    .collect()
            }
            Every::Month => {
                let m = start.first_of_month().checked_add(step.months()).ok()?;
                if on_month(&m) {
                    self.in_month(m.year(), m.month(), start.day())
                } else {
                    vec![]
                }
            }
            Every::Year => {
                let year = i16::try_from(i32::from(start.year()).checked_add(step)?).ok()?;
                if self.months.is_empty() && !self.days.is_empty() && self.month_days.is_empty() {
                    // "20MO": the twentieth Monday of the year.
                    let first = Date::new(year, 1, 1).ok()?;
                    let all: Vec<Date> = (0..i32::from(first.days_in_year()))
                        .filter_map(|i| first.checked_add(i.days()).ok())
                        .collect();
                    let len = all.len();
                    all.iter()
                        .enumerate()
                        .filter(|(i, d)| {
                            self.days.iter().any(|&(n, w)| {
                                w == d.weekday()
                                    && (n == 0
                                        || usize::try_from(n).is_ok_and(|n| i / 7 + 1 == n)
                                        || usize::try_from(-i32::from(n))
                                            .is_ok_and(|n| n > 0 && (len - 1 - i) / 7 + 1 == n))
                            })
                        })
                        .map(|(_, d)| *d)
                        .collect()
                } else {
                    let mut months = self.months.clone();
                    if months.is_empty() {
                        if self.month_days.is_empty() {
                            months.push(start.month());
                        } else {
                            months.extend(1..=12);
                        }
                    }
                    months.sort_unstable();
                    months
                        .iter()
                        .flat_map(|&m| self.in_month(year, m, start.day()))
                        .collect()
                }
            }
        };
        if !self.set_pos.is_empty() {
            let len = dates.len() as i32;
            dates = dates
                .iter()
                .enumerate()
                .filter(|(i, _)| {
                    let i = *i as i32;
                    self.set_pos
                        .iter()
                        .any(|&p| if p > 0 { i + 1 == p } else { i == len + p })
                })
                .map(|(_, d)| *d)
                .collect();
        }
        Some(dates)
    }
}

#[derive(Default)]
struct Event {
    uid: String,
    title: String,
    start: Option<Wall>,
    end: Option<Wall>,
    lasts: Option<Span>,
    rule: Option<Rule>,
    also: Vec<Wall>,
    except: Vec<Wall>,
    /// This entry replaces the date the series had here.
    instead_of: Option<Wall>,
    cancelled: bool,
}

fn events(text: &str) -> Vec<Event> {
    let mut out = Vec::new();
    let mut now: Option<Event> = None;
    // Reminders inside an event have their own fields.
    let mut inside = 0;
    for line in unfold(text) {
        let Some(p) = prop(&line) else { continue };
        let v = p.value.trim();
        match (p.name.as_str(), v.to_ascii_uppercase().as_str()) {
            ("BEGIN", "VEVENT") => now = Some(Event::default()),
            ("END", "VEVENT") => out.extend(now.take()),
            ("BEGIN", _) if now.is_some() => inside += 1,
            ("END", _) if now.is_some() => inside -= 1,
            _ => {}
        }
        let Some(e) = now.as_mut().filter(|_| inside == 0) else {
            continue;
        };
        let walls = || {
            v.split(',')
                .filter_map(|one| {
                    Wall::read(&Prop {
                        name: String::new(),
                        params: p.params,
                        value: one,
                    })
                })
                .collect::<Vec<_>>()
        };
        match p.name.as_str() {
            "UID" => e.uid = v.into(),
            "SUMMARY" => e.title = unescape(v),
            "DTSTART" => e.start = Wall::read(&p),
            "DTEND" => e.end = Wall::read(&p),
            "DURATION" => e.lasts = v.parse().ok(),
            "RRULE" => e.rule = Rule::read(v),
            "RDATE" => e.also.extend(walls()),
            "EXDATE" => e.except.extend(walls()),
            "RECURRENCE-ID" => e.instead_of = Wall::read(&p),
            "STATUS" => e.cancelled = v.eq_ignore_ascii_case("CANCELLED"),
            _ => {}
        }
    }
    out
}

/// Every date of the calendar that touches `from..to`, in order.
pub fn occurrences(ics: &str, from: Timestamp, to: Timestamp) -> Vec<Occurrence> {
    let all = events(ics);
    // Dates of a series that have an entry of their own.
    let mut moved: HashMap<&str, Vec<Timestamp>> = HashMap::new();
    for e in &all {
        if let Some(at) = e.instead_of.as_ref().and_then(|w| w.moment(w.at)) {
            moved.entry(&e.uid).or_default().push(at);
        }
    }
    let mut out = Vec::new();
    for e in &all {
        let Some(start) = &e.start else { continue };
        let Some(first) = start.moment(start.at) else {
            continue;
        };
        let length = e
            .end
            .as_ref()
            .and_then(|w| w.moment(w.at))
            .map(|end| end.as_second() - first.as_second())
            .or_else(|| {
                let end = start.at.checked_add(e.lasts?).ok()?;
                Some(start.moment(end)?.as_second() - first.as_second())
            })
            .unwrap_or(if start.all_day { 86_400 } else { 0 })
            .max(0);
        let mut add = |at: Timestamp| {
            let Ok(end) = Timestamp::from_second(at.as_second() + length) else {
                return;
            };
            let touches = at < to && (end > from || at >= from);
            if touches && !e.cancelled {
                out.push(Occurrence {
                    start: at,
                    end,
                    all_day: start.all_day,
                    title: if e.title.is_empty() {
                        "(no title)".into()
                    } else {
                        e.title.clone()
                    },
                });
            }
        };
        let Some(rule) = e.rule.as_ref().filter(|_| e.instead_of.is_none()) else {
            add(first);
            continue;
        };
        let skip: Vec<Timestamp> = e
            .except
            .iter()
            .filter_map(|w| w.moment(w.at))
            .chain(moved.get(e.uid.as_str()).into_iter().flatten().copied())
            .collect();
        let until = rule.until.as_deref().and_then(|u| {
            let w = Wall::read(&Prop {
                name: String::new(),
                params: "",
                value: u,
            })?;
            // A plain date means the whole day; a time without a zone is in the event's zone.
            let at = if w.all_day {
                w.at.date().at(23, 59, 59, 0)
            } else {
                w.at
            };
            let tz = if u.ends_with('Z') {
                TimeZone::UTC
            } else {
                start.tz.clone()
            };
            at.to_zoned(tz).ok().map(|z| z.timestamp())
        });
        let mut seen = 0;
        'periods: for n in 0..20_000 {
            let Some(dates) = rule.period(start.at.date(), n) else {
                break;
            };
            for d in dates {
                if d < start.at.date() {
                    continue;
                }
                let Some(at) = start.moment(d.to_datetime(start.at.time())) else {
                    continue;
                };
                if until.is_some_and(|u| at > u)
                    || rule.count.is_some_and(|c| seen >= c)
                    || at >= to
                {
                    break 'periods;
                }
                seen += 1;
                if !skip.contains(&at) {
                    add(at);
                }
            }
        }
        for w in &e.also {
            if let Some(at) = w.moment(w.at).filter(|at| !skip.contains(at)) {
                add(at);
            }
        }
    }
    out.sort_by(|a, b| (a.start, &a.title).cmp(&(b.start, &b.title)));
    out.dedup();
    out
}

/// "2026-12-25 14:00 · Title (Calendar)", the way briefings read it.
fn line(o: &Occurrence, calendar: &str) -> String {
    let z = o.start.to_zoned(TimeZone::system());
    let at = if o.all_day {
        "all day".to_string()
    } else {
        z.strftime("%H:%M").to_string()
    };
    format!("{} {at} · {} ({calendar})", z.date(), o.title)
}

/// All-day events first, then by time.
fn order(l: &str) -> (String, bool, String) {
    let day: String = l.chars().take(10).collect();
    let rest: String = l.chars().skip(11).collect();
    (day, !rest.starts_with("all day"), rest)
}

// ---------- the user's calendars ----------

fn links(state: &AppState) -> Vec<Link> {
    state
        .memory
        .lock()
        .map(|m| load_kv(&m, KEY))
        .unwrap_or_default()
}

fn address(raw: &str) -> Result<String, String> {
    let raw = raw.trim();
    let raw = raw
        .strip_prefix("webcal://")
        .map_or(raw.to_string(), |r| format!("https://{r}"));
    let url = crate::context::web_url(&raw)?;
    if !url.starts_with("https://") {
        return Err("Use the https:// address of the calendar.".into());
    }
    Ok(url)
}

fn fetch(l: &Link, fresh: bool) -> Result<String, String> {
    static CACHE: Mutex<Option<HashMap<String, (Instant, String)>>> = Mutex::new(None);
    {
        let c = CACHE.lock().unwrap_or_else(|e| e.into_inner());
        if let Some((at, text)) = c.as_ref().and_then(|c| c.get(&l.url)) {
            if !fresh && at.elapsed() < KEEP {
                return Ok(text.clone());
            }
        }
    }
    let text = crate::context::fetch_public_text(&l.url, &["calendar", "text", "octet-stream"])?;
    if !text.contains("BEGIN:VCALENDAR") {
        return Err("That address does not lead to a calendar (.ics).".into());
    }
    let mut c = CACHE.lock().unwrap_or_else(|e| e.into_inner());
    c.get_or_insert_with(HashMap::new)
        .insert(l.url.clone(), (Instant::now(), text.clone()));
    Ok(text)
}

/// The events from now to the end of today, or of the next 7 days, from every calendar. Blocking.
pub fn read(state: &AppState, scope: &str) -> Result<crate::tools::ToolOutput, String> {
    let today = scope.trim().eq_ignore_ascii_case("today");
    let now = jiff::Zoned::now();
    let end = now
        .date()
        .checked_add(if today { 1 } else { 8 }.days())
        .and_then(|d| d.to_zoned(TimeZone::system()))
        .map_err(|e| e.to_string())?;
    let links = links(state);
    let mut lines: Vec<String> = Vec::new();
    let mut trouble: Vec<String> = Vec::new();
    match crate::tools::mac_calendar(today) {
        Some(Ok(own)) => lines.extend(own),
        Some(Err(e)) => trouble.push(e),
        None if links.is_empty() => {
            return Err(
                "No calendar is connected. Add the private .ics link of your calendar in Settings › Calendar."
                    .into(),
            )
        }
        None => {}
    }
    for l in &links {
        match fetch(l, false) {
            Ok(ics) => lines.extend(
                occurrences(&ics, now.timestamp(), end.timestamp())
                    .iter()
                    .map(|o| line(o, &l.name)),
            ),
            Err(e) => trouble.push(format!("{}: {e}", l.name)),
        }
    }
    if lines.is_empty() && !trouble.is_empty() {
        return Err(trouble.join(" "));
    }
    lines.sort_by_key(|l| order(l));
    lines.dedup();
    let more = lines.len().saturating_sub(MAX_LINES);
    lines.truncate(MAX_LINES);
    if more > 0 {
        lines.push(format!("… and {more} more"));
    }
    if lines.is_empty() {
        lines.push(if today {
            "No more calendar events today.".into()
        } else {
            "No calendar events scheduled in the next 7 days.".into()
        });
    }
    lines.extend(trouble.iter().map(|t| format!("(not read: {t})")));
    Ok(crate::tools::ToolOutput {
        kind: "calendar".into(),
        target: if today { "today" } else { "upcoming" }.into(),
        title: if today {
            "Calendar · Today"
        } else {
            "Calendar · Next 7 days"
        }
        .into(),
        content: lines.join("\n"),
        truncated: more > 0,
    })
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LinkView {
    pub id: String,
    pub name: String,
    /// Only where it leads, not the private address.
    pub host: String,
}

fn views(state: &AppState) -> Vec<LinkView> {
    links(state)
        .into_iter()
        .map(|l| LinkView {
            host: reqwest::Url::parse(&l.url)
                .ok()
                .and_then(|u| u.host_str().map(str::to_string))
                .unwrap_or_default(),
            id: l.id,
            name: l.name,
        })
        .collect()
}

#[tauri::command]
pub fn calendar_links(state: State<'_, AppState>) -> Vec<LinkView> {
    views(&state)
}

/// Checks the link by reading it once, then keeps it.
#[tauri::command]
pub async fn calendar_link_add(
    app: AppHandle,
    name: String,
    url: String,
) -> Result<Vec<LinkView>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<AppState>();
        let link = Link {
            id: format!("cal{}", crate::now_secs()),
            name: name
                .split_whitespace()
                .collect::<Vec<_>>()
                .join(" ")
                .replace(['(', ')'], "")
                .chars()
                .take(40)
                .collect(),
            url: address(&url)?,
        };
        if link.name.is_empty() {
            return Err("Give the calendar a name.".into());
        }
        fetch(&link, true)?;
        {
            let mut mem = state.memory.lock().map_err(|e| e.to_string())?;
            let mut all: Vec<Link> = load_kv(&mem, KEY);
            if all.len() >= MAX_LINKS {
                return Err(format!("At most {MAX_LINKS} calendars."));
            }
            all.retain(|l| l.url != link.url);
            all.push(link);
            store_kv(&mut mem, KEY, &all)?;
        }
        Ok(views(&state))
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub fn calendar_link_remove(
    state: State<'_, AppState>,
    id: String,
) -> Result<Vec<LinkView>, String> {
    {
        let mut mem = state.memory.lock().map_err(|e| e.to_string())?;
        let mut all: Vec<Link> = load_kv(&mem, KEY);
        all.retain(|l| l.id != id);
        store_kv(&mut mem, KEY, &all)?;
    }
    Ok(views(&state))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn t(s: &str) -> Timestamp {
        s.parse().unwrap()
    }

    fn ics(body: &str) -> String {
        format!("BEGIN:VCALENDAR\r\nBEGIN:VEVENT\r\nUID:1\r\nSUMMARY:Stand-up\\, team\r\n{body}\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n")
    }

    fn starts(cal: &str, from: &str, to: &str) -> Vec<String> {
        occurrences(cal, t(from), t(to))
            .iter()
            .map(|o| o.start.to_string())
            .collect()
    }

    #[test]
    fn a_weekly_meeting_shows_its_later_dates() {
        let cal = ics("DTSTART;TZID=Asia/Karachi:20260907T100000\r\nDTEND;TZID=Asia/Karachi:20260907T103000\r\nRRULE:FREQ=WEEKLY;BYDAY=MO,WE\r\nEXDATE;TZID=Asia/Karachi:20261228T100000\r\nBEGIN:VALARM\r\nSUMMARY:Reminder\r\nDTSTART:20200101T000000Z\r\nEND:VALARM");
        assert_eq!(
            starts(&cal, "2026-12-25T00:00:00Z", "2027-01-05T00:00:00Z"),
            ["2026-12-30T05:00:00Z", "2027-01-04T05:00:00Z"],
            "the 28th was taken out"
        );
        assert_eq!(
            occurrences(&cal, t("2026-12-30T05:10:00Z"), t("2026-12-30T06:00:00Z"))[0].title,
            "Stand-up, team",
            "a running meeting counts"
        );
    }

    #[test]
    fn summer_time_keeps_the_clock_time() {
        let cal = ics("DTSTART;TZID=\"Eastern Standard Time\":20260301T090000\r\nRRULE:FREQ=DAILY");
        assert_eq!(
            starts(&cal, "2026-03-07T00:00:00Z", "2026-03-09T23:00:00Z"),
            [
                "2026-03-07T14:00:00Z",
                "2026-03-08T13:00:00Z",
                "2026-03-09T13:00:00Z"
            ]
        );
    }

    #[test]
    fn a_moved_or_cancelled_date_replaces_the_old_one() {
        let cal = "BEGIN:VEVENT\nUID:a\nSUMMARY:Class\nDTSTART:20261201T080000Z\nRRULE:FREQ=DAILY;COUNT=4\nEND:VEVENT\n\
            BEGIN:VEVENT\nUID:a\nSUMMARY:Class (moved)\nRECURRENCE-ID:20261202T080000Z\nDTSTART:20261202T150000Z\nEND:VEVENT\n\
            BEGIN:VEVENT\nUID:a\nSUMMARY:Class\nSTATUS:CANCELLED\nRECURRENCE-ID:20261203T080000Z\nDTSTART:20261203T080000Z\nEND:VEVENT\n";
        assert_eq!(
            starts(cal, "2026-12-01T00:00:00Z", "2026-12-31T00:00:00Z"),
            [
                "2026-12-01T08:00:00Z",
                "2026-12-02T15:00:00Z",
                "2026-12-04T08:00:00Z"
            ]
        );
    }

    #[test]
    fn long_lines_and_broken_input_are_survived() {
        let cal = "BEGIN:VEVENT\r\nSUMMARY:A very\r\n  long title\r\nDTSTART:20261201T080000Z\r\nDURATION:PT45M\r\nRRULE:FREQ=HOURLY\r\nEND:VEVENT\r\nBEGIN:VEVENT\r\nDTSTART:nonsense\r\nEND:VEVENT\r\nBEGIN:VEVENT\r\nDTSTART:20261201T080000Z\r\nRRULE:FREQ=YEARLY;BYDAY=,XX,99ZZ,é;BYMONTHDAY=77;INTERVAL=0";
        let o = occurrences(cal, t("2026-12-01T00:00:00Z"), t("2026-12-02T00:00:00Z"));
        assert_eq!(o.len(), 1);
        assert_eq!(o[0].title, "A very long title");
        assert_eq!((o[0].end.as_second() - o[0].start.as_second()) / 60, 45);
        assert!(occurrences("", t("2026-12-01T00:00:00Z"), t("2026-12-02T00:00:00Z")).is_empty());
    }

    #[test]
    fn all_day_events_come_first_and_lines_fit_the_briefing() {
        let mut l = [
            "2026-12-26 09:00 · B (x)",
            "2026-12-25 10:00 · A (x)",
            "2026-12-25 all day · Holiday (x)",
        ];
        l.sort_by_key(|l| order(l));
        assert_eq!(l[0], "2026-12-25 all day · Holiday (x)");
        assert_eq!(l[2], "2026-12-26 09:00 · B (x)");
        assert!(address("webcal://calendar.example.com/a.ics")
            .unwrap()
            .starts_with("https://"));
        assert!(address("http://calendar.example.com/a.ics").is_err());
        assert!(address("https://127.0.0.1/a.ics").is_err());
    }

    /// Compared with another implementation: lines "start|rule|date,date,…" in NEXO_RRULES.
    #[test]
    #[ignore = "needs a list of rules"]
    fn agrees_with_another_calendar_library() {
        let list = std::fs::read_to_string(std::env::var("NEXO_RRULES").unwrap()).unwrap();
        let mut bad = 0;
        for l in list.lines() {
            let p: Vec<&str> = l.split('|').collect();
            let cal = ics(&format!("DTSTART:{}Z\r\nRRULE:{}", p[0], p[1]));
            let got: Vec<String> =
                occurrences(&cal, t("2000-01-01T00:00:00Z"), t("2030-01-01T00:00:00Z"))
                    .iter()
                    .map(|o| o.start.to_string())
                    .collect();
            let want: Vec<&str> = p[2].split(',').filter(|s| !s.is_empty()).collect();
            if got != want {
                bad += 1;
                if bad < 6 {
                    println!(
                        "{} {}\n  got  {:?}\n  want {:?}",
                        p[0],
                        p[1],
                        &got[..got.len().min(6)],
                        &want[..want.len().min(6)]
                    );
                }
            }
        }
        assert_eq!(bad, 0);
    }
}
