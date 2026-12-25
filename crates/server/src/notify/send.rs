//! Sends one message.

use std::time::Duration;

use reqwest::{Client, Url};
use serde_json::{Value, json};
use spielstand_protocol::NotifyKind;

use super::{
    message::Message,
    target::{Target, topic},
};

/// Follows no redirect: a `POST` would become a `GET` of the page behind it, whose answer says
/// nothing about the message.
pub fn client() -> Client {
    Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(Duration::from_secs(15))
        .user_agent(concat!("spielstand-server/", env!("CARGO_PKG_VERSION")))
        .build()
        .expect("http client")
}

/// ntfy takes JSON at the server's root with the topic inside (docs.ntfy.sh/publish,
/// "Publish as JSON"); in headers, a title could hold no umlauts.
fn ntfy(url: &Url, message: &Message) -> (Url, Value) {
    let mut body = json!({
        "topic": topic(url).unwrap_or_default(),
        "title": message.title,
        "message": message.message,
    });
    if let Some(click) = &message.url {
        body["click"] = json!(click);
    }
    let mut root = url.clone();
    if let Ok(mut path) = root.path_segments_mut() {
        path.pop();
    }
    (root, body)
}

/// The error names no address: it is shown in the web UI and logged, and the address is a secret.
pub async fn send(http: &Client, target: &Target, message: &Message) -> anyhow::Result<()> {
    let (url, body) = match target.given.kind {
        NotifyKind::Ntfy => ntfy(&target.url, message),
        NotifyKind::Webhook => (target.url.clone(), serde_json::to_value(message)?),
    };
    let answer = http
        .post(url)
        .json(&body)
        .send()
        .await
        .and_then(|answer| answer.error_for_status())
        .map_err(|e| anyhow::Error::new(e.without_url()))?;
    anyhow::ensure!(
        answer.status().is_success(),
        "the address redirects ({}); enter the one it leads to",
        answer.status()
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_ntfy_topic_becomes_part_of_the_body_and_the_access_stays_in_the_address() {
        let message = Message {
            title: "t".into(),
            message: "m".into(),
            url: Some("http://s/".into()),
            notices: vec![],
        };
        let of = |url: &str| ntfy(&Url::parse(url).unwrap(), &message);
        let (url, body) = of("https://ntfy.sh/saves");
        assert_eq!(url.as_str(), "https://ntfy.sh/");
        assert_eq!(
            body,
            json!({ "topic": "saves", "title": "t", "message": "m", "click": "http://s/" })
        );
        let (url, body) = of("https://:tk_x@home.lan/ntfy/saves");
        assert_eq!(url.as_str(), "https://:tk_x@home.lan/ntfy");
        assert_eq!(body["topic"], "saves");
    }
}
