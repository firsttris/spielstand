//! Whether a game runs that this launch wrapper did not start. What started the wrapper names the
//! game's folder as well, in the command it was given: the wrapper's ancestors (Steam's reaper,
//! a shell), and programs that are not, as with `flatpak-spawn --host`; those show the wrapper's
//! call in their command line.

use std::collections::HashMap;

use super::{Folders, Watcher, folders, games_of, texts_of};

/// What a process shows: its parent and its texts (see `texts_of`).
struct Shown {
    parent: Option<u32>,
    texts: Vec<String>,
}

/// `texts` hold a call of `spielstand-agent … launch`, as arguments or within one (`sh -c "…"`).
fn calls_the_wrapper(texts: &[String]) -> bool {
    let line = texts.join(" ");
    let words = |s: &str| -> Vec<String> {
        s.split(|c: char| c.is_whitespace() || c == '"' || c == '\'')
            .map(str::to_string)
            .collect()
    };
    line.split_once("spielstand-agent")
        .is_some_and(|(_, rest)| words(rest).iter().any(|word| word == "launch"))
}

/// `pid` and the processes it descends from.
fn line_of(pid: u32, processes: &HashMap<u32, Shown>) -> Vec<u32> {
    let mut line = vec![pid];
    while let Some(parent) = processes.get(&line[line.len() - 1]).and_then(|p| p.parent)
        && !line.contains(&parent)
    {
        line.push(parent);
    }
    line
}

/// One of `processes` runs from `dirs` and is neither the wrapper `me` nor what started it.
fn any_unwrapped(processes: &HashMap<u32, Shown>, me: u32, dirs: &Folders) -> bool {
    let own = line_of(me, processes);
    processes.iter().any(|(pid, shown)| {
        !own.contains(pid) && !games_of(&shown.texts, dirs).is_empty() && !calls_the_wrapper(&shown.texts)
    })
}

/// A process runs from one of the `installs`, apart from this one and what started it.
pub fn runs_unwrapped(installs: &[(String, std::path::PathBuf)]) -> bool {
    let mut watcher = Watcher::default();
    watcher.refresh();
    let processes = watcher.system.processes().iter().map(|(pid, process)| {
        let shown = Shown {
            parent: process.parent().map(|p| p.as_u32()),
            texts: texts_of(process),
        };
        (pid.as_u32(), shown)
    });
    any_unwrapped(&processes.collect(), std::process::id(), &folders(installs))
}

#[cfg(test)]
mod tests {
    use super::*;

    const GAME: &str = "/home/deck/games/hades/hades.exe";

    /// (PID, parent, arguments)
    fn runs(processes: &[(u32, u32, &[&str])]) -> bool {
        let shown = processes.iter().map(|(pid, parent, args)| {
            let texts = args.iter().map(|a| a.to_string()).collect();
            let parent = Some(*parent);
            (*pid, Shown { parent, texts })
        });
        let dirs = vec![("Hades".to_string(), "/home/deck/games/hades/".to_string())];
        any_unwrapped(&shown.collect(), 20, &dirs)
    }

    const WRAPPER: (u32, u32, &[&str]) = (
        20,
        10,
        &["/home/deck/.local/bin/spielstand-agent", "launch", GAME],
    );

    #[test]
    fn the_wrapper_and_what_started_it_are_not_the_game() {
        // The reaper got only the game's path, not the call: an ancestor all the same.
        assert!(!runs(&[(1, 0, &["init"]), (10, 1, &["reaper", GAME]), WRAPPER]));
        let host: &[&str] = &["flatpak-spawn", "--host", "spielstand-agent", "launch", GAME];
        assert!(!runs(&[(5, 1, host), (10, 1, &["session-helper"]), WRAPPER]));
        let shell: &[&str] = &[
            "sh",
            "-c",
            "\"/home/deck/.local/bin/spielstand-agent\" launch /home/deck/games/hades/hades.exe",
        ];
        assert!(!runs(&[(5, 1, shell), WRAPPER]));
    }

    #[test]
    fn a_game_somebody_else_started_is_the_game() {
        assert!(runs(&[(5, 1, &["proton", "run", GAME]), WRAPPER]));
        // Started by the same shell
        assert!(runs(&[(10, 1, &["sh"]), (5, 10, &[GAME]), WRAPPER]));
        let other: &[&str] = &["spielstand-agent", "sync", GAME];
        assert!(runs(&[(5, 1, other), WRAPPER]), "no launch");
    }
}
