//! Which games run on this PC: either started through the wrapper (it leaves a marker, see
//! `markers`) or recognised by a process whose path or command line lies in the game's install
//! folder.

use std::{
    collections::{BTreeMap, HashMap},
    path::PathBuf,
};

use sysinfo::{ProcessRefreshKind, ProcessesToUpdate, RefreshKind, System, UpdateKind};

mod markers;
mod unwrapped;
mod wine;
pub use markers::{Lock, lock, wrapped, wrapped_by_others};
pub use unwrapped::runs_unwrapped;

/// Proton passes Windows paths like `Z:\home\…\steamapps\common\Game\game.exe`.
fn normalize(s: &str) -> String {
    let s = s.replace('\\', "/").to_lowercase();
    s.strip_prefix("z:").map(str::to_string).unwrap_or(s)
}

/// An install folder as a process's command line shows it: normalized, with a trailing `/`.
type Folders = Vec<(String, String)>;

/// Folders right below the root or a home would match nearly everything.
fn folders(installs: &[(String, PathBuf)]) -> Folders {
    installs
        .iter()
        .filter(|(_, dir)| dir.components().count() > 3)
        .map(|(game, dir)| (game.clone(), format!("{}/", normalize(&dir.to_string_lossy()))))
        .collect()
}

/// Which games each process was found to run, by PID and start time: a process's command line
/// and executable do not change, and a PID used again belongs to a process started later.
#[derive(Default)]
struct Seen {
    dirs: Folders,
    processes: HashMap<u32, (u64, Vec<String>)>,
}

/// The games among `dirs` whose folder one of `texts` (command line, executable) lies in.
fn games_of(texts: &[String], dirs: &Folders) -> Vec<String> {
    dirs.iter()
        .filter(|(_, dir)| texts.iter().any(|t| t.contains(dir.as_str())))
        .map(|(game, _)| game.clone())
        .collect()
}

impl Seen {
    /// The games each of `processes` (PID, start time, its texts when needed) runs; only a
    /// process not seen before is examined, and every one again when the folders changed.
    fn recognise<T>(
        &mut self,
        dirs: Folders,
        processes: impl Iterator<Item = (u32, u64, T)>,
        texts: impl Fn(&T) -> Vec<String>,
    ) -> BTreeMap<String, u32> {
        if dirs != self.dirs {
            self.processes.clear();
            self.dirs = dirs;
        }
        let mut now = HashMap::new();
        let mut found = BTreeMap::new();
        for (pid, start, process) in processes {
            let games = match self.processes.remove(&pid) {
                Some((then, games)) if then == start => games,
                _ => games_of(&texts(&process), &self.dirs),
            };
            for game in &games {
                found.entry(game.clone()).or_insert(pid);
            }
            now.insert(pid, (start, games));
        }
        self.processes = now;
        found
    }
}

pub struct Watcher {
    system: System,
    seen: Seen,
}

impl Default for Watcher {
    fn default() -> Self {
        Self {
            // sysinfo 0.40 returns a Result; on Linux it is always Ok
            system: System::new_with_specifics(RefreshKind::nothing()).expect("sysinfo reads the processes"),
            seen: Seen::default(),
        }
    }
}

/// What a process shows of where it runs from: its command line and executable, normalized, and where
/// on the disk what it names in a Wine prefix is.
fn texts_of(process: &sysinfo::Process) -> Vec<String> {
    let mut texts: Vec<String> = process
        .cmd()
        .iter()
        .map(|c| normalize(&c.to_string_lossy()))
        .collect();
    if let Some(exe) = process.exe() {
        texts.push(normalize(&exe.to_string_lossy()));
    }
    texts.extend(wine::places(&texts, process.pid().as_u32()));
    texts
}

impl Watcher {
    /// Reads the processes. Every 5 seconds: only what is matched (command line, executable), read
    /// once per process, and no threads, which share their process's command line and executable.
    fn refresh(&mut self) {
        self.system.refresh_processes_specifics(
            ProcessesToUpdate::All,
            true,
            ProcessRefreshKind::nothing()
                .with_cmd(UpdateKind::OnlyIfNotSet)
                .with_exe(UpdateKind::OnlyIfNotSet)
                .without_tasks(),
        );
    }

    /// Games whose install folder appears in a running process.
    pub fn running(&mut self, installs: &[(String, PathBuf)]) -> BTreeMap<String, u32> {
        self.refresh();
        let dirs = folders(installs);
        let processes = self
            .system
            .processes()
            .iter()
            .map(|(pid, process)| (pid.as_u32(), process.start_time(), process));
        self.seen.recognise(dirs, processes, |p| texts_of(p))
    }
}

impl Watcher {
    /// A running process of one of `programs` (by executable name, or by process name, which
    /// Linux cuts to 15 characters), from the processes `running` just read.
    pub fn program(&self, programs: &[&str]) -> Option<u32> {
        self.system.processes().iter().find_map(|(pid, process)| {
            let exe = process
                .exe()
                .and_then(|e| e.file_name())
                .map(|n| n.to_string_lossy().to_string());
            let name = process.name().to_string_lossy().to_string();
            programs
                .iter()
                .any(|p| exe.as_deref() == Some(*p) || is_process_name(&name, p))
                .then(|| pid.as_u32())
        })
    }
}

