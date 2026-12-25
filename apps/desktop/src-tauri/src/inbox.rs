//! Reading the user's email (M114): new messages, a search, one whole message.
//!
//! A small IMAP client over TLS that can only look: the mailbox is opened with EXAMINE and
//! messages are fetched with PEEK, so nothing is marked as read, moved or deleted. It uses the
//! account and password the user saved for sending, and only when they switched reading on.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::sync::Arc;
use std::time::Duration;

use base64::Engine;
use mail_parser::{MessageParser, MimeHeaders};

use crate::mail::MailAccount;
use crate::AppState;

const MAX_LIST: usize = 15;
const MAX_LITERAL: usize = 2_000_000;
const MAX_BODY: usize = 8_000;

// ---------- the conversation with the server ----------

/// One response of the server: its text, and the raw blocks (`{123}`) that came with it.
#[derive(Debug, Default, Clone)]
struct Answer {
    text: String,
    blocks: Vec<Vec<u8>>,
}

struct Imap<S: Read + Write> {
    io: BufReader<S>,
    n: u32,
}

/// `"` and `\` inside a quoted string are escaped; line ends can never be sent.
fn quoted(s: &str) -> String {
    let safe: String = s.chars().filter(|c| !c.is_control()).collect();
    format!("\"{}\"", safe.replace('\\', "\\\\").replace('"', "\\\""))
}

impl<S: Read + Write> Imap<S> {
    fn new(stream: S) -> Result<Self, String> {
        let mut me = Self {
            io: BufReader::new(stream),
            n: 0,
        };
        let hello = me.answer()?;
        if hello.text.starts_with("* OK") || hello.text.starts_with("* PREAUTH") {
            Ok(me)
        } else {
            Err("The mail server did not say hello.".into())
        }
    }

    fn answer(&mut self) -> Result<Answer, String> {
        let gone = |e: std::io::Error| format!("The mail server did not answer: {e}");
        let mut out = Answer::default();
        loop {
            let mut line = Vec::new();
            let n = (&mut self.io)
                .take(200_000)
                .read_until(b'\n', &mut line)
                .map_err(gone)?;
            if n == 0 {
                return Err("The mail server closed the connection.".into());
            }
            let line = String::from_utf8_lossy(&line);
            let line = line.trim_end_matches(['\r', '\n']);
            out.text.push_str(line);
            let size = line
                .strip_suffix('}')
                .and_then(|l| l.rsplit_once('{'))
                .and_then(|(_, n)| n.parse::<usize>().ok());
            let Some(size) = size else { return Ok(out) };
            if size > MAX_LITERAL {
                return Err("That message is too large to read here.".into());
            }
            let mut block = vec![0; size];
            self.io.read_exact(&mut block).map_err(gone)?;
            out.blocks.push(block);
        }
    }

    fn send(&mut self, bytes: &[u8]) -> Result<(), String> {
        let s = self.io.get_mut();
        s.write_all(bytes)
            .and_then(|_| s.flush())
            .map_err(|e| format!("The mail server could not be reached: {e}"))
    }

    /// Sends a command whose parts are text or, for words no quoted string can carry, a block.
    fn run(&mut self, parts: &[Part]) -> Result<Vec<Answer>, String> {
        self.n += 1;
        let tag = format!("nx{}", self.n);
        let mut line = format!("{tag} ").into_bytes();
        for p in parts {
            match p {
                Part::Text(t) => line.extend_from_slice(t.as_bytes()),
                Part::Block(b) => {
                    line.extend_from_slice(format!("{{{}}}\r\n", b.len()).as_bytes());
                    self.send(&line)?;
                    // The server says "+" when it is ready for the block.
                    let go = self.answer()?;
                    if !go.text.starts_with('+') {
                        return Err(plain_error(&go.text));
                    }
                    line = b.to_vec();
                }
            }
        }
        line.extend_from_slice(b"\r\n");
        self.send(&line)?;
        let mut all = Vec::new();
        loop {
            let a = self.answer()?;
            if let Some(end) = a.text.strip_prefix(&tag) {
                return if end.trim_start().to_ascii_uppercase().starts_with("OK") {
                    Ok(all)
                } else {
                    Err(plain_error(end))
                };
            }
            all.push(a);
        }
    }

    fn cmd(&mut self, text: &str) -> Result<Vec<Answer>, String> {
        self.run(&[Part::Text(text)])
    }

