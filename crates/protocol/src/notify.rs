//! Notifications of the server: messages to a phone or another program when something needs the
//! person while no page is open.

use serde::{Deserialize, Serialize};

shared! {
    #[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
    #[serde(rename_all = "camelCase")]
    pub enum NotifyKind {
        /// A topic of ntfy.sh or an ntfy server of one's own.
        Ntfy,
        /// Any address that takes a JSON object by POST.
        Webhook,
    }

    /// The language of the messages: the one the web UI had when they were set up.
    #[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
    #[serde(rename_all = "camelCase")]
    pub enum Language {
        De,
        En,
    }

    /// Where the messages go. The address is a secret: who knows an ntfy topic can read it.
    #[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
    #[serde(rename_all = "camelCase")]
    pub struct NotifyTarget {
        pub kind: NotifyKind,
        pub url: String,
        pub language: Language,
    }

    /// What the web UI shows of it: the address itself never comes back.
    #[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
    #[serde(rename_all = "camelCase")]
    pub struct NotifyStatus {
        /// `None`: no notifications.
        pub kind: Option<NotifyKind>,
        pub host: Option<String>,
        /// Why the last message did not arrive; it is sent again.
        pub last_error: Option<String>,
    }
}
