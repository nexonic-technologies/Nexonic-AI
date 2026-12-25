//! A small post office between a phone and a computer that runs Nexonic AI, for when they are not
//! on the same network.
//!
//! The computer keeps one request open ("listen"); the phone posts a message to the computer's
//! room; the relay hands it over and brings the answer back. Every message is sealed end to end
//! by the two devices, so the relay sees only encrypted text, never keeps it, and has nothing to
//! write to disk. Put it behind a web server that speaks https (see docs/NEXO_HOME.md).
//!
//! ```text
//! POST /r/<room>/listen         computer: waits for a message (Authorization: Bearer <secret>)
//! POST /r/<room>/answer/<id>    computer: the answer to message <id>
//! POST /r/<room>/<anything>     phone: a message for the computer; the reply is its answer
//! ```

use std::collections::{HashMap, VecDeque};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::{Duration, Instant};

const MAX_MESSAGE: usize = 64 * 1024;
const MAX_ANSWER: usize = 512 * 1024;
const MAX_ROOMS: usize = 2_000;
const MAX_WAITING: usize = 16;
const MAX_CONNECTIONS: usize = 4_000;
/// A computer that has not listened for this long is away.
const AWAY: Duration = Duration::from_secs(45);
/// After this its room is free again.
const FORGET: Duration = Duration::from_secs(15 * 60);

/// How long requests are held open.
#[derive(Clone, Copy)]
pub struct Waits {
    pub listen: Duration,
    pub ask: Duration,
}

impl Default for Waits {
    fn default() -> Self {
        Self {
            listen: Duration::from_secs(25),
            ask: Duration::from_secs(25),
        }
    }
}

struct Message {
    id: u64,
    path: String,
    body: Vec<u8>,
}

struct Room {
    secret: String,
    seen: Instant,
    waiting: VecDeque<Message>,
    /// Asked and not answered yet: `None`; answered: status and body.
    answers: HashMap<u64, Option<(u16, Vec<u8>)>>,
}

#[derive(Default)]
struct Post {
    rooms: Mutex<HashMap<String, Room>>,
    news: Condvar,
}

struct Request {
    method: String,
    path: String,
    headers: HashMap<String, String>,
    body: Vec<u8>,
}

struct Reply {
    status: u16,
    headers: String,
    body: Vec<u8>,
}

fn say(status: u16, error: &str) -> Reply {
    let body = if error.is_empty() {
        Vec::new()
    } else {
        format!("{{\"error\":\"{error}\"}}").into_bytes()
    };
    Reply {
        status,
        headers: String::new(),
        body,
    }
}

/// Compares without telling by the time it takes how much was right.
fn same(a: &str, b: &str) -> bool {
    a.len() == b.len() && a.bytes().zip(b.bytes()).fold(0, |d, (x, y)| d | (x ^ y)) == 0
}

fn read_line(r: &mut impl BufRead) -> Option<String> {
    let mut line = Vec::new();
    r.take(8 * 1024).read_until(b'\n', &mut line).ok()?;
    if line.last() != Some(&b'\n') {
        return None;
    }
    String::from_utf8(line)
        .ok()
        .map(|l| l.trim_end().to_string())
}

fn read_request(stream: &TcpStream) -> Result<Request, u16> {
    let mut r = BufReader::new(stream);
    let first = read_line(&mut r).ok_or(400u16)?;
    let mut parts = first.split(' ');
    let (Some(method), Some(path)) = (parts.next(), parts.next()) else {
        return Err(400);
    };
    let (method, path) = (method.to_string(), path.to_string());
    let mut headers = HashMap::new();
    loop {
        let line = read_line(&mut r).ok_or(400u16)?;
        if line.is_empty() {
            break;
        }
        if headers.len() >= 64 {
            return Err(431);
        }
        if let Some((k, v)) = line.split_once(':') {
            headers.insert(k.trim().to_ascii_lowercase(), v.trim().to_string());
        }
    }
    let len: usize = match headers.get("content-length") {
        Some(l) => l.parse().map_err(|_| 400u16)?,
        // Bodies without a length are not needed by our own clients.
        None if headers.contains_key("transfer-encoding") => return Err(411),
        None => 0,
    };
    let most = if path.contains("/answer/") {
        MAX_ANSWER
    } else {
        MAX_MESSAGE
    };
    if len > most {
        return Err(413);
    }
    let mut body = vec![0; len];
    r.read_exact(&mut body).map_err(|_| 400u16)?;
    Ok(Request {
        method,
        path,
        headers,
        body,
    })
}