    fn login(&mut self, user: &str, password: &str) -> Result<(), String> {
        let done = if user.is_ascii() && password.is_ascii() {
            self.cmd(&format!("LOGIN {} {}", quoted(user), quoted(password)))
        } else {
            let token =
                base64::engine::general_purpose::STANDARD.encode(format!("\0{user}\0{password}"));
            self.cmd(&format!("AUTHENTICATE PLAIN {token}"))
        };
        done.map(|_| ()).map_err(|e| {
            format!("The mail server did not accept the sign-in ({e}). Gmail, iCloud and Yahoo need an app password; Outlook and Microsoft 365 no longer let other apps read with a password.")
        })
    }

    /// Opens the inbox for looking only; returns how many messages it has.
    fn inbox(&mut self) -> Result<u32, String> {
        Ok(self
            .cmd("EXAMINE INBOX")?
            .iter()
            .find_map(|a| {
                a.text
                    .strip_prefix("* ")?
                    .strip_suffix(" EXISTS")?
                    .parse()
                    .ok()
            })
            .unwrap_or(0))
    }

    /// Message numbers (UIDs) for a search, newest first.
    fn search(&mut self, what: &Search) -> Result<Vec<u32>, String> {
        let got = match what {
            Search::New => self.cmd("UID SEARCH UNSEEN")?,
            Search::Since(day) => self.cmd(&format!("UID SEARCH SINCE {day}"))?,
            Search::All => self.cmd("UID SEARCH ALL")?,
            Search::After(uid, which) => {
                let (field, w) = match which.get(..5) {
                    Some(f) if f.eq_ignore_ascii_case("from ") => ("FROM", which[5..].trim()),
                    _ => ("TEXT", which.trim()),
                };
                let range = format!("UID SEARCH UID {}:*", uid.saturating_add(1));
                if w.is_empty() {
                    self.cmd(&range)?
                } else if w.is_ascii() {
                    self.cmd(&format!("{range} {field} {}", quoted(w)))?
                } else {
                    let head = format!(
                        "UID SEARCH CHARSET UTF-8 UID {}:* {field} ",
                        uid.saturating_add(1)
                    );
                    self.run(&[Part::Text(&head), Part::Block(w.as_bytes())])?
                }
            }
            Search::Words(w) if w.is_ascii() => {
                self.cmd(&format!("UID SEARCH TEXT {}", quoted(w)))?
            }
            Search::Words(w) => self.run(&[
                Part::Text("UID SEARCH CHARSET UTF-8 TEXT "),
                Part::Block(w.as_bytes()),
            ])?,
        };
        let mut ids: Vec<u32> = got
            .iter()
            .filter_map(|a| a.text.strip_prefix("* SEARCH"))
            .flat_map(str::split_whitespace)
            .filter_map(|n| n.parse().ok())
            .collect();
        if let Search::After(uid, _) = what {
            // "9:*" always names the last message too, also when it is older.
            ids.retain(|id| id > uid);
        }
        ids.sort_unstable_by(|a, b| b.cmp(a));
        ids.dedup();
        Ok(ids)
    }

    fn heads(&mut self, ids: &[u32]) -> Result<Vec<Head>, String> {
        if ids.is_empty() {
            return Ok(Vec::new());
        }
        let set = ids.iter().map(u32::to_string).collect::<Vec<_>>().join(",");
        let got = self.cmd(&format!(
            "UID FETCH {set} (UID FLAGS BODY.PEEK[HEADER.FIELDS (FROM SUBJECT DATE)])"
        ))?;
        let mut heads: Vec<Head> = got.iter().filter_map(Head::read).collect();
        heads.sort_by_key(|h| std::cmp::Reverse(h.uid));
        Ok(heads)
    }

    fn message(&mut self, uid: u32) -> Result<Vec<u8>, String> {
        self.cmd(&format!(
            "UID FETCH {uid} (UID BODY.PEEK[]<0.{MAX_LITERAL}>)"
        ))?
        .into_iter()
        .find_map(|a| a.blocks.into_iter().next())
        .ok_or_else(|| format!("There is no email with number {uid}."))
    }
}

