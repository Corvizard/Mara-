//! Email verification for sign-ups (plan 0021 step 3b): the server mails a 6-digit code
//! through the admin's outgoing mail account (SMTP). A home server can't deliver mail by
//! itself (port 25 is blocked, home addresses land in spam), so it borrows one.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use lettre::message::Mailbox;
use lettre::message::header::ContentType;
use lettre::transport::smtp::authentication::Credentials;
use lettre::{AsyncSmtpTransport, AsyncTransport, Message, Tokio1Executor};
use serde::{Deserialize, Serialize};

/// The outgoing mail account, from config.json.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
pub struct Smtp {
    /// e.g. smtp.gmail.com
    pub host: String,
    /// 465 (TLS from the start) or 587 (STARTTLS).
    pub port: u16,
    pub user: String,
    /// Kept in config.json (owner-only); never shown back by the server.
    pub password: String,
    /// The sender, e.g. `Mara <me@example.com>`.
    pub from: String,
}

/// Common providers: (name, host, port). The admin page offers them.
pub const PRESETS: &[(&str, &str, u16)] = &[
    ("Gmail (app password)", "smtp.gmail.com", 465),
    ("Outlook / Hotmail", "smtp-mail.outlook.com", 587),
    ("Yahoo", "smtp.mail.yahoo.com", 465),
    ("iCloud", "smtp.mail.me.com", 587),
    ("Fastmail", "smtp.fastmail.com", 465),
    (
        "Proton Mail (Bridge or SMTP token)",
        "smtp.protonmail.ch",
        587,
    ),
];

/// Longest email address accepted (RFC 5321 path limit).
pub const MAX_ADDRESS: usize = 254;

/// A valid address, lower-cased: one account per address, whatever the case.
pub fn normalize_address(s: &str) -> Option<String> {
    let s = s.trim().to_lowercase();
    (s.len() <= MAX_ADDRESS && s.parse::<lettre::Address>().is_ok() && !s.contains(['<', '>']))
        .then_some(s)
}

/// Sends mail. Tests use [`Outbox`]; servers use [`Smtp`].
pub trait Mailer: Send + Sync {
    fn send<'a>(
        &'a self,
        to: &'a str,
        subject: &'a str,
        body: String,
    ) -> std::pin::Pin<Box<dyn std::future::Future<Output = Result<(), String>> + Send + 'a>>;
}

impl Mailer for Smtp {
    fn send<'a>(
        &'a self,
        to: &'a str,
        subject: &'a str,
        body: String,
    ) -> std::pin::Pin<Box<dyn std::future::Future<Output = Result<(), String>> + Send + 'a>> {
        Box::pin(async move {
            let from: Mailbox = self
                .from
                .parse()
                .map_err(|_| "the sender address in the mail settings isn't valid")?;
            let to: Mailbox = to.parse().map_err(|_| "not a valid email address")?;
            let msg = Message::builder()
                .from(from)
                .to(to)
                .subject(subject)
                .header(ContentType::TEXT_PLAIN)
                .body(body)
                .map_err(|e| e.to_string())?;
            self.transport()?
                .send(msg)
                .await
                .map_err(|e| format!("the mail server refused: {e}"))?;
            Ok(())
        })
    }
}

impl Smtp {
    fn transport(&self) -> Result<AsyncSmtpTransport<Tokio1Executor>, String> {
        // Always encrypted: implicit TLS on 465, otherwise STARTTLS (required, not optional).
        let builder = if self.port == 465 {
            AsyncSmtpTransport::<Tokio1Executor>::relay(&self.host)
        } else {
            AsyncSmtpTransport::<Tokio1Executor>::starttls_relay(&self.host)
        }
        .map_err(|e| format!("mail server {}: {e}", self.host))?;
        Ok(builder
            .port(self.port)
            .credentials(Credentials::new(self.user.clone(), self.password.clone()))
            .timeout(Some(Duration::from_secs(20)))
            .build())
    }
}

/// Records mail instead of sending it (tests).
#[derive(Default)]
pub struct Outbox(pub Mutex<Vec<(String, String)>>);

impl Mailer for Outbox {
    fn send<'a>(
        &'a self,
        to: &'a str,
        _subject: &'a str,
        body: String,
    ) -> std::pin::Pin<Box<dyn std::future::Future<Output = Result<(), String>> + Send + 'a>> {
        self.0.lock().unwrap().push((to.to_owned(), body));
        Box::pin(async { Ok(()) })
    }
}

/// Which mailer to use: a fixed one (tests) or the SMTP account in the settings.
#[derive(Clone, Default)]
pub struct Mail(pub Option<Arc<dyn Mailer>>);

/// The verification mail.
pub fn code_mail(user: &str, code: &str) -> (String, String) {
    (
        format!("Your Mara code: {code}"),
        format!(
            "Your code to finish creating the Mara account \"{user}\" is:\n\n    {code}\n\n\
             It works for 15 minutes. If you didn't ask for it, ignore this mail."
        ),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn addresses_are_checked_and_case_folded() {
        assert_eq!(
            normalize_address(" Ann@Example.COM ").as_deref(),
            Some("ann@example.com")
        );
        for bad in ["", "ann", "ann@", "@x.com", "a b@x.com", "<a@x.com>"] {
            assert!(normalize_address(bad).is_none(), "{bad}");
        }
        assert!(normalize_address(&format!("{}@x.com", "a".repeat(260))).is_none());
    }
}