impl Post {
    fn lock(&self) -> MutexGuard<'_, HashMap<String, Room>> {
        self.rooms.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Waits until `ready` finds something or the time is up.
    fn wait_for<T>(
        &self,
        long: Duration,
        mut ready: impl FnMut(&mut HashMap<String, Room>) -> Option<T>,
    ) -> Option<T> {
        let end = Instant::now() + long;
        let mut rooms = self.lock();
        loop {
            if let Some(t) = ready(&mut rooms) {
                return Some(t);
            }
            let left = end.checked_duration_since(Instant::now())?;
            rooms = self
                .news
                .wait_timeout(rooms, left)
                .unwrap_or_else(|e| e.into_inner())
                .0;
        }
    }

    fn answer(&self, req: Request, key: Option<&str>, waits: Waits) -> Reply {
        if req.method == "GET" && (req.path == "/" || req.path == "/health") {
            return Reply {
                body: b"{\"app\":\"Nexo relay\",\"v\":1}".to_vec(),
                ..say(200, "")
            };
        }
        let mut parts = req.path.strip_prefix("/r/").unwrap_or("").splitn(2, '/');
        let room = parts.next().unwrap_or("").to_string();
        let what = parts.next().unwrap_or("").to_string();
        let plain = |s: &str, more: &str| {
            s.chars()
                .all(|c| c.is_ascii_alphanumeric() || more.contains(c))
        };
        if req.method != "POST"
            || !(12..=64).contains(&room.len())
            || !plain(&room, "")
            || what.is_empty()
            || what.len() > 40
            || !plain(&what, "-/")
        {
            return say(404, "not found");
        }
        let secret = req
            .headers
            .get("authorization")
            .and_then(|a| a.strip_prefix("Bearer "))
            .unwrap_or("");
        if what == "listen" {
            if key.is_some_and(|k| !same(k, req.headers.get("x-relay-key").map_or("", |k| k))) {
                return say(401, "This relay needs its password.");
            }
            return self.listen(&room, secret, waits.listen);
        }
        if let Some(id) = what.strip_prefix("answer/") {
            let status = req
                .headers
                .get("x-status")
                .and_then(|s| s.parse().ok())
                .filter(|s| (200..600).contains(s))
                .unwrap_or(200);
            let mut rooms = self.lock();
            let Some(r) = rooms.get_mut(&room).filter(|r| same(&r.secret, secret)) else {
                return say(403, "not your room");
            };
            // Only what is still waited for: a late answer is dropped.
            if let Some(slot) = id.parse().ok().and_then(|id: u64| r.answers.get_mut(&id)) {
                *slot = Some((status, req.body));
                drop(rooms);
                self.news.notify_all();
            }
            return say(204, "");
        }
        self.ask(&room, &what, req.body, waits.ask)
    }

    fn listen(&self, room: &str, secret: &str, long: Duration) -> Reply {
        if secret.len() < 20 || secret.len() > 200 {
            return say(401, "no secret");
        }
        {
            let mut rooms = self.lock();
            let now = Instant::now();
            rooms.retain(|_, r| now.duration_since(r.seen) < FORGET);
            if !rooms.contains_key(room) && rooms.len() >= MAX_ROOMS {
                return say(503, "The relay is full.");
            }
            let r = rooms.entry(room.to_string()).or_insert_with(|| Room {
                secret: secret.to_string(),
                seen: now,
                waiting: VecDeque::new(),
                answers: HashMap::new(),
            });
            if !same(&r.secret, secret) {
                return say(403, "not your room");
            }
            r.seen = now;
        }
        let got = self.wait_for(long, |rooms| {
            let r = rooms.get_mut(room)?;
            r.seen = Instant::now();
            r.waiting.pop_front()
        });
        match got {
            Some(m) => Reply {
                status: 200,
                headers: format!("X-Id: {}\r\nX-Path: /{}\r\n", m.id, m.path),
                body: m.body,
            },
            None => say(204, ""),
        }
    }

