//! The documents of a Wine profile that are the home's.
//!
//! Plain Wine links a new profile's `Documents` to the desktop's own folder (`dlls/shell32/shellpath.c`,
//! `_SHCreateMyDocumentsSymbolicLink`), which is called in the person's language. Agents up to
//! 0.3.23 named the saves behind that link after the home: `<home>/Dokumente/My Games/…`. Such a name stays,
//! as the content hash holds it, and can mean the documents of a prefix or of Windows
//! (`agent/src/home_documents.rs`).

/// What the documents folder is called (`xdg-user-dirs`, the translations of "Documents" in `po/`).
pub const NAMES: &[&str] = &[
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

/// The documents of the profile a game uses in a prefix.
pub const IN_PREFIX: &str = "<prefix>/drive_c/users/<user>/Documents";

/// The home's documents (`<home>/Dokumente`), if the file `portable` is in them.
pub fn folder_of(portable: &str) -> Option<&str> {
    let (folder, below) = portable.strip_prefix("<home>/")?.split_once('/')?;
    let is_documents = NAMES.contains(&folder) && !below.is_empty();
    is_documents.then(|| &portable[..portable.len() - below.len() - 1])
}

/// What is below `folder` in a path, if it is in that.
fn below<'a>(portable: &'a str, folder: &str) -> Option<&'a str> {
    let (above, rest) = portable.split_at_checked(folder.len())?;
    let below = rest.strip_prefix('/')?;
    above.eq_ignore_ascii_case(folder).then_some(below)
}

/// Whether the file `portable` is in the documents of a prefix.
pub fn is_in_prefix(portable: &str) -> bool {
    below(portable, IN_PREFIX).is_some()
}

/// A file in `folder`, the home's documents, as the same one in a prefix.
pub fn to_prefix(portable: &str, folder: &str) -> Option<String> {
    let below = portable.strip_prefix(folder)?.strip_prefix('/')?;
    Some(format!("{IN_PREFIX}/{below}"))
}

/// The other way round.
pub fn to_home(portable: &str, folder: &str) -> Option<String> {
    Some(format!("{folder}/{}", below(portable, IN_PREFIX)?))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_what_is_in_the_documents_has_a_place_in_a_prefix() {
        let there = "<prefix>/drive_c/users/<user>/Documents/My Games/G/a";
        for folder in ["<home>/Documents", "<home>/Dokumente"] {
            let at_home = format!("{folder}/My Games/G/a");
            assert_eq!(folder_of(&at_home), Some(folder));
            assert_eq!(to_prefix(&at_home, folder).as_deref(), Some(there));
            assert_eq!(to_home(there, folder), Some(at_home));
        }
        for other in [
            "<home>/Zomboid/Saves/a",
            "<home>/Documents",
            "<root:games>/Documents/a",
            there,
        ] {
            assert_eq!(folder_of(other), None, "{other}");
        }
        assert!(is_in_prefix(there) && is_in_prefix(&there.replace("Documents", "documents")));
        for other in [
            "<prefix>/drive_c/users/Public/Documents/a",
            "<prefix>/drive_c/users/<user>/Documents2/a",
            "<prefix>/drive_c/ö",
            "<home>/Documents/a",
        ] {
            assert!(!is_in_prefix(other), "{other}");
        }
    }
}
