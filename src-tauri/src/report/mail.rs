//! Building the minutes email, sending it over SMTP, or writing a draft that
//! a mail client (Outlook) opens ready to send.

use lettre::message::header::ContentType;
use lettre::message::{Attachment, Mailbox, MultiPart, SinglePart};
use lettre::transport::smtp::authentication::Credentials;
use lettre::{AsyncSmtpTransport, AsyncTransport, Message, Tokio1Executor};

use crate::domain::report::Recipient;
use crate::error::{AppError, AppResult};
use crate::settings::{Settings, SmtpSecurity};

pub struct Outgoing<'a> {
    pub settings: &'a Settings,
    pub recipients: &'a [Recipient],
    pub subject: &'a str,
    pub body: &'a str,
    /// File name and bytes; None for a plain email.
    pub attachment: Option<(&'a str, Vec<u8>)>,
}

fn mailbox(name: &str, email: &str) -> AppResult<Mailbox> {
    let address = email
        .parse()
        .map_err(|_| AppError::Validation(format!("{email} is not a valid email address")))?;
    Ok(Mailbox::new(
        (!name.is_empty()).then(|| name.to_string()),
        address,
    ))
}

pub fn build(o: Outgoing<'_>) -> AppResult<Message> {
    if o.settings.sender_email.is_empty() {
        return Err(AppError::Validation(
            "Add your name and email (the From address) before sending email".into(),
        ));
    }
    let mut builder = Message::builder()
        .from(mailbox(&o.settings.sender_name, &o.settings.sender_email)?)
        .subject(o.subject);
    for r in o.recipients {
        builder = builder.to(mailbox(&r.name, &r.email)?);
    }
    let built = match o.attachment {
        Some((name, bytes)) => builder.multipart(
            MultiPart::mixed()
                .singlepart(SinglePart::plain(o.body.to_string()))
                .singlepart(
                    Attachment::new(name.to_string())
                        .body(bytes, ContentType::parse("application/pdf").expect("valid")),
                ),
        ),
        None => builder.singlepart(SinglePart::plain(o.body.to_string())),
    };
    built.map_err(|e| AppError::Validation(format!("Could not build the email: {e}")))
}

/// An .eml that Outlook opens as an editable, unsent draft.
pub fn draft(message: &Message) -> Vec<u8> {
    let mut out = b"X-Unsent: 1\r\n".to_vec();
    out.extend(message.formatted());
    out
}

