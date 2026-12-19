//! RFC 6047 iMIP (iCalendar Message-Based Interoperability Protocol) outbound email hook
//! for delivering CalDAV Scheduling (RFC 6638) iTIP invitations, replies, and cancellations
//! to external attendees who do not reside on this `davbay` server.

use std::time::Duration;

use async_trait::async_trait;
use serde::Serialize;
use tokio::sync::Mutex;

/// An outbound RFC 6047 iMIP scheduling message destined for an external email recipient.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ImipMessage {
    pub sender: String,
    pub recipient: String,
    pub method: String,
    pub uid: String,
    pub summary: Option<String>,
    pub ical_data: String,
}

impl ImipMessage {
    /// Format this iTIP payload as an RFC 5322 + RFC 6047 `text/calendar` MIME email message.
    pub fn to_rfc5322_mime(&self) -> String {
        let subject = match &self.summary {
            Some(s) if !s.is_empty() => format!("{}: {s}", self.method.to_ascii_uppercase()),
            _ => format!("Calendar {}", self.method.to_ascii_uppercase()),
        };
        format!(
            "From: <{sender}>
             To: <{recipient}>
             Subject: {subject}
             MIME-Version: 1.0
             Content-Type: text/calendar; charset=\"utf-8\"; method={method}
             Content-Transfer-Encoding: 8bit
             
             {body}",
            sender = self.sender,
            recipient = self.recipient,
            method = self.method.to_ascii_uppercase(),
            body = self.ical_data,
        )
    }
}

/// Pluggable outbound iMIP mailer trait for external CalDAV attendees.
#[async_trait]
pub trait ImipMailer: Send + Sync + std::fmt::Debug {
    /// Deliver an iMIP scheduling message to an external attendee.
    async fn send_itip(&self, msg: ImipMessage) -> Result<(), String>;
}

/// Default no-op iMIP mailer used when no external SMTP/HTTP mail relay is configured.
#[derive(Debug, Default, Clone)]
pub struct NoopImipMailer;

#[async_trait]
impl ImipMailer for NoopImipMailer {
    async fn send_itip(&self, msg: ImipMessage) -> Result<(), String> {
        tracing::info!(
            sender = %msg.sender,
            recipient = %msg.recipient,
            method = %msg.method,
            uid = %msg.uid,
            "no external iMIP mailer configured; skipping external delivery"
        );
        Err("external iMIP delivery not configured".into())
    }
}

/// In-memory recording iMIP mailer for testing and inspection.
#[derive(Debug, Default)]
pub struct RecordingImipMailer {
    sent: Mutex<Vec<ImipMessage>>,
}

impl RecordingImipMailer {
    /// Create a new empty recording mailer.
    pub fn new() -> Self {
        Self::default()
    }

    /// Return a snapshot of all recorded iMIP messages.
    pub async fn sent_messages(&self) -> Vec<ImipMessage> {
        self.sent.lock().await.clone()
    }
}

#[async_trait]
impl ImipMailer for RecordingImipMailer {
    async fn send_itip(&self, msg: ImipMessage) -> Result<(), String> {
        tracing::info!(
            sender = %msg.sender,
            recipient = %msg.recipient,
            method = %msg.method,
            uid = %msg.uid,
            "recorded outbound iMIP message"
        );
        self.sent.lock().await.push(msg);
        Ok(())
    }
}

/// HTTP webhook iMIP mailer that relays RFC 6047 MIME payloads to an external mail submission
/// service (such as `mxwire` / `mailox` outbound API) with bounded timeouts.
#[derive(Debug, Clone)]
pub struct WebhookImipMailer {
    endpoint: String,
    bearer_token: Option<String>,
    client: reqwest::Client,
}

impl WebhookImipMailer {
    /// Create a new webhook-based iMIP mailer targeting `endpoint`.
    pub fn new(endpoint: impl Into<String>, bearer_token: Option<String>) -> Result<Self, String> {
        let client = reqwest::Client::builder()
            .timeout(Duration::from_secs(10))
            .build()
            .map_err(|e| format!("failed to build HTTP client: {e}"))?;
        Ok(Self {
            endpoint: endpoint.into(),
            bearer_token,
            client,
        })
    }
}

#[derive(Serialize)]
struct WebhookPayload<'a> {
    sender: &'a str,
    recipient: &'a str,
    method: &'a str,
    uid: &'a str,
    mime_message: String,
}

#[async_trait]
impl ImipMailer for WebhookImipMailer {
    async fn send_itip(&self, msg: ImipMessage) -> Result<(), String> {
        let payload = WebhookPayload {
            sender: &msg.sender,
            recipient: &msg.recipient,
            method: &msg.method,
            uid: &msg.uid,
            mime_message: msg.to_rfc5322_mime(),
        };
        let body = serde_json::to_string(&payload)
            .map_err(|e| format!("failed to serialize iMIP payload: {e}"))?;
        let mut req = self
            .client
            .post(&self.endpoint)
            .header(reqwest::header::CONTENT_TYPE, "application/json")
            .body(body);
        if let Some(ref tok) = self.bearer_token {
            req = req.bearer_auth(tok);
        }
        let resp = req
            .send()
            .await
            .map_err(|e| format!("iMIP webhook request failed: {e}"))?;
        if resp.status().is_success() {
            Ok(())
        } else {
            Err(format!("iMIP webhook returned HTTP {}", resp.status()))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn builds_rfc6047_imip_mime_and_records_delivery() {
        let mailer = RecordingImipMailer::new();
        let msg = ImipMessage {
            sender: "alice@example.com".into(),
            recipient: "external@partner.org".into(),
            method: "REQUEST".into(),
            uid: "imip-1@example.com".into(),
            summary: Some("Partner Review".into()),
            ical_data: "BEGIN:VCALENDAR
METHOD:REQUEST
END:VCALENDAR
"
            .into(),
        };
        let mime = msg.to_rfc5322_mime();
        assert!(mime.contains(r#"Content-Type: text/calendar; charset="utf-8"; method=REQUEST"#));
        assert!(mime.contains("To: <external@partner.org>"));
        assert!(mime.contains("Subject: REQUEST: Partner Review"));

        mailer.send_itip(msg).await.expect("record ok");
        assert_eq!(mailer.sent_messages().await.len(), 1);
    }
}
