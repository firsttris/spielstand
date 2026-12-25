//! The documents of a Wine profile that are the home's.
//!
//! Plain Wine links a new profile's `Documents` to the desktop's own folder (`dlls/shell32/shellpath.c`,
//! `_SHCreateMyDocumentsSymbolicLink`), which is called in the person's language. Agents up to
//! 0.3.23 named the saves behind that link after the home: `<home>/Dokumente/My Games/…`. Such a name stays,
//! as the content hash holds it. Where the game is in a prefix that has its own documents, and on
//! Windows, it means the file in those.

use super::{PREFIX, WINE_USER};

/// What the documents folder is called (`xdg-user-dirs`, the translations of "Documents" in `po/`).
const NAMES: &[&str] = &[
    "Asiakirjat",
    "Belgeler",
    "Documente",
    "Documenten",
    "Documenti",
    "Documentos",
    "Documents",
    "Dokumen",
    "Dokument",
    "Dokumendid",
    "Dokumentai",
    "Dokumenter",
    "Dokumenti",
    "Dokumentuak",
    "Dokumentumok",
    "Dokumenty",
    "Dokumente",
    "Έγγραφα",
    "Документи",
    "Документы",
    "Дакументы",
    "ドキュメント",
    "文件",
    "文档",
    "문서",
];

/// `<home>/Dokumente/…` as the same file in a prefix with documents of its own; `None` for a path
/// that is not below the home's documents.
pub fn in_prefix(portable: &str) -> Option<String> {
    let (folder, below) = portable.strip_prefix("<home>/")?.split_once('/')?;
    let is_documents = NAMES.contains(&folder) && !below.is_empty();
    is_documents.then(|| format!("{PREFIX}/drive_c/users/{WINE_USER}/Documents/{below}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_what_is_in_the_documents_has_a_place_in_a_prefix() {
        let there = Some("<prefix>/drive_c/users/<user>/Documents/My Games/G/a".to_string());
        for folder in ["Documents", "Dokumente"] {
            assert_eq!(in_prefix(&format!("<home>/{folder}/My Games/G/a")), there);
        }
        for other in [
            "<home>/Zomboid/Saves/a",
            "<home>/Documents",
            "<prefix>/drive_c/users/<user>/Documents/a",
            "<root:games>/Documents/a",
        ] {
            assert_eq!(in_prefix(other), None, "{other}");
        }
    }
}