enum Part<'a> {
    Text(&'a str),
    Block(&'a [u8]),
}

#[derive(Debug, PartialEq)]
enum Search {
    New,
    All,
    /// "25-Dec-2026"
    Since(String),
    Words(String),
    /// Newer than this number; from someone ("from ali"), or with these words.
    After(u32, String),
}

/// "NO [AUTHENTICATIONFAILED] Invalid credentials" → "Invalid credentials".
fn plain_error(text: &str) -> String {
    let t = text.trim();
    let t = t
        .strip_prefix("NO")
        .or_else(|| t.strip_prefix("BAD"))
        .unwrap_or(t)
        .trim();
    let t = t
        .strip_prefix('[')
        .and_then(|r| r.split_once(']'))
        .map_or(t, |(_, r)| r)
        .trim();
    if t.is_empty() {
        "it said no".into()
    } else {
        t.chars().take(160).collect()
    }
}

#[derive(Debug, Clone, PartialEq)]
struct Head {
    uid: u32,
    unread: bool,
    from: String,
    subject: String,
    when: String,
}

fn person(a: Option<&mail_parser::Address>) -> String {
    a.and_then(|a| a.first())
        .map(|p| match (p.name(), p.address()) {
            (Some(n), Some(a)) if n != a => format!("{n} <{a}>"),
            (_, Some(a)) => a.to_string(),
            (Some(n), None) => n.to_string(),
            _ => String::new(),
        })
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "(unknown sender)".into())
}

fn local_time(d: Option<&mail_parser::DateTime>) -> String {
    d.and_then(|d| jiff::Timestamp::from_second(d.to_timestamp()).ok())
        .map(|t| {
            t.to_zoned(jiff::tz::TimeZone::system())
                .strftime("%a %Y-%m-%d %H:%M")
                .to_string()
        })
        .unwrap_or_default()
}

impl Head {
    fn read(a: &Answer) -> Option<Self> {
        let uid = a
            .text
            .split("UID ")
            .nth(1)?
            .split(|c: char| !c.is_ascii_digit())
            .next()?
            .parse()
            .ok()?;
        let m = MessageParser::default().parse_headers(a.blocks.first()?.as_slice())?;
        Some(Self {
            uid,
            unread: !a.text.contains("\\Seen"),
            from: person(m.from()),
            subject: m.subject().unwrap_or("(no subject)").trim().to_string(),
            when: local_time(m.date()),
        })
    }

    fn line(&self) -> String {
        format!(
            "[{}]{} {} · {} · {}",
            self.uid,
            if self.unread { " new ·" } else { "" },
            self.when,
            self.from,
            self.subject
        )
    }
}

/// A whole message as text: who, when, what it says, and the names of what is attached.
fn readable(raw: &[u8]) -> Result<(String, String), String> {
    let m = MessageParser::default()
        .parse(raw)
        .ok_or("That email could not be read.")?;
    let subject = m.subject().unwrap_or("(no subject)").trim().to_string();
    // Our own reader keeps the lines of an HTML-only email apart.
    let html = !m.text_part(0).is_some_and(|p| !p.is_text_html());
    let body = html
        .then(|| m.body_html(0))
        .flatten()
        .map(|h| crate::context::page_text(&h).1)
        .or_else(|| m.body_text(0).map(|b| b.into_owned()))
        .unwrap_or_default();
    let mut lines: Vec<&str> = Vec::new();
    for l in body.lines().map(str::trim_end) {
        if !(l.is_empty() && lines.last().is_some_and(|p| p.is_empty())) {
            lines.push(l);
        }
    }
    let files: Vec<&str> = m
        .attachments()
        .filter_map(|a| a.attachment_name())
        .collect();
    let text: String = lines.join("\n").trim().chars().take(MAX_BODY).collect();
    let mut out = format!(
        "From: {}\nTo: {}\nDate: {}\nSubject: {subject}\n",
        person(m.from()),
        person(m.to()),
        local_time(m.date())
    );
    if !files.is_empty() {
        out.push_str(&format!("Attached: {}\n", files.join(", ")));
    }
    out.push('\n');
    out.push_str(if text.is_empty() {
        "(no readable text)"
    } else {
        &text
    });
    Ok((subject, out))
}

// ---------- the account ----------

/// The server for reading that belongs to the one for sending.
pub fn reading_server(smtp: &str) -> String {
    match smtp {
        "smtp.office365.com" | "smtp-mail.outlook.com" => "outlook.office365.com".into(),
        "smtp.mail.me.com" => "imap.mail.me.com".into(),
        s => match s.strip_prefix("smtp.") {
            Some(rest) => format!("imap.{rest}"),
            None => s.to_string(),
        },
    }
}

type Tls = rustls::StreamOwned<rustls::ClientConnection, TcpStream>;