/// `name` is what Linux shows for a process of `program`: the first 15 characters.
fn is_process_name(name: &str, program: &str) -> bool {
    let cut: String = program.chars().take(15).collect();
    name == program || name == cut
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn process_names_are_cut_to_15_characters() {
        assert!(is_process_name("eden", "eden"));
        assert!(is_process_name("Ryujinx.Headles", "Ryujinx.Headless.SDL2"));
        assert!(!is_process_name("edenx", "eden"));
        assert!(!is_process_name("Ryujinx.Headles", "Ryujinx"));
    }

    #[test]
    fn a_process_is_examined_once_unless_its_pid_is_used_again_or_the_folders_change() {
        let dirs = |games: &[&str]| -> Folders {
            games
                .iter()
                .map(|g| (g.to_string(), format!("/games/{}/", g.to_lowercase())))
                .collect()
        };
        let examined = std::cell::Cell::new(0);
        let texts = |cmd: &&str| {
            examined.set(examined.get() + 1);
            vec![normalize(cmd)]
        };
        let mut seen = Seen::default();
        let a = (10, 100, "/games/a/a.exe");
        let shell = (11, 100, "/bin/sh");
        let found = seen.recognise(dirs(&["A"]), [a, shell].into_iter(), texts);
        assert_eq!(found, BTreeMap::from([("A".to_string(), 10)]));
        assert_eq!(examined.get(), 2);
        seen.recognise(dirs(&["A"]), [a, shell].into_iter(), texts);
        assert_eq!(examined.get(), 2, "nothing new");
        // PID 10 used again by a process started later.
        let found = seen.recognise(dirs(&["A"]), [(10, 200, "/bin/ls"), shell].into_iter(), texts);
        assert!(found.is_empty());
        assert_eq!(examined.get(), 3);
        // A game installed since: every process is examined again.
        let found = seen.recognise(dirs(&["A", "B"]), [(12, 300, "/games/b/b")].into_iter(), texts);
        assert_eq!(found, BTreeMap::from([("B".to_string(), 12)]));
        assert_eq!(examined.get(), 4);
    }

    #[test]
    fn proton_paths_match_install_dirs() {
        assert_eq!(
            normalize(r"Z:\home\tris\.local\share\Steam\steamapps\common\ELDEN RING\Game\eldenring.exe"),
            "/home/tris/.local/share/steam/steamapps/common/elden ring/game/eldenring.exe"
        );
    }

    /// As Wine shows a game installed in its prefix: the program is Wine's, the game's path the one on
    /// the prefix's drive.
    #[cfg(target_os = "linux")]
    #[test]
    fn a_game_inside_a_prefix_is_recognised_by_its_path_on_the_drive() {
        use std::os::unix::process::CommandExt;
        let dir = tempfile::tempdir().unwrap();
        let game = |prefix: &str| {
            let folder = dir.path().join(prefix).join("drive_c/Games/Hades");
            (prefix.to_string(), folder)
        };
        // A shell waiting for input: `sleep` may be one binary that picks its tool by name.
        let mut child = std::process::Command::new("/bin/sh")
            .arg0(r"C:\Games\Hades\Hades.exe")
            .env("WINEPREFIX", dir.path().join("Mine"))
            .stdin(std::process::Stdio::piped())
            .spawn()
            .unwrap();
        let running = || Watcher::default().running(&[game("Mine"), game("Other")]);
        // Right after `spawn` the child may not have exec'd yet, as below.
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        while running().is_empty() && std::time::Instant::now() < deadline {
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        let running = running();
        child.kill().unwrap();
        child.wait().unwrap();
        assert_eq!(running, BTreeMap::from([("Mine".to_string(), child.id())]));
    }

    /// A real process started from inside an install folder (as Proton starts a game's `.exe`)
    /// is recognised, and no longer once it ended.
    #[test]
    fn a_running_process_inside_an_install_folder_is_recognised() {
        let dir = tempfile::tempdir().unwrap();
        let install = dir.path().join("Games/Some Game/bin");
        std::fs::create_dir_all(&install).unwrap();
        // Keeps the name `sleep`: uutils (Ubuntu 26.04) is one binary that picks its tool by name.
        #[cfg(unix)]
        let (tool, args) = ("/bin/sleep".to_string(), ["30"].as_slice());
        #[cfg(windows)]
        let (tool, args) = (
            format!(r"{}\System32\ping.exe", std::env::var("SystemRoot").unwrap()),
            ["-n", "30", "127.0.0.1"].as_slice(),
        );
        let exe = install.join(std::path::Path::new(&tool).file_name().unwrap());
        std::fs::copy(&tool, &exe).unwrap();
        // A file just written can be briefly "busy" for exec while another test forks (ETXTBSY).
        let mut child = (0..20)
            .find_map(|_| match std::process::Command::new(&exe).args(args).spawn() {
                Err(e) if e.raw_os_error() == Some(26) => {
                    std::thread::sleep(std::time::Duration::from_millis(50));
                    None
                }
                spawned => Some(spawned.unwrap()),
            })
            .expect("the copied binary stayed busy");
        let installs = vec![("Some Game".to_string(), dir.path().join("Games/Some Game"))];
        let mut watcher = Watcher::default();
        // Right after `spawn` the child may not have exec'd yet and still shows the test binary.
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        let mut running = watcher.running(&installs);
        while running.is_empty() && std::time::Instant::now() < deadline {
            std::thread::sleep(std::time::Duration::from_millis(20));
            running = watcher.running(&installs);
        }
        assert_eq!(running.get("Some Game"), Some(&child.id()));
        child.kill().unwrap();
        child.wait().unwrap();
        assert!(watcher.running(&installs).is_empty());
    }
}
