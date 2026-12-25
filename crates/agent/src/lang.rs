//! The language the agent speaks: that of the session, as the desktop and other programs read it,
//! or the one in `SPIELSTAND_LANG`. German for a German session, English for any other.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lang {
    De,
    En,
}

/// The language for an environment. The first variable that is set decides, as in `locale(7)`.
fn from_env(var: impl Fn(&str) -> Option<String>) -> Lang {
    let set = ["SPIELSTAND_LANG", "LC_ALL", "LC_MESSAGES", "LANG"]
        .into_iter()
        .find_map(|name| var(name).filter(|value| !value.is_empty()));
    match set {
        Some(value) if value.to_lowercase().starts_with("de") => Lang::De,
        _ => Lang::En,
    }
}

/// Windows sets no `LANG`: there it is the language chosen for the account (`de-DE`).
#[cfg(all(windows, not(test)))]
fn of_the_system(name: &str) -> Option<String> {
    use windows_sys::Win32::Globalization::GetUserDefaultLocaleName;
    const LOCALE_NAME_MAX_LENGTH: usize = 85;
    let mut text = [0_u16; LOCALE_NAME_MAX_LENGTH];
    // SAFETY: writes at most as many units as it is told there are.
    let length = unsafe { GetUserDefaultLocaleName(text.as_mut_ptr(), text.len() as i32) };
    let end = usize::try_from(length).ok()?.checked_sub(1)?;
    (name == "LANG").then(|| String::from_utf16_lossy(&text[..end]))
}

#[cfg(all(not(windows), not(test)))]
fn of_the_system(_: &str) -> Option<String> {
    None
}

/// It does not change while the agent runs.
#[cfg(not(test))]
pub fn lang() -> Lang {
    static LANG: std::sync::OnceLock<Lang> = std::sync::OnceLock::new();
    *LANG.get_or_init(|| from_env(|name| std::env::var(name).ok().or_else(|| of_the_system(name))))
}

#[cfg(test)]
thread_local! {
    static TEST_LANG: std::cell::Cell<Lang> = const { std::cell::Cell::new(Lang::De) };
}

/// The tests read the same on every machine: German, unless one asks for English.
#[cfg(test)]
pub fn lang() -> Lang {
    TEST_LANG.get()
}

#[cfg(test)]
pub fn in_english<T>(run: impl FnOnce() -> T) -> T {
    TEST_LANG.set(Lang::En);
    let result = run();
    TEST_LANG.set(Lang::De);
    result
}

/// The German or the English text.
pub fn pick(de: &'static str, en: &'static str) -> &'static str {
    match lang() {
        Lang::De => de,
        Lang::En => en,
    }
}

/// `format!` with the German and the English text side by side, so neither is forgotten.
#[macro_export]
macro_rules! say {
    ($de:literal, $en:literal $(, $($arg:tt)*)?) => {
        match $crate::lang::lang() {
            $crate::lang::Lang::De => format!($de $(, $($arg)*)?),
            $crate::lang::Lang::En => format!($en $(, $($arg)*)?),
        }
    };
}

#[cfg(test)]
mod tests {
    use super::*;

    fn of(vars: &[(&str, &str)]) -> Lang {
        from_env(|name| {
            vars.iter()
                .find(|(n, _)| *n == name)
                .map(|(_, value)| value.to_string())
        })
    }

    #[test]
    fn the_session_decides_and_the_own_variable_wins() {
        assert_eq!(of(&[("LANG", "de_AT.UTF-8")]), Lang::De);
        assert_eq!(of(&[("LANG", "en_US.UTF-8")]), Lang::En);
        assert_eq!(of(&[]), Lang::En);
        assert_eq!(of(&[("LANG", "de_DE.UTF-8"), ("LC_ALL", "C.UTF-8")]), Lang::En);
        assert_eq!(of(&[("LANG", "de_DE.UTF-8"), ("LC_ALL", "")]), Lang::De);
        assert_eq!(
            of(&[("LANG", "de_DE.UTF-8"), ("SPIELSTAND_LANG", "en")]),
            Lang::En
        );
    }
}