    fn ask(&self, room: &str, path: &str, body: Vec<u8>, long: Duration) -> Reply {
        const NOT_THERE: &str = "Your computer is not connected to the relay right now.";
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
        let id = NEXT.fetch_add(1, Ordering::Relaxed);
        {
            let mut rooms = self.lock();
            let Some(r) = rooms.get_mut(room).filter(|r| r.seen.elapsed() < AWAY) else {
                return say(503, NOT_THERE);
            };
            if r.waiting.len() >= MAX_WAITING || r.answers.len() >= MAX_WAITING * 2 {
                return say(429, "Too many messages at once.");
            }
            r.answers.insert(id, None);
            r.waiting.push_back(Message {
                id,
                path: path.to_string(),
                body,
            });
        }
        self.news.notify_all();
        let got = self.wait_for(long, |rooms| match rooms.get(room) {
            Some(r) => r.answers.get(&id).cloned().flatten().map(Some),
            None => Some(None),
        });
        if let Some(r) = self.lock().get_mut(room) {
            r.answers.remove(&id);
            r.waiting.retain(|m| m.id != id);
        }
        match got.flatten() {
            Some((status, body)) => Reply {
                body,
                ..say(status, "")
            },
            None => say(504, "Your computer did not answer in time."),
        }
    }
}

fn handle(post: &Post, mut stream: TcpStream, key: Option<&str>, waits: Waits) {
    let _ = stream.set_read_timeout(Some(Duration::from_secs(15)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(15)));
    let reply = match read_request(&stream) {
        Ok(req) => post.answer(req, key, waits),
        Err(status) => say(status, "bad request"),
    };
    let _ = write!(
        stream,
        "HTTP/1.1 {} {}\r\nContent-Type: application/json\r\nCache-Control: no-store\r\n{}Content-Length: {}\r\nConnection: close\r\n\r\n",
        reply.status,
        if reply.status < 300 { "OK" } else { "Error" },
        reply.headers,
        reply.body.len()
    );
    let _ = stream.write_all(&reply.body);
}