fn connect(host: &str, port: u16) -> Result<Tls, String> {
    let no = |e: &dyn std::fmt::Display| format!("Could not reach {host}: {e}");
    let addr = (host, port)
        .to_socket_addrs()
        .map_err(|e| no(&e))?
        .next()
        .ok_or_else(|| no(&"no address"))?;
    let tcp = TcpStream::connect_timeout(&addr, Duration::from_secs(12)).map_err(|e| no(&e))?;
    for set in [TcpStream::set_read_timeout, TcpStream::set_write_timeout] {
        set(&tcp, Some(Duration::from_secs(25))).map_err(|e| no(&e))?;
    }
    let roots = rustls::RootCertStore {
        roots: webpki_roots::TLS_SERVER_ROOTS.to_vec(),
    };
    let config = rustls::ClientConfig::builder_with_provider(Arc::new(
        rustls::crypto::ring::default_provider(),
    ))
    .with_safe_default_protocol_versions()
    .map_err(|e| no(&e))?
    .with_root_certificates(roots)
    .with_no_client_auth();
    let name = rustls::pki_types::ServerName::try_from(host.to_string()).map_err(|e| no(&e))?;
    let conn = rustls::ClientConnection::new(Arc::new(config), name).map_err(|e| no(&e))?;
    Ok(rustls::StreamOwned::new(conn, tcp))
}

fn open(a: &MailAccount) -> Result<(Imap<Tls>, u32), String> {
    let password = crate::mail::password()?;
    let mut m = Imap::new(connect(&a.imap_host, 993)?)?;
    m.login(&a.username, &password)?;
    let count = m.inbox()?;
    Ok((m, count))
}

/// Signs in and opens the inbox, for the "Test" button. Blocking.
pub fn test(a: &MailAccount) -> Result<String, String> {
    let (_, count) = open(a)?;
    Ok(format!("Reading works: {count} emails in the inbox."))
}

/// `inbox`, `unread`, `today`, `search <words>` or `read <number>` → a title and the text. Blocking.
pub fn look(state: &AppState, what: &str) -> Result<(String, String), String> {
    let a = crate::mail::reading_account(state).ok_or(
        "Reading email is off. Add your account in Settings › Email and turn on “Let Nexo read my inbox”.",
    )?;
    let (mut m, count) = open(&a)?;
    answer(&mut m, count, what)
}

/// Emails that came after number `last` (from someone, or with some words; "any" for all): the
/// newest number now, and one line each. Without `last` it only finds out where to start. Blocking.
pub fn newer(
    state: &AppState,
    last: Option<u32>,
    which: &str,
) -> Result<(u32, Vec<String>), String> {
    let a = crate::mail::reading_account(state).ok_or("Reading email is off.")?;
    let (mut m, _) = open(&a)?;
    since(&mut m, last, which)
}

fn since<S: Read + Write>(
    m: &mut Imap<S>,
    last: Option<u32>,
    which: &str,
) -> Result<(u32, Vec<String>), String> {
    let all = m.search(&Search::All)?;
    let newest = all.first().copied().unwrap_or(0);
    // The first time, or the mailbox was numbered anew.
    let Some(last) = last.filter(|l| *l <= newest) else {
        return Ok((newest, Vec::new()));
    };
    if last == newest {
        return Ok((newest, Vec::new()));
    }
    let words = if which.eq_ignore_ascii_case("any") {
        ""
    } else {
        which
    };
    let ids = m.search(&Search::After(last, words.to_string()))?;
    let heads = m.heads(&ids[..ids.len().min(MAX_LIST)])?;
    Ok((newest, heads.iter().map(Head::line).collect()))
}

