//! The words of a message, in the language the person set it up in.

use serde::Serialize;
use spielstand_protocol::Language;

/// One thing that needs the person.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase", tag = "kind")]
pub enum Notice {
    Conflict {
        game: String,
        title: String,
    },
    Overwritten {
        game: String,
        title: String,
        device: String,
    },
    MirrorFailing {
        error: String,
    },
    DeviceAbsent {
        device: String,
        days: i64,
    },
}

impl Notice {
    /// The game's id, when it is about one.
    pub fn game(&self) -> Option<&str> {
        match self {
            Self::Conflict { game, .. } | Self::Overwritten { game, .. } => Some(game),
            Self::MirrorFailing { .. } | Self::DeviceAbsent { .. } => None,
        }
    }

    fn text(&self, language: Language) -> String {
        match (language, self) {
            (Language::De, Self::Conflict { title, .. }) => {
                format!("{title} wurde auf zwei PCs gespielt. Wähle, mit welchem Stand es weitergeht.")
            }
            (Language::En, Self::Conflict { title, .. }) => {
                format!("{title} was played on two PCs. Choose which state continues.")
            }
            (Language::De, Self::Overwritten { title, device, .. }) => format!(
                "Bei {title} hat auf {device} ein anderes Programm einen älteren Stand über einen neueren gelegt."
            ),
            (Language::En, Self::Overwritten { title, device, .. }) => {
                format!("On {device}, another program put an older save of {title} over a newer one.")
            }
            (Language::De, Self::MirrorFailing { error }) => {
                format!("Die Kopie außer Haus schlägt fehl: {error}")
            }
            (Language::En, Self::MirrorFailing { error }) => format!("The offsite copy fails: {error}"),
            (Language::De, Self::DeviceAbsent { device, days }) => {
                format!("{device} war seit {days} Tagen nicht verbunden.")
            }
            (Language::En, Self::DeviceAbsent { device, days }) => {
                format!("{device} has not been connected for {days} days.")
            }
        }
    }
}

/// A message as it is sent; `url` leads to the page that settles it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Message {
    pub title: String,
    pub message: String,
    pub url: Option<String>,
    /// For programs: what the text says, one by one.
    pub notices: Vec<Notice>,
}

pub fn of(notices: Vec<Notice>, language: Language, url: Option<String>) -> Message {
    let lines: Vec<String> = notices.iter().map(|n| n.text(language)).collect();
    Message {
        title: match language {
            Language::De => "Spielstand braucht dich",
            Language::En => "Spielstand needs you",
        }
        .into(),
        message: lines.join("\n"),
        url,
        notices,
    }
}

/// Sent when the address is entered: it shows that messages arrive.
pub fn hello(language: Language, url: Option<String>) -> Message {
    let (title, message) = match language {
        Language::De => (
            "Benachrichtigungen sind an",
            "Spielstand meldet sich hier, wenn etwas dich braucht.",
        ),
        Language::En => (
            "Notifications are on",
            "Spielstand writes here when something needs you.",
        ),
    };
    Message {
        title: title.into(),
        message: message.into(),
        url,
        notices: vec![],
    }
}