pub async fn send_smtp(
    settings: &Settings,
    password: Option<String>,
    message: Message,
) -> AppResult<()> {
    let smtp = &settings.smtp;
    if smtp.host.is_empty() {
        return Err(AppError::Validation(
            "Set up the SMTP server in Settings first".into(),
        ));
    }
    let failed = |e: lettre::transport::smtp::Error| AppError::Mail(e.to_string());
    let builder = match smtp.security {
        SmtpSecurity::StartTls => {
            AsyncSmtpTransport::<Tokio1Executor>::starttls_relay(&smtp.host).map_err(failed)?
        }
        SmtpSecurity::Tls => {
            AsyncSmtpTransport::<Tokio1Executor>::relay(&smtp.host).map_err(failed)?
        }
        SmtpSecurity::None => AsyncSmtpTransport::<Tokio1Executor>::builder_dangerous(&smtp.host),
    };
    let mut builder = builder.port(smtp.port);
    if !smtp.username.is_empty() {
        let password = password.ok_or_else(|| {
            AppError::Validation("Save the SMTP password in Settings first".into())
        })?;
        builder = builder.credentials(Credentials::new(smtp.username.clone(), password));
    }
    builder.build().send(message).await.map_err(failed)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::io::{BufRead, BufReader, Write};
    use std::net::TcpListener;

    use super::*;

    fn settings(port: u16) -> Settings {
        let mut s = Settings {
            sender_name: "Sam Rivera".into(),
            sender_email: "sam@yourco.example".into(),
            ..Settings::default()
        };
        s.smtp.host = "127.0.0.1".into();
        s.smtp.port = port;
        s.smtp.security = SmtpSecurity::None;
        s
    }

    fn recipients() -> Vec<Recipient> {
        vec![
            Recipient {
                contact_id: "1".into(),
                name: "Dana Whitfield".into(),
                email: "dana@acme.example".into(),
            },
            Recipient {
                contact_id: "2".into(),
                name: "Ravi Menon".into(),
                email: "ravi@yourco.example".into(),
            },
        ]
    }

    fn message(s: &Settings, r: &[Recipient]) -> Message {
        build(Outgoing {
            settings: s,
            recipients: r,
            subject: "Minutes: QBR – Oct 29",
            body: "Attached.",
            attachment: Some((
                "ACME_QBR_2026-10-29_Minutes_v1.pdf",
                b"%PDF-1.7 test".to_vec(),
            )),
        })
        .unwrap()
    }

    #[test]
    fn draft_is_marked_unsent_and_carries_the_pdf() {
        let s = settings(25);
        let eml = String::from_utf8(draft(&message(&s, &recipients()))).unwrap();
        assert!(eml.starts_with("X-Unsent: 1\r\n"));
        assert!(eml.contains(
            "To: \"Dana Whitfield\" <dana@acme.example>, \"Ravi Menon\" <ravi@yourco.example>"
        ));
        assert!(eml.contains("ACME_QBR_2026-10-29_Minutes_v1.pdf"));
        assert!(eml.contains("application/pdf"));
    }

    #[test]
    fn requires_a_sender() {
        let mut s = settings(25);
        s.sender_email.clear();
        let r = recipients();
        let err = build(Outgoing {
            settings: &s,
            recipients: &r,
            subject: "x",
            body: "x",
            attachment: Some(("x.pdf", vec![])),
        });
        assert!(matches!(err, Err(AppError::Validation(_))));
    }

    /// A minimal SMTP server that accepts one message and returns what it got.
    fn fake_smtp() -> (u16, std::thread::JoinHandle<String>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let handle = std::thread::spawn(move || {
            let (stream, _) = listener.accept().unwrap();
            let mut out = stream.try_clone().unwrap();
            let mut reader = BufReader::new(stream);
            let mut transcript = String::new();
            let mut reply = |s: &str| out.write_all(format!("{s}\r\n").as_bytes()).unwrap();
            reply("220 fake ESMTP");
            let mut in_data = false;
            loop {
                let mut line = String::new();
                if reader.read_line(&mut line).unwrap() == 0 {
                    break;
                }
                transcript.push_str(&line);
                if in_data {
                    if line == ".\r\n" {
                        in_data = false;
                        reply("250 queued");
                    }
                    continue;
                }
                let cmd = line.to_ascii_uppercase();
                if cmd.starts_with("EHLO") {
                    reply("250 fake");
                } else if cmd.starts_with("DATA") {
                    in_data = true;
                    reply("354 go ahead");
                } else if cmd.starts_with("QUIT") {
                    reply("221 bye");
                    break;
                } else {
                    reply("250 ok");
                }
            }
            transcript
        });
        (port, handle)
    }

    #[tokio::test]
    async fn sends_over_smtp() {
        let (port, server) = fake_smtp();
        let s = settings(port);
        send_smtp(&s, None, message(&s, &recipients()))
            .await
            .unwrap();
        let transcript = server.join().unwrap();
        assert!(transcript.contains("MAIL FROM:<sam@yourco.example>"));
        assert!(transcript.contains("RCPT TO:<dana@acme.example>"));
        assert!(transcript.contains("RCPT TO:<ravi@yourco.example>"));
        assert!(transcript.contains("ACME_QBR_2026-10-29_Minutes_v1.pdf"));
    }

    #[tokio::test]
    async fn reports_connection_failures() {
        // Nothing listens on this port.
        let port = TcpListener::bind("127.0.0.1:0")
            .unwrap()
            .local_addr()
            .unwrap()
            .port();
        let s = settings(port);
        let err = send_smtp(&s, None, message(&s, &recipients())).await;
        assert!(matches!(err, Err(AppError::Mail(_))), "{err:?}");
    }
}