/// Serves until the listener fails. `key`: the password computers need to open a room here.
pub fn serve(listener: TcpListener, key: Option<String>, waits: Waits) -> std::io::Result<()> {
    let post = Arc::new(Post::default());
    let key = Arc::new(key);
    let open = Arc::new(AtomicUsize::new(0));
    loop {
        let (mut stream, _) = match listener.accept() {
            Ok(s) => s,
            // One failed connection (or no free file handles for a moment) is no reason to stop.
            Err(_) => {
                std::thread::sleep(Duration::from_millis(100));
                continue;
            }
        };
        if open.fetch_add(1, Ordering::AcqRel) >= MAX_CONNECTIONS {
            open.fetch_sub(1, Ordering::AcqRel);
            let _ = stream
                .write_all(b"HTTP/1.1 503 Error\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
            continue;
        }
        let (post, key, count) = (post.clone(), key.clone(), open.clone());
        let started = std::thread::Builder::new()
            .stack_size(256 * 1024)
            .spawn(move || {
                handle(&post, stream, key.as_deref(), waits);
                count.fetch_sub(1, Ordering::AcqRel);
            });
        if started.is_err() {
            open.fetch_sub(1, Ordering::AcqRel);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ROOM: &str = "ABCDEFGH23456789";
    const SECRET: &str = "a-long-secret-of-the-computer";

    fn start(key: Option<&str>) -> String {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let at = l.local_addr().unwrap().to_string();
        let waits = Waits {
            listen: Duration::from_millis(600),
            ask: Duration::from_millis(600),
        };
        let key = key.map(String::from);
        std::thread::spawn(move || serve(l, key, waits));
        at
    }

    fn call(at: &str, path: &str, headers: &str, body: &str) -> (u16, String, String) {
        let mut s = TcpStream::connect(at).unwrap();
        write!(
            s,
            "POST {path} HTTP/1.1\r\nHost: x\r\n{headers}Content-Length: {}\r\n\r\n{body}",
            body.len()
        )
        .unwrap();
        let mut all = String::new();
        s.read_to_string(&mut all).unwrap();
        let (head, body) = all.split_once("\r\n\r\n").unwrap();
        let status = head.split(' ').nth(1).unwrap().parse().unwrap();
        (status, head.to_string(), body.to_string())
    }

    fn mine() -> String {
        format!("Authorization: Bearer {SECRET}\r\n")
    }

    #[test]
    fn a_message_reaches_the_computer_and_its_answer_comes_back() {
        let at = start(None);
        assert_eq!(
            call(&at, &format!("/r/{ROOM}/task"), "", "hi").0,
            503,
            "nobody listens yet"
        );
        let at2 = at.clone();
        let computer = std::thread::spawn(move || {
            let (s, head, body) = call(&at2, &format!("/r/{ROOM}/listen"), &mine(), "");
            assert_eq!(s, 200);
            assert!(head.contains("X-Path: /task"), "{head}");
            assert_eq!(body, "{\"sealed\":1}");
            let id = head
                .lines()
                .find_map(|l| l.strip_prefix("X-Id: "))
                .unwrap()
                .to_string();
            let h = format!("{}X-Status: 200\r\n", mine());
            assert_eq!(
                call(&at2, &format!("/r/{ROOM}/answer/{id}"), &h, "{\"ok\":1}").0,
                204
            );
        });
        std::thread::sleep(Duration::from_millis(150));
        let (s, _, body) = call(&at, &format!("/r/{ROOM}/task"), "", "{\"sealed\":1}");
        assert_eq!((s, body.as_str()), (200, "{\"ok\":1}"));
        computer.join().unwrap();
    }

    #[test]
    fn a_room_belongs_to_its_computer() {
        let at = start(Some("relay password"));
        let listen = format!("/r/{ROOM}/listen");
        assert_eq!(call(&at, &listen, &mine(), "").0, 401, "no relay password");
        let ok = format!("{}X-Relay-Key: relay password\r\n", mine());
        assert_eq!(call(&at, &listen, &ok, "").0, 204);
        let other =
            "Authorization: Bearer somebody-elses-long-secret\r\nX-Relay-Key: relay password\r\n";
        assert_eq!(call(&at, &listen, other, "").0, 403);
        assert_eq!(call(&at, &format!("/r/{ROOM}/answer/1"), other, "x").0, 403);
        // The computer is known but not listening: the phone hears that it did not answer.
        assert_eq!(call(&at, &format!("/r/{ROOM}/status"), "", "x").0, 504);
    }

    #[test]
    fn odd_requests_are_refused() {
        let at = start(None);
        assert_eq!(call(&at, "/r/short/task", "", "x").0, 404);
        assert_eq!(call(&at, &format!("/r/{ROOM}/a%0d%0ab"), "", "x").0, 404);
        assert_eq!(call(&at, "/", "", "").0, 404);
        let mut s = TcpStream::connect(&at).unwrap();
        write!(
            s,
            "POST /r/{ROOM}/task HTTP/1.1
Content-Length: 999999

"
        )
        .unwrap();
        let mut said = String::new();
        s.read_to_string(&mut said).unwrap();
        assert!(said.starts_with("HTTP/1.1 413"), "{said}");
        assert!(!same("abc", "abd") && !same("abc", "ab") && same("abc", "abc"));
    }
}