fn answer<S: Read + Write>(
    m: &mut Imap<S>,
    count: u32,
    what: &str,
) -> Result<(String, String), String> {
    let what = what.trim();
    let (verb, rest) = what.split_once(char::is_whitespace).unwrap_or((what, ""));
    let rest = rest.trim();
    if verb.eq_ignore_ascii_case("read") {
        let uid = rest
            .trim_matches(['[', ']', '#', ' '])
            .parse()
            .map_err(|_| "Say which email: read <number>, with the number from the list.")?;
        let (subject, text) = readable(&m.message(uid)?)?;
        return Ok((format!("Email · {subject}"), text));
    }
    let (search, title) = match verb.to_ascii_lowercase().as_str() {
        "unread" | "new" => (Search::New, "Unread email".to_string()),
        "today" => (
            Search::Since(jiff::Zoned::now().strftime("%d-%b-%Y").to_string()),
            "Today's email".into(),
        ),
        "search" | "find" if !rest.is_empty() => (
            Search::Words(rest.chars().take(120).collect()),
            format!("Email about “{rest}”"),
        ),
        "" | "inbox" | "list" | "latest" => (Search::All, "Inbox".into()),
        _ => (
            Search::Words(what.chars().take(120).collect()),
            format!("Email about “{what}”"),
        ),
    };
    let ids = m.search(&search)?;
    let heads = m.heads(&ids[..ids.len().min(MAX_LIST)])?;
    let mut text = heads.iter().map(Head::line).collect::<Vec<_>>().join("\n");
    if ids.len() > heads.len() {
        text.push_str(&format!("\n… and {} more", ids.len() - heads.len()));
    }
    if heads.is_empty() {
        text = "No emails found.".into();
    }
    let total = if search == Search::All {
        count as usize
    } else {
        ids.len()
    };
    Ok((format!("{title} · {total}"), text))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::VecDeque;

    /// A server that plays back its side of a conversation and keeps what it was sent.
    struct Script {
        says: VecDeque<u8>,
        heard: Vec<u8>,
    }
    impl Read for Script {
        fn read(&mut self, b: &mut [u8]) -> std::io::Result<usize> {
            let n = b.len().min(self.says.len());
            for (i, x) in self.says.drain(..n).enumerate() {
                b[i] = x;
            }
            Ok(n)
        }
    }
    impl Write for Script {
        fn write(&mut self, b: &[u8]) -> std::io::Result<usize> {
            self.heard.extend_from_slice(b);
            Ok(b.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }
    fn server(says: &str) -> Imap<Script> {
        Imap::new(Script {
            says: format!("* OK ready\r\n{says}").into_bytes().into(),
            heard: vec![],
        })
        .unwrap()
    }
    fn heard(m: &Imap<Script>) -> String {
        String::from_utf8_lossy(&m.io.get_ref().heard).into_owned()
    }

    #[test]
    fn lists_new_mail_without_marking_it_read() {
        let head = "From: =?UTF-8?B?2LnZhNuM?= <ali@example.com>\r\nSubject: =?UTF-8?Q?Caf=C3=A9_invoice?=\r\nDate: Fri, 25 Dec 2026 09:30:00 +0500\r\n\r\n";
        let mut m = server(&format!(
            "* SEARCH 4 9\r\nnx1 OK done\r\n* 2 FETCH (UID 9 FLAGS () BODY[HEADER.FIELDS (FROM SUBJECT DATE)] {{{}}}\r\n{head})\r\nnx2 OK done\r\n",
            head.len()
        ));
        let (title, text) = answer(&mut m, 12, "unread").unwrap();
        assert_eq!(title, "Unread email · 2");
        assert!(text.starts_with("[9] new ·"), "{text}");
        assert!(
            text.contains("علی <ali@example.com> · Café invoice"),
            "{text}"
        );
        assert!(text.ends_with("… and 1 more"));
        let sent = heard(&m);
        assert!(sent.contains("UID FETCH 9,4 (UID FLAGS BODY.PEEK["));
        assert!(!sent.contains("STORE") && !sent.contains("BODY["));
    }

    #[test]
    fn reads_one_message_with_its_attachments() {
        let raw = "From: a@b.co\r\nTo: Me <me@b.co>\r\nSubject: Plan\r\nMIME-Version: 1.0\r\nContent-Type: multipart/mixed; boundary=x\r\n\r\n--x\r\nContent-Type: text/html; charset=utf-8\r\n\r\n<p>Hello</p><script>bad()</script><p>See you</p>\r\n--x\r\nContent-Type: application/pdf; name=\"plan.pdf\"\r\nContent-Disposition: attachment; filename=\"plan.pdf\"\r\n\r\nxx\r\n--x--\r\n";
        let mut m = server(&format!(
            "* 1 FETCH (UID 7 BODY[]<0> {{{}}}\r\n{raw})\r\nnx1 OK done\r\n",
            raw.len()
        ));
        let (title, text) = answer(&mut m, 1, "read [7]").unwrap();
        assert_eq!(title, "Email · Plan");
        assert!(text.contains("Attached: plan.pdf"), "{text}");
        assert!(text.contains("Hello") && text.contains("See you") && !text.contains("bad()"));
        assert!(answer(&mut server(""), 1, "read latest").is_err());
    }

    #[test]
    fn tells_which_emails_came_since_the_last_look() {
        let mut m = server("* SEARCH 4 9\r\nnx1 OK\r\n");
        assert_eq!(since(&mut m, None, "any").unwrap(), (9, vec![]));
        let mut m = server("* SEARCH 4 9\r\nnx1 OK\r\n");
        assert_eq!(since(&mut m, Some(9), "any").unwrap(), (9, vec![]));
        let head = "From: Ali <ali@example.com>\r\nSubject: Rent\r\nDate: Fri, 25 Dec 2026 09:30:00 +0500\r\n\r\n";
        let mut m = server(&format!(
            "* SEARCH 4 9 12\r\nnx1 OK\r\n* SEARCH 12\r\nnx2 OK\r\n* 3 FETCH (UID 12 FLAGS () BODY[HEADER.FIELDS (FROM SUBJECT DATE)] {{{}}}\r\n{head})\r\nnx3 OK\r\n",
            head.len()
        ));
        let (newest, mails) = since(&mut m, Some(9), "from ali@example.com").unwrap();
        assert_eq!((newest, mails.len()), (12, 1));
        assert!(mails[0].starts_with("[12] new ·") && mails[0].contains("Rent"));
        assert!(heard(&m).contains("UID SEARCH UID 10:* FROM \"ali@example.com\"\r\n"));
        // Nothing from Ali: the last message, which the server names anyway, is not new.
        let mut m = server("* SEARCH 4 12\r\nnx1 OK\r\n* SEARCH 9\r\nnx2 OK\r\n");
        assert_eq!(since(&mut m, Some(9), "from sara").unwrap(), (12, vec![]));
        // The mailbox was numbered anew: start again instead of telling old news.
        let mut m = server("* SEARCH 1 2\r\nnx1 OK\r\n");
        assert_eq!(since(&mut m, Some(9), "any").unwrap(), (2, vec![]));
    }

    #[test]
    fn searches_in_urdu_and_never_sends_a_second_command() {
        let mut m = server("+ go on\r\n* SEARCH\r\nnx1 OK\r\n");
        assert_eq!(
            answer(&mut m, 3, "search کرایہ").unwrap().1,
            "No emails found."
        );
        assert!(
            heard(&m).contains("CHARSET UTF-8 TEXT {10}\r\nکرایہ\r\n"),
            "{}",
            heard(&m)
        );
        let mut m = server("* SEARCH\r\nnx1 OK\r\n");
        answer(&mut m, 3, "search a\" UID STORE 1 \\ x").unwrap();
        assert_eq!(
            heard(&m),
            "nx1 UID SEARCH TEXT \"a\\\" UID STORE 1 \\\\ x\"\r\n"
        );
        assert_eq!(quoted("a\r\nnx2 LOGOUT"), "\"anx2 LOGOUT\"");
    }

    #[test]
    fn refusals_are_said_in_words() {
        let mut m = server("nx1 NO [AUTHENTICATIONFAILED] Invalid credentials (Failure)\r\n");
        let e = m.login("me@gmail.com", "x").unwrap_err();
        assert!(
            e.contains("Invalid credentials") && e.contains("app password"),
            "{e}"
        );
        assert!(server("").cmd("NOOP").unwrap_err().contains("closed"));
        assert!(server("* 1 FETCH (UID 1 BODY[] {99999999}\r\n")
            .message(1)
            .unwrap_err()
            .contains("too large"));
    }

    #[test]
    fn the_reading_server_follows_from_the_sending_one() {
        assert_eq!(reading_server("smtp.gmail.com"), "imap.gmail.com");
        assert_eq!(
            reading_server("smtp.office365.com"),
            "outlook.office365.com"
        );
        assert_eq!(reading_server("mail.example.com"), "mail.example.com");
    }

    /// Against a real server: NEXO_IMAP="host:port user password" (plain connection, tests only).
    #[test]
    #[ignore = "needs a mail server"]
    fn a_real_server_answers() {
        let v = std::env::var("NEXO_IMAP").unwrap();
        let p: Vec<&str> = v.split(' ').collect();
        let mut m = Imap::new(TcpStream::connect(p[0]).unwrap()).unwrap();
        m.login(p[1], p[2]).unwrap();
        let n = m.inbox().unwrap();
        for what in ["inbox", "unread", "today", "search کرایہ", "search invoice"] {
            let (t, x) = answer(&mut m, n, what).unwrap();
            println!("== {t}\n{x}");
        }
        let ids = m.search(&Search::All).unwrap();
        for id in &ids {
            println!("== {}", answer(&mut m, n, &format!("read {id}")).unwrap().1);
        }
        assert_eq!(m.search(&Search::New).unwrap(), ids, "still unread");
    }
}
