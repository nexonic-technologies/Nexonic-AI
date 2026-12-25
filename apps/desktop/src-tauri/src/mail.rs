// M88: real email sending through the user's own account (SMTP).
//
// The account (server, port, address) is stored in the sealed memory store; the
// password (an app password for Gmail/iCloud/Outlook) lives only in the OS secret
// store via `keychain`. Nothing is ever sent without the `send_email` tool's
// explicit confirmation, and every sent message is kept in a short local log.

use lettre::message::{header::ContentType, Mailbox};
use lettre::transport::smtp::authentication::Credentials;
use lettre::transport::smtp::client::{Tls, TlsParameters};
use lettre::{Message, SmtpTransport, Transport};
use serde::{Deserialize, Serialize};
use tauri::State;

use crate::keychain::{delete_provider_key, load_provider_key, save_provider_key};
use crate::learn::{load_kv, store_kv};
use crate::AppState;

const ACCOUNT_KEY: &str = "mail.account.v1";
const SENT_KEY: &str = "mail.sent.v1";
const PASSWORD_SLOT: &str = "mail_smtp";
const MAX_SENT_LOG: usize = 50;

#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq, Eq)]
#[serde(rename_all = "camelCase", default)]
pub struct MailAccount {
    /// SMTP server, e.g. `smtp.gmail.com`.
    pub host: String,
    /// 587 (STARTTLS) or 465 (TLS).
    pub port: u16,
    /// `"starttls"` or `"tls"`.
    pub security: String,
    /// Login name, usually the email address.
    pub username: String,
    /// Address the email comes from.
    pub from_address: String,
    /// Name shown to recipients.
    pub from_name: String,
    /// When false, `send_email` keeps opening a draft in the mail app.
    pub send_direct: bool,
    /// M114: Nexo may look into the inbox (it can never change anything there).
    pub read_inbox: bool,
    /// Server for reading; follows from `host` when empty.
    pub imap_host: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MailAccountView {
    pub account: Option<MailAccount>,
    pub has_password: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct SentMail {
    pub to: String,
    pub subject: String,
    pub at: u64,
}

fn clean_host(raw: &str) -> Result<String, String> {
    let host = raw.trim().trim_end_matches('.').to_ascii_lowercase();
    let ok = !host.is_empty()
        && host.len() <= 253
        && host.contains('.')
        && host
            .split('.')
            .all(|l| !l.is_empty() && l.chars().all(|c| c.is_ascii_alphanumeric() || c == '-'));
    if !ok {
        return Err("Enter the mail server name, e.g. smtp.gmail.com.".into());
    }
    Ok(host)
}

/// Checks and normalises an account before it is stored.
pub fn validate(mut a: MailAccount) -> Result<MailAccount, String> {
    a.host = clean_host(&a.host)?;
    a.security = match a.security.trim().to_ascii_lowercase().as_str() {
        "tls" | "ssl" => "tls".into(),
        "starttls" | "" => "starttls".into(),
        _ => return Err("Security must be STARTTLS (port 587) or TLS (port 465).".into()),
    };
    if a.port == 0 {
        a.port = if a.security == "tls" { 465 } else { 587 };
    }
    a.imap_host = if a.imap_host.trim().is_empty() {
        crate::inbox::reading_server(&a.host)
    } else {
        clean_host(&a.imap_host)?
    };
    a.from_address = a.from_address.trim().to_string();
    a.from_address
        .parse::<lettre::Address>()
        .map_err(|_| "Enter the email address messages come from.".to_string())?;
    a.username = a.username.trim().to_string();
    if a.username.is_empty() {
        a.username = a.from_address.clone();
    }
    a.from_name = a
        .from_name
        .replace(['\r', '\n', '"', '<', '>'], " ")
        .trim()
        .chars()
        .take(64)
        .collect();
    Ok(a)
}

fn load_account(state: &AppState) -> Result<Option<MailAccount>, String> {
    let mem = state.memory.lock().map_err(|e| e.to_string())?;
    let a: MailAccount = load_kv(&mem, ACCOUNT_KEY);
    Ok((!a.host.is_empty()).then_some(a))
}

/// The configured account, when the user chose to send directly and a password is saved.
pub fn direct_account(state: &AppState) -> Option<MailAccount> {
    let a = load_account(state).ok().flatten()?;
    if !a.send_direct {
        return None;
    }
    matches!(load_provider_key(PASSWORD_SLOT), Ok(Some(_))).then_some(a)
}

/// The saved account, when the user let Nexo read the inbox.
pub fn reading_account(state: &AppState) -> Option<MailAccount> {
    let mut a = load_account(state).ok().flatten()?;
    if a.imap_host.is_empty() {
        a.imap_host = crate::inbox::reading_server(&a.host);
    }
    a.read_inbox.then_some(a)
}

/// The saved password, straight from the system's key store.
pub fn password() -> Result<zeroize::Zeroizing<String>, String> {
    load_provider_key(PASSWORD_SLOT)?.ok_or_else(|| {
        "Add the email account password (app password) in Settings → Email account.".to_string()
    })
}

fn transport(a: &MailAccount) -> Result<SmtpTransport, String> {
    let password = password()?;
    let tls = TlsParameters::new(a.host.clone()).map_err(|e| format!("TLS setup failed: {e}"))?;
    let builder = SmtpTransport::builder_dangerous(a.host.as_str())
        .port(a.port)
        .tls(if a.security == "tls" {
            Tls::Wrapper(tls)
        } else {
            Tls::Required(tls)
        })
        .timeout(Some(std::time::Duration::from_secs(25)))
        .credentials(Credentials::new(a.username.clone(), password.to_string()));
    Ok(builder.build())
}

/// Builds the message exactly as it will be sent (plain text, UTF-8).
pub fn build_message(
    a: &MailAccount,
    to: &str,
    subject: &str,
    body: &str,
) -> Result<Message, String> {
    let from_addr: lettre::Address = a
        .from_address
        .parse()
        .map_err(|_| "The sender address in Settings is not valid.".to_string())?;
    let to_addr: lettre::Address = to
        .parse()
        .map_err(|_| "The recipient address is not valid.".to_string())?;
    let from = Mailbox::new(
        (!a.from_name.is_empty()).then(|| a.from_name.clone()),
        from_addr,
    );
    Message::builder()
        .from(from)
        .to(Mailbox::new(None, to_addr))
        .subject(subject)
        .header(ContentType::TEXT_PLAIN)
        .body(body.to_string())
        .map_err(|e| format!("Could not build the email: {e}"))
}

/// Sends one email (blocking; call from `spawn_blocking`). Logs it on success.
pub fn send_now(
    state: &AppState,
    a: &MailAccount,
    to: &str,
    subject: &str,
    body: &str,
) -> Result<(), String> {
    let msg = build_message(a, to, subject, body)?;
    transport(a)?
        .send(&msg)
        .map_err(|e| format!("The mail server did not accept the email: {e}"))?;
    // The email is out: a problem with the list below must not look like a failed send.
    let Ok(mut mem) = state.memory.lock() else {
        return Ok(());
    };
    let mut log: Vec<SentMail> = load_kv(&mem, SENT_KEY);
    log.push(SentMail {
        to: to.to_string(),
        subject: subject.chars().take(120).collect(),
        at: crate::now_secs(),
    });
    let start = log.len().saturating_sub(MAX_SENT_LOG);
    log.drain(..start);
    let _ = store_kv(&mut mem, SENT_KEY, &log);
    Ok(())
}

/// Google shows app passwords as four groups of four letters: the spaces are not part
/// of them. Any other password is kept exactly, spaces inside it included.
fn clean_password(p: &str) -> String {
    let p = p.trim();
    let groups: Vec<&str> = p.split_whitespace().collect();
    let app_password = groups.len() == 4
        && groups
            .iter()
            .all(|g| g.len() == 4 && g.chars().all(|c| c.is_ascii_alphabetic()));
    if app_password {
        groups.concat()
    } else {
        p.to_string()
    }
}

#[tauri::command]
pub fn mail_account_get(state: State<'_, AppState>) -> Result<MailAccountView, String> {
    Ok(MailAccountView {
        account: load_account(&state)?,
        has_password: matches!(load_provider_key(PASSWORD_SLOT), Ok(Some(_))),
    })
}

/// Saves the account; a non-empty `password` replaces the stored one (spaces in
/// Google app passwords are removed).
#[tauri::command]
pub fn mail_account_set(
    state: State<'_, AppState>,
    account: MailAccount,
    password: Option<String>,
) -> Result<MailAccountView, String> {
    let account = validate(account)?;
    if let Some(p) = password {
        let clean = clean_password(&p);
        if !clean.is_empty() {
            save_provider_key(PASSWORD_SLOT, &clean)?;
        }
    }
    {
        let mut mem = state.memory.lock().map_err(|e| e.to_string())?;
        store_kv(&mut mem, ACCOUNT_KEY, &account)?;
    }
    mail_account_get(state)
}

#[tauri::command]
pub fn mail_account_clear(state: State<'_, AppState>) -> Result<MailAccountView, String> {
    let _ = delete_provider_key(PASSWORD_SLOT);
    {
        let mut mem = state.memory.lock().map_err(|e| e.to_string())?;
        store_kv(&mut mem, ACCOUNT_KEY, &MailAccount::default())?;
    }
    mail_account_get(state)
}

/// Logs in to the server without sending anything.
#[tauri::command]
pub async fn mail_account_test(state: State<'_, AppState>) -> Result<String, String> {
    let a = load_account(&state)?.ok_or("Save an email account first.")?;
    tauri::async_runtime::spawn_blocking(move || {
        let ok = transport(&a)?
            .test_connection()
            .map_err(|e| format!("Could not sign in to {}: {e}", a.host))?;
        if ok {
            let sending = format!("Signed in to {} as {}.", a.host, a.username);
            if !a.read_inbox {
                return Ok(sending);
            }
            crate::inbox::test(&a).map(|r| format!("{sending} {r}"))
        } else {
            Err(format!("{} did not accept the connection.", a.host))
        }
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub fn mail_sent_list(state: State<'_, AppState>) -> Result<Vec<SentMail>, String> {
    let mem = state.memory.lock().map_err(|e| e.to_string())?;
    let mut log: Vec<SentMail> = load_kv(&mem, SENT_KEY);
    log.reverse();
    Ok(log)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn gmail() -> MailAccount {
        MailAccount {
            host: " SMTP.Gmail.com ".into(),
            port: 0,
            security: "".into(),
            username: "".into(),
            from_address: "owner@example.com".into(),
            from_name: "Owner <x>\r\nBcc: y@z.com".into(),
            send_direct: true,
            ..Default::default()
        }
    }

    #[test]
    fn only_app_password_spaces_are_removed() {
        assert_eq!(clean_password(" abcd efgh ijkl mnop "), "abcdefghijklmnop");
        assert_eq!(clean_password("my dog has fleas9"), "my dog has fleas9");
        assert_eq!(clean_password("  "), "");
    }

    #[test]
    fn validates_and_normalises_accounts() {
        let a = validate(gmail()).unwrap();
        assert_eq!(a.host, "smtp.gmail.com");
        assert_eq!(a.port, 587);
        assert_eq!(a.security, "starttls");
        assert_eq!(a.username, "owner@example.com");
        assert!(!a.from_name.contains('\n') && !a.from_name.contains('<'));

        let tls = validate(MailAccount {
            security: "SSL".into(),
            ..gmail()
        })
        .unwrap();
        assert_eq!((tls.security.as_str(), tls.port), ("tls", 465));

        assert!(validate(MailAccount {
            host: "localhost".into(),
            ..gmail()
        })
        .is_err());
        assert!(validate(MailAccount {
            host: "smtp.gmail.com/evil".into(),
            ..gmail()
        })
        .is_err());
        assert!(validate(MailAccount {
            from_address: "nope".into(),
            ..gmail()
        })
        .is_err());
        assert!(validate(MailAccount {
            security: "none".into(),
            ..gmail()
        })
        .is_err());
    }

    #[test]
    fn builds_a_plain_text_message_with_safe_headers() {
        let a = validate(gmail()).unwrap();
        let msg = build_message(
            &a,
            "ali@example.com",
            "Project update",
            "Hi Ali,\nAll good.",
        )
        .unwrap();
        let raw = String::from_utf8(msg.formatted()).unwrap();
        assert!(raw.contains("To: ali@example.com"));
        assert!(raw.contains("Subject: Project update"));
        assert!(raw.contains("text/plain"));
        assert!(
            !raw.lines()
                .any(|l| l.to_ascii_lowercase().starts_with("bcc:")),
            "no header injection through the display name"
        );
        assert!(build_message(&a, "not an address", "s", "b").is_err());
    }
}
