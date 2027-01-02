//! Random play on two or three PCs against a real server. Whatever happens (offline play,
//! missed session ends, any answer or none to conflict questions, another program copying
//! saves between the PCs, choices in the web UI made on what it showed some steps before), every
//! save state an agent ever saw must end up as a version. In backup mode, additionally, the
//! agent must never change a save on any disk. A choice in the web UI moves the head exactly when
//! the game is still in the state the chooser showed; "keep both" also only when no save slot was
//! changed on both sides, and then holds each slot as the side that changed it. No conflict is
//! left open between two states that hold the same saves.
//!
//! Each PC has two agents, as in life: the service and the launch wrapper are processes of their
//! own, with only the files and the database in common. Whatever changes a save here in the
//! end is the agent loading the server's current state: a step that leaves the disk changed
//! leaves it with exactly that, and while a game runs no step changes it. A PC's uploads can fail
//! while the server answers everything else, and so can its question whether the server knows a
//! state.
//!
//! The power can go in the middle of a load: whichever agent comes first afterwards, the mixture it
//! left never becomes a version; the disk has the whole state from before again, unless something
//! else changed the saves meanwhile.
//!
//! Old versions are also removed in between, at once or after their time in the trash. Only that
//! may take a state away, never one that is in use, and an older save that comes back never
//! becomes the current state unless a game wrote it or a person chose it. A version loaded by hand
//! is what everything goes on from: what the PC had by then and sends later is no more than kept.
//!
//! The server can lose its data and be rebuilt from a mirror that ends earlier. What only it had is
//! gone then; what a PC still holds is not, and is never replaced there unasked.
//!
//! A part of the runs has the saves in a Wine prefix, whose folder every other PC spells differently and
//! whose documents some have in the home; some of these histories an older agent began.
//!
//! `SPIELSTAND_SIM_CASES` sets the number of runs (CI: 64, nightly: thousands).

mod common;

use common::{GAME, Pc, STAGED, WRITTEN, pc, server, server_contents};
use proptest::prelude::*;
use spielstand_core::{pack::sha256_hex, retention::Policy};
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};

use spielstand_agent::{Agent, Choice, Mode, journal, pass::Pass, running};
use spielstand_protocol::{FileEntry, SeenState, paths};
use spielstand_server::{gc, known, versions};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Run {
    Sync,
    Backup,
}

#[derive(Clone, Debug)]
enum Op {
    /// Start, play in one of the two save slots, end, through the wrapper; the service may look at
    /// the game while it runs, before and after it saved.
    Play(usize, Choice, usize, bool),
    /// Without the server: play in a slot, end; then the PC is back online and catches up.
    PlayAway(usize, usize),
    /// A slot changes, but the session end is missed (crash, power cut).
    Missed(usize, usize),
    /// The PC loses or regains the server.
    Toggle(usize),
    /// The server begins or stops refusing the PC's uploads; everything else works.
    ToggleUploads(usize),
    /// The server begins or stops failing to say whether it knows a state of the PC.
    ToggleKnown(usize),
    /// Someone plays in every slot on the second PC. Then an agent of the first one syncs, and
    /// if it loads a state the power goes: before anything is written, or with the slots marked
    /// here still as they were.
    PowerCut(usize, usize, Process, Option<[bool; SLOTS]>),
    /// The background service runs its catch-up.
    Background(usize),
    /// The file watcher saw a change and the files went quiet.
    Observe(usize),
    /// The game's log next to the saves changes, comes or (`false`) goes: no progress, and never a
    /// reason to take a state for another one.
    Log(usize, bool),
    /// Another program (Stellwerk, Syncthing, a copy by hand) copies the save from one PC to
    /// another, whatever either of them holds.
    Copy(usize, usize),
    /// Another program puts back a state some PC had before, all slots of it.
    PutBack(usize, usize),
    /// The same while the server is not reachable, seen by the agent before it is again.
    PutBackAway(usize, usize),
    /// A session that ends with a state some PC had before: a new game starts with the same bytes.
    StartOver(usize, Choice, usize),
    /// The person loads a version there is on a PC, in the web UI, whatever that PC could not
    /// send yet.
    LoadByHand(usize, usize),
    /// Retention: what is old and not in use goes to the trash, and (if true) out of it for good.
    Retention(bool),
    /// The mirror has everything the server has now.
    Mirror,
    /// The server is lost and rebuilt from the mirror.
    Rebuild,
    /// The web UI's conflict chooser is opened (or reloaded) and shows the game as it is now.
    OpenChooser,
    /// The person clicks one of the states the chooser showed, whatever happened since.
    Choose(usize),
    /// The person clicks "keep both" on what the chooser showed, whatever happened since.
    KeepBoth,
    /// The chooser is opened and the person decides right away: choice `Some(k)` or keep both.
    DecideNow(Option<usize>),
}

/// Where the saves are.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Place {
    /// In the home folder, under the same name on every PC.
    Home,
    /// In a Wine prefix, where each PC's folder is spelled in its own way.
    #[cfg(unix)]
    Prefix(Older),
    /// A native version of the game in the home's documents and a Windows one in a prefix that has its
    /// own, with a file of the same name: slot 0 and slot 1. On the PCs marked here the first is found
    /// through the link of another prefix. An older agent (`agent`) or this one saw the beginning.
    #[cfg(unix)]
    Two {
        plain: [bool; 3],
        agent: bool,
        begins: Begins,
    },
}

/// How the history of a game with saves in two places begins.
#[cfg(unix)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Begins {
    WithBoth,
    /// With the home's save alone; the prefix's comes when someone plays there. At the end the home's
    /// goes on the first PC, and the game begins anew in the prefix.
    AtHome,
    /// With both, then the one of the home goes.
    LeavingHome,
}

/// What an agent up to 0.3.23 and plain Wine left on the PCs with a prefix.
#[cfg(unix)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Older {
    /// The PCs whose `Documents` in the prefix is a link to the ones of the home.
    linked: [bool; 3],
    /// The history began with that agent: the names are those behind the link, if pc0 has one, and
    /// none of the PCs noted them.
    agent: bool,
}

#[cfg(unix)]
const SPELLINGS: [&str; 2] = ["My Games/EldenRing", "my games/eldenring"];

/// Which of a PC's agents takes a step.
#[derive(Clone, Copy, Debug)]
enum Process {
    Service,
    Wrapper,
}

/// Every game in the simulation keeps two save slots, one file each.
const SLOTS: usize = 2;

fn choice() -> impl Strategy<Value = Choice> {
    prop_oneof![Just(Choice::Mine), Just(Choice::Theirs), Just(Choice::NoAnswer)]
}

fn process() -> impl Strategy<Value = Process> {
    prop_oneof![Just(Process::Service), Just(Process::Wrapper)]
}

/// Mostly the PC's own slot (two people, one slot each), sometimes the other one.
fn slot(p: usize) -> impl Strategy<Value = usize> {
    prop_oneof![3 => Just(p % SLOTS), 1 => Just((p + 1) % SLOTS)]
}

fn op(pcs: usize) -> impl Strategy<Value = Op> {
    prop_oneof![
        4 => (0..pcs, choice(), any::<bool>())
            .prop_flat_map(|(p, c, looks)| slot(p).prop_map(move |s| Op::Play(p, c, s, looks))),
        2 => (0..pcs).prop_flat_map(|p| slot(p).prop_map(move |s| Op::PlayAway(p, s))),
        1 => (0..pcs).prop_flat_map(|p| slot(p).prop_map(move |s| Op::Missed(p, s))),
        2 => (0..pcs).prop_map(Op::Toggle),
        1 => (0..pcs).prop_map(Op::ToggleUploads),
        2 => (0..pcs, 0..8usize).prop_map(|(p, k)| Op::LoadByHand(p, k)),
        1 => (0..pcs).prop_map(Op::ToggleKnown),
        2 => (0..pcs, 0..pcs, process(), proptest::option::weighted(0.8, any::<[bool; SLOTS]>()))
            .prop_map(|(p, other, process, old)| Op::PowerCut(p, other, process, old)),
        2 => (0..pcs).prop_map(Op::Background),
        2 => (0..pcs).prop_map(Op::Observe),
        3 => (0..pcs, any::<bool>()).prop_map(|(p, there)| Op::Log(p, there)),
        2 => (0..pcs, 0..pcs).prop_map(|(a, b)| Op::Copy(a, b)),
        2 => (0..pcs, 0..64usize).prop_map(|(p, k)| Op::PutBack(p, k)),
        1 => (0..pcs, 0..64usize).prop_map(|(p, k)| Op::PutBackAway(p, k)),
        1 => (0..pcs, choice(), 0..64usize).prop_map(|(p, c, k)| Op::StartOver(p, c, k)),
        2 => any::<bool>().prop_map(Op::Retention),
        2 => Just(Op::Mirror),
        2 => Just(Op::Rebuild),
        3 => Just(Op::OpenChooser),
        2 => (0..4usize).prop_map(Op::Choose),
        2 => Just(Op::KeepBoth),
        2 => proptest::option::of(0..4usize).prop_map(Op::DecideNow),
    ]
}

/// The mode, the number of PCs, whether they start in step (the game was synced on every PC
/// before) or each with nothing, and what happens.
fn scenario() -> impl Strategy<Value = (Run, usize, bool, Vec<Op>)> {
    (
        prop_oneof![Just(Run::Sync), Just(Run::Backup)],
        2usize..=3,
        any::<bool>(),
    )
        .prop_flat_map(|(run, n, in_step)| {
            (
                Just(run),
                Just(n),
                Just(in_step),
                proptest::collection::vec(op(n), 1..30),
            )
        })
}

/// The save files of a PC, by name.
type Slots = BTreeMap<String, String>;

struct World {
    server: common::Server,
    run: Run,
    pcs: Vec<Pc>,
    /// The launch wrapper of each PC.
    wrappers: Vec<Agent>,
    online: Vec<bool>,
    /// Whose uploads go through.
    uploads: Vec<bool>,
    /// Who learns whether the server knows a state.
    known: Vec<bool>,
    /// Every state an agent must keep.
    written: Vec<String>,
    /// One pass per PC for the whole history: background syncs and observations share the
    /// heads it fetched for as long as it lets them (see `pass`).
    passes: Vec<Arc<Pass>>,
    /// A change nobody looked at yet, per PC and slot; overwriting it erases it before anyone
    /// could.
    unobserved: Vec<[Option<String>; SLOTS]>,
    /// Every state a PC was in when its agent looked.
    states: Vec<Slots>,
    /// Versions a PC had not sent when it loaded another one by hand.
    set_aside: BTreeSet<String>,
    /// The saves the loads that were cut off found, per PC: an agent may put them back. Several when
    /// the power went again before the first one was settled.
    cut_off: Vec<Vec<BTreeMap<String, String>>>,
    /// What the first of these loads was bringing, per PC.
    loading: Vec<Slots>,
    /// Says whether the agent of the next step died while it settled the load cut off before, which
    /// is the first thing it does: it had not asked the server anything.
    died_settling: Option<Arc<AtomicBool>>,
    /// What the last of them left on the disk, if that is neither state.
    halfway: Vec<Option<Slots>>,
    /// Every mixture such a load left, which must never be a version.
    mixtures: Vec<BTreeMap<String, String>>,
    /// What the conflict chooser shows: the game's detail when it was opened.
    shown: Option<serde_json::Value>,
    mirror: Option<Mirrored>,
    /// The state on a PC that a rebuilt server does not have, until it is a version again and nobody
    /// has to choose about it any more.
    only_here: Vec<Option<Slots>>,
    /// The state on a PC that retention took because a rebuilt server had not heard yet that the PC
    /// holds it, until it is a version again.
    let_go: Vec<Option<Slots>>,
}

/// The versions of the game with their place in the history, as the mirror has them.
struct Mirrored {
    head: String,
    versions: Vec<(String, bool)>,
    open: Vec<String>,
}

impl World {
    fn agent(&self, p: usize, process: Process) -> Agent {
        let agent = match process {
            Process::Service => &self.pcs[p].agent,
            Process::Wrapper => &self.wrappers[p],
        };
        if self.online[p] {
            agent.clone()
        } else {
            common::offline(agent)
        }
    }

    /// Something not the agent replaces save slot `slot` on `p`.
    fn replace(&mut self, p: usize, slot: usize, content: &str, new_state: bool) {
        if let Some(erased) = self.unobserved[p][slot].take() {
            self.written.retain(|w| *w != erased);
        }
        self.pcs[p].write_slot(slot, content);
        if new_state {
            self.written.push(content.to_string());
            self.unobserved[p][slot] = Some(content.to_string());
        }
    }

    /// Something not the agent brings a whole earlier state back to `p`.
    fn put_back(&mut self, p: usize, k: usize) {
        let Some(state) = (!self.states.is_empty()).then(|| self.states[k % self.states.len()].clone())
        else {
            return;
        };
        for slot in 0..SLOTS {
            let file = self.pcs[p].slot_file(slot);
            let name = format!("ER000{slot}.sl2");
            // Whatever is there and was not looked at yet is erased, as in `replace`.
            self.replace(p, slot, state.get(&name).map_or("", String::as_str), false);
            if !state.contains_key(&name) {
                std::fs::remove_file(file).unwrap();
            }
        }
        // A state of its own now, whatever it was before. But the agent goes by the files alone: one
        // that looks like the load cut off here is undone like it, and stays in its version.
        self.mixtures.retain(|m| *m != state);
        self.halfway[p] = self.looks_half_loaded(p, &state).then_some(state);
    }

    /// `state` has some slots as the load cut off on `p` found them and the others as it brought them.
    fn looks_half_loaded(&self, p: usize, state: &Slots) -> bool {
        let loaded = &self.loading[p];
        self.cut_off[p].first().is_some_and(|found| {
            let mut names = found.keys().chain(loaded.keys()).chain(state.keys());
            state != found
                && state != loaded
                && names.all(|n| state.get(n) == found.get(n) || state.get(n) == loaded.get(n))
        })
    }

    /// [`World::agent_step`], after which no older save may be the current state: something else
    /// than a game brought it, and nobody chose it.
    async fn unasked_step<F, Fut>(&mut self, p: usize, label: &str, step: F) -> Result<(), String>
    where
        F: FnOnce(Agent) -> Fut,
        Fut: std::future::Future<Output = Result<(), String>>,
    {
        let (before, seen) = (head(&self.server).await, seen_contents(&self.server).await);
        let disk = self.pcs[p].read_slots();
        let only_here = self.only_here[p].as_ref() == Some(&disk) && self.cut_off[p].is_empty();
        self.agent_step((p, Process::Service), label, step).await?;
        if only_here && self.pcs[p].read_slots() != disk {
            // It waited here all along, since someone loaded another version instead: it is sent, and
            // that choice stands, as without a rebuilt server.
            let now = version_with(&self.server, &disk).await;
            if !now.is_some_and(|id| self.set_aside.contains(&id)) {
                return Err(format!("{label}: {disk:?} was only on pc{p} and was replaced"));
            }
        }
        match head(&self.server).await {
            Some(now) if Some(&now.0) != before.as_ref().map(|(id, ..)| id) => {
                let (id, content, trigger) = now;
                if trigger != "session" && seen.contains(&content) {
                    return Err(format!("{label}: the older save {id} became the current state"));
                }
            }
            _ => {}
        }
        Ok(())
    }

    /// What was on one PC only and is a version nobody has to choose about any more.
    async fn forget_settled(&mut self) {
        for only_here in &mut self.only_here {
            if let Some(slots) = only_here
                && is_settled(&self.server, slots).await
            {
                *only_here = None;
            }
        }
    }

    /// Runs an agent step, whatever it does to the disk. What was on it before, which this
    /// returns, has to be kept from then on.
    async fn kept_step<F, Fut>(
        &mut self,
        (p, process): (usize, Process),
        label: &str,
        step: F,
    ) -> Result<Slots, String>
    where
        F: FnOnce(Agent) -> Fut,
        Fut: std::future::Future<Output = Result<(), String>>,
    {
        let before = self.pcs[p].read_slots();
        step(self.agent(p, process)).await.or_else(|e| {
            // While the uploads fail it says so, and looks again later.
            match !self.uploads[p] && e.contains("is not uploaded yet") {
                true => Ok(()),
                false => Err(format!("{label}: {e}")),
            }
        })?;
        // An agent that died while it settled an earlier load had not looked at the saves yet.
        let died_settling = self.died_settling.take();
        let died_settling = died_settling.is_some_and(|died| died.load(Ordering::SeqCst));
        if !died_settling {
            self.unobserved[p] = Default::default();
        }
        // What half a load brought is in the version it came from, for as long as that is kept.
        let halfway = self.halfway[p].as_ref() == Some(&before);
        // Without the server the agent cannot know that a state it had sent is gone there.
        let asked = self.online[p] && !died_settling;
        let unaware = !asked && self.only_here[p].as_ref() == Some(&before);
        // Nor what retention took; and in sync mode a PC that is behind only leaves it.
        let left = (!self.online[p] || self.run == Run::Sync) && self.let_go[p].as_ref() == Some(&before);
        let looked = !died_settling && !halfway && !unaware && !left;
        for content in before.values().filter(|_| looked) {
            if !self.written.contains(content) {
                self.written.push(content.clone());
            }
        }
        if !before.is_empty() && !self.states.contains(&before) && !self.mixtures.contains(&before) {
            self.states.push(before.clone());
        }
        self.forget_settled().await;
        for let_go in &mut self.let_go {
            if let Some(slots) = let_go
                && version_with(&self.server, slots).await.is_some()
            {
                *let_go = None;
            }
        }
        one_side_per_line(&self.server)
            .await
            .map_err(|e| format!("{label}: {e}"))?;
        in_use_is_kept(&self.server)
            .await
            .map_err(|e| format!("{label}: {e}"))?;
        set_aside_changes_nothing(&self.server, &self.set_aside)
            .await
            .map_err(|e| format!("{label}: {e}"))?;
        Ok(before)
    }

    /// [`World::kept_step`], after which the disk is the same, or, in sync mode, holds the server's
    /// current state.
    async fn agent_step<F, Fut>(
        &mut self,
        (p, process): (usize, Process),
        label: &str,
        step: F,
    ) -> Result<(), String>
    where
        F: FnOnce(Agent) -> Fut,
        Fut: std::future::Future<Output = Result<(), String>>,
    {
        let before = self.kept_step((p, process), label, step).await?;
        let after = self.pcs[p].read_slots();
        let put_back = std::mem::take(&mut self.cut_off[p]).contains(&after);
        if after == before || put_back {
            return Ok(());
        }
        if self.run == Run::Backup {
            return Err(format!(
                "{label}: backup mode changed pc{p}'s saves from {before:?} to {after:?}"
            ));
        }
        self.holds_the_head(p)
            .await
            .map_err(|e| format!("{label}: pc{p}'s saves went from {before:?} to {after:?}, {e}"))
    }

    async fn holds_the_head(&self, p: usize) -> Result<(), String> {
        let after = self.pcs[p].read_slots();
        let head = match head(&self.server).await {
            Some((id, ..)) => files_of(&self.server, &id).await,
            None => BTreeMap::new(),
        };
        let expected: BTreeMap<String, String> = head
            .iter()
            .filter(|(path, _)| !is_log(path))
            .map(|(path, sha)| (slot_name(path), sha.clone()))
            .collect();
        let hashes: BTreeMap<String, String> = after
            .iter()
            .map(|(name, content)| (name.clone(), sha256_hex(content.as_bytes())))
            .collect();
        match hashes == expected {
            true => Ok(()),
            false => Err("which is not the head".into()),
        }
    }
}

/// pc0 plays both slots and uploads; the others get the same files (loaded, or in backup mode
/// copied by the other program) and record them.
async fn start_in_step(w: &mut World, place: Place) -> Result<(), String> {
    let slots = slots_at_the_start(place);
    for slot in 0..slots {
        w.replace(0, slot, &format!("start slot {slot}"), true);
    }
    let was_older = is_from_older_agent(place);
    if was_older {
        as_older_agent(&w.pcs[0], place).await;
    }
    w.agent_step((0, Process::Wrapper), "start", |a| async move {
        a.after_session(GAME, 60)
            .await
            .map(|_| ())
            .map_err(|e| format!("{e:#}"))
    })
    .await?;
    for p in 1..w.pcs.len() {
        if w.run == Run::Backup {
            for slot in 0..slots {
                w.replace(p, slot, &format!("start slot {slot}"), false);
            }
        }
        w.agent_step((p, Process::Service), "start", |a| async move {
            a.sync_game(GAME, Mode::Background)
                .await
                .map(|_| ())
                .map_err(|e| format!("{e:#}"))
        })
        .await?;
    }
    for pc in w.pcs.iter().filter(|_| was_older) {
        forget_names(pc).await;
    }
    if leaves_home(place) {
        std::fs::remove_file(w.pcs[0].slot_file(0)).unwrap();
        play(w, 0, (1, "played on in the prefix"), false, "start").await?;
    }
    Ok(())
}

#[cfg(unix)]
fn slots_at_the_start(place: Place) -> usize {
    match place {
        Place::Two {
            begins: Begins::AtHome,
            ..
        } => 1,
        _ => SLOTS,
    }
}

#[cfg(unix)]
fn leaves_home(place: Place) -> bool {
    matches!(
        place,
        Place::Two {
            begins: Begins::LeavingHome,
            ..
        }
    )
}

/// The home's save goes on the first PC, and the game begins anew in the prefix, for whose documents
/// the names of the home's stand from then on. That replaces nobody's save.
#[cfg(unix)]
async fn begin_anew_in_the_prefix(w: &World) -> Result<(), String> {
    for pc in w.pcs.iter().chain(&w.pcs) {
        sync_after_flush(pc.agent.clone()).await?;
    }
    let first = &w.pcs[0];
    if !first.read_slots().keys().eq(["ER0000.sl2"]) {
        return Ok(());
    }
    let before: Vec<Slots> = w.pcs.iter().map(Pc::read_slots).collect();
    std::fs::remove_file(first.slot_file(0)).unwrap();
    first.write_slot(1, "begun anew");
    for pc in w.pcs.iter().chain(&w.pcs) {
        sync_after_flush(pc.agent.clone()).await?;
    }
    let after: Vec<Slots> = w.pcs.iter().map(Pc::read_slots).collect();
    let begun = Slots::from([("ER0001.sl2".to_string(), "begun anew".to_string())]);
    let is_kept = server_contents(&w.server, GAME)
        .await
        .contains(&"begun anew".into());
    match is_kept && after[0] == begun && after[1..] == before[1..] {
        true => Ok(()),
        false => Err(format!(
            "begun anew (a version: {is_kept}): {before:?} became {after:?}"
        )),
    }
}

#[cfg(unix)]
fn is_from_older_agent(place: Place) -> bool {
    match place {
        Place::Home => false,
        Place::Prefix(older) => older.agent,
        Place::Two { agent, .. } => agent,
    }
}

/// The start on `pc`, as an older agent sent it.
#[cfg(unix)]
async fn as_older_agent(pc: &Pc, place: Place) {
    if matches!(place, Place::Two { .. }) {
        common::wine::back_up_two_places_as_before(pc, slots_at_the_start(place)).await;
        pc.agent.flush().await.unwrap();
        return;
    }
    let below = match place {
        Place::Prefix(older) if older.linked[0] => "<home>/Dokumente",
        _ => "<prefix>/drive_c/users/<user>/Documents",
    };
    common::wine::back_up_as_before(pc, &format!("{below}/{}", SPELLINGS[0])).await;
    pc.agent.flush().await.unwrap();
}

#[cfg(unix)]
use common::wine::{forget_names, slot_name};

#[cfg(not(unix))]
fn is_from_older_agent(_: Place) -> bool {
    false
}

#[cfg(not(unix))]
async fn as_older_agent(_: &Pc, _: Place) {}

#[cfg(not(unix))]
fn slots_at_the_start(_: Place) -> usize {
    SLOTS
}

#[cfg(not(unix))]
fn leaves_home(_: Place) -> bool {
    false
}

#[cfg(not(unix))]
fn slot_name(portable: &str) -> String {
    portable.rsplit('/').next().unwrap().to_string()
}

#[cfg(not(unix))]
async fn forget_names(_: &Pc) {}

/// The game is played through the wrapper: `saved` is a slot and what it holds at the end. If the
/// service `looks` while the game runs, it changes nothing.
async fn play(
    w: &mut World,
    p: usize,
    (slot, content): (usize, &str),
    looks: bool,
    label: &str,
) -> Result<(), String> {
    let running = running::lock(&w.pcs[p].agent.dirs, GAME).unwrap();
    w.agent_step((p, Process::Wrapper), label, |a| async move {
        a.prepare_launch(GAME).await;
        Ok(())
    })
    .await?;
    if looks {
        service_looks(w, p, label).await?;
    }
    w.replace(p, slot, content, true);
    if looks {
        service_looks(w, p, label).await?;
    }
    w.agent_step((p, Process::Wrapper), label, |a| async move {
        a.after_session(GAME, 60)
            .await
            .map(|_| ())
            .map_err(|e| format!("{e:#}"))
    })
    .await?;
    drop(running);
    Ok(())
}

/// An agent dies during a load; `old` are the slots it had not come to, `None`: it had not
/// begun. Without a newer state to load this is a sync like any other.
async fn power_cut(
    w: &mut World,
    (p, process): (usize, Process),
    old: Option<[bool; SLOTS]>,
    label: &str,
) -> Result<(), String> {
    let unsettled = w.cut_off[p].clone();
    let found = w.pcs[p].read_slots();
    let settles_first = !journal::games(&w.pcs[p].agent.dirs).is_empty();
    let died = w.pcs[p].cut_power_at(if old.is_some() { WRITTEN } else { STAGED });
    w.died_settling = (settles_first && old.is_none()).then(|| died.clone());
    let synced = died.clone();
    w.agent_step((p, process), label, |a| async move {
        match process {
            Process::Service => a.sync_game(GAME, Mode::Background).await,
            Process::Wrapper => Ok(a.prepare_launch(GAME).await),
        }
        .map(|_| ())
        .or_else(|e| match synced.load(Ordering::SeqCst) {
            true => Ok(()),
            false => Err(format!("{e:#}")),
        })
    })
    .await?;
    w.pcs[p].power_is_back();
    if !died.load(Ordering::SeqCst) {
        return Ok(());
    }
    let loaded = w.pcs[p].read_slots();
    if unsettled.is_empty() {
        w.loading[p] = loaded.clone();
    }
    // What the load replaced is only known here if no other one was cut off before it; then the
    // disk is left as the agent left it.
    let old = old.filter(|_| unsettled.is_empty());
    for slot in (0..SLOTS).filter(|slot| old.is_some_and(|old| old[*slot])) {
        let file = w.pcs[p].slot_file(slot);
        let name = format!("ER000{slot}.sl2");
        match found.get(&name) {
            Some(content) => std::fs::write(file, content).unwrap(),
            None => drop(std::fs::remove_file(file)),
        }
    }
    let left = w.pcs[p].read_slots();
    // Also when the agent died before it undid the load cut off before: that is what is still there.
    let still_halfway = left == found && w.halfway[p].as_ref() == Some(&found);
    w.halfway[p] = (still_halfway || left != found && left != loaded).then(|| left.clone());
    // One of the two may be a state someone made before by copying; also one that is no version now, as
    // the PC that holds it did not send it yet.
    let is_mixture = left != found && left != loaded && !w.states.contains(&left);
    if is_mixture && version_with(&w.server, &left).await.is_none() {
        w.mixtures.push(left);
    }
    w.cut_off[p] = [unsettled, vec![found]].concat();
    Ok(())
}

/// The newest version that holds exactly `slots`.
async fn version_with(s: &common::Server, slots: &Slots) -> Option<String> {
    versions_with(s, slots).await.into_iter().next()
}

/// Every version that holds exactly `slots`, the newest first.
async fn versions_with(s: &common::Server, slots: &Slots) -> Vec<String> {
    let wanted: Slots = slots
        .iter()
        .map(|(name, content)| (name.clone(), sha256_hex(content.as_bytes())))
        .collect();
    let detail = s.game(GAME).await;
    // "Keep both" makes a mixture on purpose.
    let versions = detail["versions"].as_array().into_iter().flatten();
    let taken = versions.filter(|v| v["meta"]["mergedFrom"].is_null());
    let mut found = vec![];
    for id in taken.filter_map(|v| v["meta"]["id"].as_str()) {
        let files = files_of(s, id)
            .await
            .into_iter()
            .filter(|(path, _)| !is_log(path));
        let by_name: Slots = files.map(|(path, sha)| (slot_name(&path), sha)).collect();
        if by_name == wanted {
            found.push(id.to_string());
        }
    }
    found
}

async fn service_looks(w: &mut World, p: usize, label: &str) -> Result<(), String> {
    let before = w.pcs[p].read_slots();
    let pass = w.passes[p].clone();
    w.agent_step((p, Process::Service), label, |a| async move {
        a.sync_in(GAME, Mode::Background, Some(&pass))
            .await
            .map(|_| ())
            .map_err(|e| format!("{e:#}"))
    })
    .await?;
    match w.pcs[p].read_slots() == before {
        true => Ok(()),
        false => Err(format!(
            "{label}: the service changed pc{p}'s saves while the game ran"
        )),
    }
}

/// Whether a log can change on `p` now: there are saves it is next to, and no load to settle.
fn may_log(w: &World, p: usize, place: Place) -> bool {
    slots_at_the_start(place) == SLOTS && w.cut_off[p].is_empty() && !w.pcs[p].read_slots().is_empty()
}

fn is_log(portable: &str) -> bool {
    portable.ends_with(".log")
}

/// The PC finds the server again: the outbox, if its uploads go through, then the game.
async fn back_online(agent: Agent) -> Result<(), String> {
    let _ = agent.flush().await;
    agent
        .sync_game(GAME, Mode::Background)
        .await
        .map(|_| ())
        .map_err(|e| format!("{e:#}"))
}

#[expect(
    clippy::too_many_lines,
    reason = "from before the check; to be split in a pull request of its own"
)]
async fn run(run: Run, n: usize, in_step: bool, ops: Vec<Op>, place: Place) -> Result<(), String> {
    let s = server().await;
    let mut pcs: Vec<Pc> = vec![];
    for i in 0..n {
        let name = format!("pc{i}");
        pcs.push(match place {
            Place::Home => pc(&s, &name, false).await,
            #[cfg(unix)]
            Place::Prefix(older) => {
                let pc = common::pc_in_prefix(&s, &name, SPELLINGS[i % SPELLINGS.len()]).await;
                if older.linked[i] {
                    common::wine::link_documents(&pc, "Dokumente");
                }
                pc
            }
            #[cfg(unix)]
            Place::Two { plain, .. } => common::wine::pc_with_two_places(&s, &name, plain[i]).await,
        });
    }
    if run == Run::Backup {
        let refs: Vec<&Pc> = pcs.iter().collect();
        s.set_mode(GAME, Some("backup"), &refs).await;
    }
    let mut w = World {
        server: s,
        run,
        pcs,
        wrappers: vec![],
        online: vec![true; n],
        uploads: vec![true; n],
        known: vec![true; n],
        written: vec![],
        unobserved: vec![Default::default(); n],
        states: vec![],
        set_aside: BTreeSet::new(),
        cut_off: vec![vec![]; n],
        loading: vec![Slots::new(); n],
        died_settling: None,
        halfway: vec![None; n],
        mixtures: vec![],
        shown: None,
        mirror: None,
        only_here: vec![None; n],
        let_go: vec![None; n],
        passes: vec![],
    };
    w.passes = passes(&w.pcs);
    for pc in &w.pcs {
        w.wrappers.push(pc.other_process().await);
    }
    if in_step {
        start_in_step(&mut w, place).await?;
    }

    for (step, op) in ops.iter().enumerate() {
        let label = format!("step {step} {op:?}");
        let is_decision = matches!(op, Op::Choose(_) | Op::KeepBoth | Op::DecideNow(_));
        match op.clone() {
            Op::Play(p, answer, slot, looks) => {
                w.pcs[p].ui.answers.lock().unwrap().push_back(answer);
                let content = format!("pc{p} step {step} slot {slot}");
                play(&mut w, p, (slot, &content), looks, &label).await?;
            }
            Op::PlayAway(p, slot) => {
                let online = w.online[p];
                w.online[p] = false;
                let content = format!("pc{p} step {step} slot {slot} away");
                play(&mut w, p, (slot, &content), false, &label).await?;
                w.online[p] = true;
                w.unasked_step(p, &label, back_online).await?;
                w.online[p] = online;
            }
            Op::Missed(p, slot) => {
                let content = format!("pc{p} step {step} slot {slot} unsaved");
                w.replace(p, slot, &content, true);
            }
            Op::Toggle(p) => w.online[p] = !w.online[p],
            Op::ToggleUploads(p) => {
                w.uploads[p] = !w.uploads[p];
                w.server.accept_uploads(&w.pcs[p], w.uploads[p]);
            }
            Op::ToggleKnown(p) => {
                w.known[p] = !w.known[p];
                w.server.accept(paths::KNOWN, &w.pcs[p], w.known[p]);
            }
            Op::PowerCut(p, other, process, old) => {
                for slot in (0..SLOTS).filter(|_| other != p) {
                    let content = format!("pc{other} step {step} slot {slot}");
                    play(&mut w, other, (slot, &content), false, &label).await?;
                }
                power_cut(&mut w, (p, process), old, &label).await?;
            }
            Op::Background(p) if w.online[p] => {
                let pass = w.passes[p].clone();
                w.unasked_step(p, &label, |a| async move {
                    a.sync_in(GAME, Mode::Background, Some(&pass))
                        .await
                        .map(|_| ())
                        .map_err(|e| format!("{e:#}"))
                })
                .await?;
            }
            Op::Background(_) => {}
            Op::Observe(p) => {
                let pass = w.passes[p].clone();
                w.unasked_step(p, &label, |a| async move {
                    a.observe_in(GAME, Some(&pass))
                        .await
                        .map(|_| ())
                        .map_err(|e| format!("{e:#}"))
                })
                .await?;
            }
            // What tells a load that was cut off from a new state is the files as they were left.
            Op::Log(p, there) if may_log(&w, p, place) => {
                let content = format!("pc{p} step {step} log");
                w.pcs[p].write_log(there.then_some(&content));
            }
            Op::Log(..) => {}
            Op::Copy(a, b) if a != b => {
                for slot in 0..SLOTS {
                    if let Ok(content) = std::fs::read_to_string(w.pcs[a].slot_file(slot)) {
                        w.replace(b, slot, &content, false);
                    }
                }
                // Whatever that made is a state of its own now.
                let copied = w.pcs[b].read_slots();
                w.mixtures.retain(|m| *m != copied);
                w.halfway[b] = None;
            }
            Op::Copy(..) => {}
            Op::PutBack(p, k) => w.put_back(p, k),
            Op::PutBackAway(p, k) => {
                let online = w.online[p];
                w.put_back(p, k);
                w.online[p] = false;
                w.unasked_step(p, &label, |a| async move {
                    a.sync_game(GAME, Mode::Background)
                        .await
                        .map(|_| ())
                        .map_err(|e| format!("{e:#}"))
                })
                .await?;
                w.online[p] = true;
                w.unasked_step(p, &label, back_online).await?;
                w.online[p] = online;
            }
            Op::StartOver(p, answer, k) => {
                w.pcs[p].ui.answers.lock().unwrap().push_back(answer);
                w.agent_step((p, Process::Wrapper), &label, |a| async move {
                    a.prepare_launch(GAME).await;
                    Ok(())
                })
                .await?;
                w.put_back(p, k);
                w.agent_step((p, Process::Wrapper), &label, |a| async move {
                    a.after_session(GAME, 60)
                        .await
                        .map(|_| ())
                        .map_err(|e| format!("{e:#}"))
                })
                .await?;
            }
            Op::LoadByHand(p, k) if w.online[p] => {
                load_by_hand(&mut w, p, k, &label).await?;
            }
            Op::LoadByHand(..) => {}
            Op::Retention(for_good) => {
                let held = held_bases(&w).await;
                let let_go = retention(&w.server, for_good)
                    .await
                    .map_err(|e| format!("{label}: {e}"))?;
                w.written.retain(|content| !let_go.contains(content));
                for (p, base, slots) in held {
                    if !is_live(&w.server, &base).await {
                        w.let_go[p] = Some(slots);
                    }
                }
                // 30 days in the trash went by, and a pass uses the current states for a minute.
                if for_good {
                    w.passes = passes(&w.pcs);
                }
            }
            Op::Mirror => w.mirror = mirrored(&w.server).await,
            Op::Rebuild => rebuild(&mut w).await,
            Op::OpenChooser => {
                let detail = w.server.game(GAME).await;
                w.shown = detail["conflict"].as_bool().unwrap_or(false).then_some(detail);
            }
            Op::Choose(k) => {
                if let Some(shown) = w.shown.take() {
                    choose(&w.server, &shown, k)
                        .await
                        .map_err(|e| format!("{label}: {e}"))?;
                }
            }
            Op::DecideNow(decision) => {
                let detail = w.server.game(GAME).await;
                if detail["conflict"] == true {
                    let decided = match decision {
                        Some(k) => choose(&w.server, &detail, k).await,
                        None => keep_both(&w.server, &detail).await,
                    };
                    decided.map_err(|e| format!("{label}: {e}"))?;
                }
            }
            Op::KeepBoth => {
                if let Some(shown) = w.shown.take() {
                    keep_both(&w.server, &shown)
                        .await
                        .map_err(|e| format!("{label}: {e}"))?;
                }
            }
        }
        if is_decision {
            w.forget_settled().await;
        }
    }

    // Everyone comes back and catches up.
    for p in 0..n {
        w.online[p] = true;
        w.server.accept_uploads(&w.pcs[p], true);
        w.server.accept(paths::KNOWN, &w.pcs[p], true);
        let label = format!("final pc{p}");
        w.unasked_step(p, &label, sync_after_flush).await?;
    }
    let contents = server_contents(&w.server, GAME).await;
    for (p, pc) in w.pcs.iter().enumerate() {
        if let Some(lost) = pc.read_slots().values().find(|c| !contents.contains(c)) {
            return Err(format!("pc{p} holds {lost:?}, the server only {contents:?}"));
        }
    }
    for mixture in &w.mixtures {
        if let Some(id) = version_with(&w.server, mixture).await {
            return Err(format!(
                "version {id} is the mixture {mixture:?} of a load that was cut off"
            ));
        }
    }
    for kept in &w.written {
        if !contents.contains(kept) {
            return Err(format!("lost {kept:?}; server has {contents:?}"));
        }
    }
    let s = &w.server;
    // A game without versions has no page: nothing to compare.
    let detail = s.game(GAME).await;
    if let Some(head) = detail["head"].as_str() {
        let current = files_of(s, head).await;
        for branch in state(&detail).1 {
            if files_of(s, &branch).await == current {
                return Err(format!("open branch {branch} holds the saves of the head {head}"));
            }
        }
    }
    #[cfg(unix)]
    if slots_at_the_start(place) == 1 {
        begin_anew_in_the_prefix(&w).await?;
    }
    Ok(())
}

/// A version in the trash that holds exactly `slots`: any PC and the web UI can still have it.
async fn trashed_with(s: &common::Server, slots: &Slots) -> Option<String> {
    let rows: Vec<(String, String)> =
        sqlx::query_as("SELECT id, files_json FROM versions WHERE deleted_at IS NOT NULL")
            .fetch_all(&s.state.db)
            .await
            .unwrap();
    let holds_them = |files: &str| holds(&serde_json::from_str::<Vec<FileEntry>>(files).unwrap(), slots);
    rows.into_iter()
        .find(|(_, files)| holds_them(files))
        .map(|(id, _)| id)
}

/// `slots` are a version, and the current state grew from it or no branch that waits for a choice did.
/// Several can hold them: one the current state grew from is enough.
async fn is_settled(s: &common::Server, slots: &Slots) -> bool {
    let live = versions_with(s, slots).await;
    let ids = match live.is_empty() {
        true => Vec::from_iter(trashed_with(s, slots).await),
        false => live,
    };
    let grew_from = async |version: &str| {
        let mut conn = s.state.db.acquire().await.unwrap();
        let line = known::ancestors(&mut conn, version).await.unwrap();
        ids.iter().any(|id| version == id || line.contains(id))
    };
    let (head, open) = state(&s.game(GAME).await);
    if ids.is_empty() {
        return false;
    }
    if let Some(head) = head.as_str()
        && grew_from(head).await
    {
        return true;
    }
    for branch in open {
        if grew_from(&branch).await {
            return false;
        }
    }
    true
}

/// The PCs whose disk holds their base, or what a load brought whose end the power cut off, one the server can load: `(pc, base, disk)`. It never goes
/// once the server knows that the PC holds it (`in_use_is_kept`).
async fn held_bases(w: &World) -> Vec<(usize, String, Slots)> {
    let mut held = vec![];
    for (p, pc) in w.pcs.iter().enumerate() {
        let slots = pc.read_slots();
        let Some(version) = version_with(&w.server, &slots).await else {
            continue;
        };
        let base = pc.agent.store.base(GAME).await.unwrap();
        let is_loaded = !w.cut_off[p].is_empty() && slots == w.loading[p];
        if is_loaded || base.is_some_and(|base| base.version == version) {
            held.push((p, version, slots));
        }
    }
    held
}

async fn mirrored(s: &common::Server) -> Option<Mirrored> {
    let db = &s.state.db;
    let (head, ..) = head(s).await?;
    let versions = sqlx::query_as("SELECT id, branch FROM versions").fetch_all(db);
    let open: Vec<(String,)> = sqlx::query_as("SELECT version FROM conflicts WHERE resolved_at IS NULL")
        .fetch_all(db)
        .await
        .unwrap();
    Some(Mirrored {
        head,
        versions: versions.await.unwrap(),
        open: open.into_iter().map(|(id,)| id).collect(),
    })
}

/// Whether a version with exactly `slots` waits for its upload on `pc`.
async fn waits(pc: &Pc, slots: &Slots) -> bool {
    let pending = pc.agent.store.pending().await.unwrap();
    pending.iter().any(|waiting| holds(&waiting.meta.files, slots))
}

fn holds(files: &[FileEntry], slots: &Slots) -> bool {
    let saves = files.iter().filter(|f| !is_log(&f.path));
    let held = saves.map(|f| (slot_name(&f.path), f.sha256.clone()));
    let wanted = slots
        .iter()
        .map(|(name, content)| (name.clone(), sha256_hex(content.as_bytes())));
    held.collect::<BTreeSet<_>>() == wanted.collect()
}

/// Leaves of the server what `mirror::restore` brings back: the versions of then with their marks,
/// and the current state. What retention removed since is gone from the mirror as well.
async fn rebuild(w: &mut World) {
    let Some(m) = &w.mirror else { return };
    if !is_there(&w.server, &m.head).await {
        return;
    }
    let before = server_contents(&w.server, GAME).await;
    let mut held = vec![];
    for pc in &w.pcs {
        let slots = pc.read_slots();
        // What waits in the outbox does not get lost with the server: it is sent in its turn.
        let is_known = version_with(&w.server, &slots).await.is_some() && !waits(pc, &slots).await;
        held.push(is_known.then_some(slots));
    }
    let mut tx = w.server.state.db.begin().await.unwrap();
    let ids: Vec<&String> = m.versions.iter().map(|(id, _)| id).collect();
    let ids = serde_json::to_string(&ids).unwrap();
    for query in [
        "DELETE FROM device_bases WHERE ?1 != ''",
        "DELETE FROM alerts WHERE ?1 != ''",
        "DELETE FROM conflicts WHERE ?1 != ''",
        "DELETE FROM versions WHERE id NOT IN (SELECT value FROM json_each(?1))",
        "DELETE FROM removed_versions WHERE id NOT IN (SELECT value FROM json_each(?1))",
        "UPDATE versions SET deleted_at = NULL WHERE ?1 != ''",
    ] {
        sqlx::query(query).bind(&ids).execute(&mut *tx).await.unwrap();
    }
    for (id, branch) in &m.versions {
        sqlx::query("UPDATE versions SET branch = ? WHERE id = ?")
            .bind(branch)
            .bind(id)
            .execute(&mut *tx)
            .await
            .unwrap();
    }
    for id in &m.open {
        sqlx::query(
            "INSERT INTO conflicts (version, game, device, created_at)
             SELECT id, game, device, created_at FROM versions WHERE id = ?",
        )
        .bind(id)
        .execute(&mut *tx)
        .await
        .unwrap();
    }
    sqlx::query("UPDATE games SET head = ? WHERE id = ?")
        .bind(&m.head)
        .bind(GAME)
        .execute(&mut *tx)
        .await
        .unwrap();
    tx.commit().await.unwrap();

    let after = server_contents(&w.server, GAME).await;
    w.written
        .retain(|content| after.contains(content) || !before.contains(content));
    for (p, slots) in held.into_iter().enumerate() {
        w.only_here[p] = match slots {
            Some(slots) if version_with(&w.server, &slots).await.is_none() => Some(slots),
            Some(_) => None,
            // Lost already when the server was rebuilt before.
            None => w.only_here[p]
                .take()
                .filter(|slots| *slots == w.pcs[p].read_slots()),
        };
    }
    w.passes = passes(&w.pcs);
}

/// A new pass over the games for every PC.
fn passes(pcs: &[Pc]) -> Vec<Arc<Pass>> {
    pcs.iter().map(|pc| Arc::new(pc.agent.pass())).collect()
}

/// "Load this version" in the web UI: the server goes on from it, then the PC loads it, in either
/// mode.
async fn load_by_hand(w: &mut World, p: usize, k: usize, label: &str) -> Result<(), String> {
    let detail = w.server.game(GAME).await;
    let versions = detail["versions"].as_array().cloned().unwrap_or_default();
    if versions.is_empty() {
        return Ok(());
    }
    let version = versions[k % versions.len()]["meta"]["id"]
        .as_str()
        .unwrap()
        .to_string();
    let (now, open_branches) = state(&detail);
    if now != version.as_str() {
        let seen = SeenState {
            head: now.as_str().map(str::to_string),
            open_branches,
        };
        versions::continue_from(&w.server.state, GAME, &version, &seen)
            .await
            .map_err(|e| format!("{label}: {e:?}"))?;
    }
    // A person may choose one of them after all.
    w.set_aside.remove(&version);
    let id = version.clone();
    w.kept_step((p, Process::Service), label, |a| async move {
        a.restore_version(GAME, &id).await.map_err(|e| format!("{e:#}"))
    })
    .await?;
    w.cut_off[p].clear();
    w.holds_the_head(p)
        .await
        .map_err(|e| format!("{label}: loaded by hand, {e}"))?;
    let waiting = w.pcs[p].agent.store.pending().await.unwrap();
    w.set_aside.extend(waiting.into_iter().map(|v| v.meta.id));
    Ok(())
}

/// None of the versions `set_aside` is the current state or a second one to choose from.
async fn set_aside_changes_nothing(s: &common::Server, set_aside: &BTreeSet<String>) -> Result<(), String> {
    let head = head(s).await.map(|(id, ..)| id);
    let open: Vec<(String,)> = sqlx::query_as("SELECT version FROM conflicts WHERE resolved_at IS NULL")
        .fetch_all(&s.state.db)
        .await
        .unwrap();
    match open
        .into_iter()
        .map(|(id,)| id)
        .chain(head)
        .find(|id| set_aside.contains(id))
    {
        Some(id) => Err(format!("{id} was set aside and counts again")),
        None => Ok(()),
    }
}

/// The PC sends what waits and catches up.
async fn sync_after_flush(a: Agent) -> Result<(), String> {
    let failed = |e: anyhow::Error| format!("{e:#}");
    a.flush().await.map_err(failed)?;
    a.sync_game(GAME, Mode::Background).await.map_err(failed)?;
    a.flush().await.map(|_| ()).map_err(failed)
}

/// The current state: id, content hash, trigger.
async fn head(s: &common::Server) -> Option<(String, String, String)> {
    sqlx::query_as(
        "SELECT v.id, v.content_hash, v.trigger FROM games g JOIN versions v ON v.id = g.head WHERE g.id = ?",
    )
    .bind(GAME)
    .fetch_optional(&s.state.db)
    .await
    .unwrap()
}

/// The content hash of every version there is or was.
async fn seen_contents(s: &common::Server) -> BTreeSet<String> {
    let rows: Vec<(String,)> =
        sqlx::query_as("SELECT content_hash FROM versions UNION SELECT content_hash FROM removed_versions")
            .fetch_all(&s.state.db)
            .await
            .unwrap();
    rows.into_iter().map(|(hash,)| hash).collect()
}

/// Playing on from a state that waits for a choice does not make one more to choose from.
async fn one_side_per_line(s: &common::Server) -> Result<(), String> {
    let twice: Vec<(String,)> = sqlx::query_as(
        "SELECT older.version FROM conflicts older
         JOIN versions v ON v.parent = older.version AND v.device = older.device
         JOIN conflicts newer ON newer.version = v.id
         WHERE older.resolved_at IS NULL AND newer.resolved_at IS NULL",
    )
    .fetch_all(&s.state.db)
    .await
    .unwrap();
    match twice.is_empty() {
        true => Ok(()),
        false => Err(format!(
            "to choose from together with what was played on it: {twice:?}"
        )),
    }
}

/// The current state, what every PC holds and every state still to choose can be loaded.
async fn in_use_is_kept(s: &common::Server) -> Result<(), String> {
    let gone: Vec<(String,)> = sqlx::query_as(
        "SELECT id FROM (SELECT head AS id FROM games WHERE head IS NOT NULL
             UNION SELECT version FROM device_bases
             UNION SELECT version FROM conflicts WHERE resolved_at IS NULL
             UNION SELECT lost FROM alerts WHERE dismissed_at IS NULL)
         WHERE id NOT IN (SELECT id FROM versions WHERE deleted_at IS NULL)",
    )
    .fetch_all(&s.state.db)
    .await
    .unwrap();
    match gone.is_empty() {
        true => Ok(()),
        false => Err(format!("in use, but in the trash or removed: {gone:?}")),
    }
}

/// Everything old enough goes to the trash, as if all of it were from long ago, and from there
/// away if `for_good`. Returns the save contents no version holds any more.
async fn retention(s: &common::Server, for_good: bool) -> Result<Vec<String>, String> {
    let before = server_contents(s, GAME).await;
    let everything = Policy {
        keep_all_days: 0,
        daily_days: 0,
    };
    let failed = |e: anyhow::Error| format!("{e:#}");
    gc::trash_expired(&s.state, everything).await.map_err(failed)?;
    if for_good {
        sqlx::query("UPDATE versions SET deleted_at = '2020-01-01T00:00:00Z' WHERE deleted_at IS NOT NULL")
            .execute(&s.state.db)
            .await
            .unwrap();
        gc::purge(&s.state).await.map_err(failed)?;
    }
    in_use_is_kept(s).await?;
    let after = server_contents(s, GAME).await;
    Ok(before.into_iter().filter(|c| !after.contains(c)).collect())
}

/// Whether the server still has version `id`, in the trash at least.
async fn is_there(s: &common::Server, id: &str) -> bool {
    let (there,): (bool,) = sqlx::query_as("SELECT EXISTS (SELECT 1 FROM versions WHERE id = ?)")
        .bind(id)
        .fetch_one(&s.state.db)
        .await
        .unwrap();
    there
}

/// Whether a person can load version `id`.
async fn is_live(s: &common::Server, id: &str) -> bool {
    spielstand_server::versions::meta(&s.state.db, id)
        .await
        .unwrap()
        .is_some()
}

fn state(detail: &serde_json::Value) -> (serde_json::Value, Vec<String>) {
    let mut open: Vec<String> = serde_json::from_value(detail["openBranches"].clone()).unwrap();
    open.sort();
    (detail["head"].clone(), open)
}

/// Clicks choice `k` of what the chooser showed; the server must take it exactly when the head
/// and the open branches are still the ones shown.
async fn choose(s: &common::Server, shown: &serde_json::Value, k: usize) -> Result<(), String> {
    let (head, open) = state(shown);
    let choices: Vec<String> = head
        .as_str()
        .map(str::to_string)
        .into_iter()
        .chain(open.clone())
        .collect();
    let version = &choices[k % choices.len()];
    let unchanged = state(&s.game(GAME).await) == (head.clone(), open.clone());
    let res = s
        .admin(
            reqwest::Method::POST,
            &format!("/api/games/{}/resolve", common::urlencode(GAME)),
        )
        .json(&serde_json::json!({ "version": version, "seen": { "head": head, "openBranches": open } }))
        .send()
        .await
        .unwrap();
    let after = s.game(GAME).await;
    match (unchanged, res.status().as_u16()) {
        (true, 200) if after["head"] == version.as_str() && state(&after).1.is_empty() => Ok(()),
        (false, 409) if state(&after) != (head, open) => Ok(()),
        // Not waiting for a choice any more, and removed since.
        (false, 404) if !is_live(s, version).await => Ok(()),
        (unchanged, status) => Err(format!(
            "choosing {version} (state unchanged: {unchanged}) answered {status}; now {:?}",
            state(&after)
        )),
    }
}

/// The SHA-256 of each file of version `id`. Read from the database: the web UI does not list the
/// files of a version in the trash, and a merge still goes by those of such an ancestor.
async fn files_of(s: &common::Server, id: &str) -> BTreeMap<String, String> {
    let (files,): (String,) = sqlx::query_as("SELECT files_json FROM versions WHERE id = ?")
        .bind(id)
        .fetch_one(&s.state.db)
        .await
        .unwrap();
    let files: Vec<FileEntry> = serde_json::from_str(&files).unwrap();
    files.into_iter().map(|f| (f.path, f.sha256)).collect()
}

/// Clicks "keep both" on what the chooser showed. Taken exactly when it offered it and nothing
/// changed since; then the new head has every slot as the side that changed it, and descends from
/// both sides.
async fn keep_both(s: &common::Server, shown: &serde_json::Value) -> Result<(), String> {
    let view = &shown["conflictView"];
    let offered = view["canKeepBoth"] == true;
    let unchanged = state(&s.game(GAME).await) == state(shown);
    let versions_before = s.version_count(GAME).await;
    let (head, open) = state(shown);
    let res = s
        .admin(
            reqwest::Method::POST,
            &format!("/api/games/{}/keep-both", common::urlencode(GAME)),
        )
        .json(&serde_json::json!({ "seen": { "head": head, "openBranches": open } }))
        .send()
        .await
        .unwrap();
    let status = res.status().as_u16();
    // Retention may have taken what the merge needs: the ancestor, or a side no longer open.
    let sides_live = is_live(s, head.as_str().unwrap()).await && is_live(s, &open[0]).await;
    let ancestor = view["ancestor"]["id"].as_str().unwrap_or_default();
    let expected: &[u16] = match (offered, unchanged) {
        (_, false) if open.len() == 1 && !sides_live => &[404],
        (false, _) => &[400],
        (true, _) if !is_there(s, ancestor).await => &[400],
        (true, true) => &[200],
        (true, false) => &[409],
    };
    if !expected.contains(&status) {
        return Err(format!(
            "keep both (offered: {offered}, unchanged: {unchanged}) answered {status}: {}",
            res.text().await.unwrap()
        ));
    }
    let after = s.game(GAME).await;
    if status != 200 {
        return match s.version_count(GAME).await == versions_before {
            true => Ok(()),
            false => Err("a refused keep both stored a version".into()),
        };
    }
    let merged = after["head"].as_str().unwrap().to_string();
    let meta = spielstand_server::versions::meta(&s.state.db, &merged)
        .await
        .unwrap()
        .unwrap();
    let (head, branch) = (head.as_str().unwrap(), open[0].as_str());
    if meta.parent.as_deref() != Some(head) || meta.merged_from.as_deref() != Some(branch) {
        return Err(format!(
            "the merged version's parents are {:?}, {:?}",
            meta.parent, meta.merged_from
        ));
    }
    if meta.files.is_empty() {
        return Err("the merged version holds no file".into());
    }
    let ancestor = files_of(s, view["ancestor"]["id"].as_str().unwrap()).await;
    let (ours, theirs) = (files_of(s, head).await, files_of(s, branch).await);
    let paths: BTreeSet<&String> = ancestor.keys().chain(ours.keys()).chain(theirs.keys()).collect();
    for path in paths {
        let want = match theirs.get(path) != ancestor.get(path) {
            true => theirs.get(path),
            false => ours.get(path),
        };
        let got = meta.files.iter().find(|f| &f.path == path).map(|f| &f.sha256);
        if got != want {
            return Err(format!(
                "{path} in the merged version is {got:?}, not the changed side's {want:?}"
            ));
        }
    }
    Ok(())
}

fn cases() -> u32 {
    std::env::var("SPIELSTAND_SIM_CASES")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(24)
}

proptest! {
    #![proptest_config(ProptestConfig { cases: cases(), max_shrink_iters: 200, ..ProptestConfig::default() })]

    #[test]
    fn no_save_state_is_ever_lost((mode, n, in_step, ops) in scenario()) {
        let runtime = tokio::runtime::Runtime::new().unwrap();
        let result = runtime.block_on(run(mode, n, in_step, ops, Place::Home));
        prop_assert!(result.is_ok(), "{}", result.unwrap_err());
    }
}

#[cfg(unix)]
proptest! {
    #![proptest_config(ProptestConfig { cases: cases().div_ceil(3), max_shrink_iters: 200, ..ProptestConfig::default() })]

    /// The same, with a folder that is spelled differently on every other PC, behind a link on some,
    /// and with a history an older agent began.
    #[test]
    fn nor_where_the_folder_is_spelled_differently(
        (mode, n, in_step, ops) in scenario(),
        (linked, agent) in any::<([bool; 3], bool)>(),
    ) {
        let runtime = tokio::runtime::Runtime::new().unwrap();
        let result = runtime.block_on(run(mode, n, in_step, ops, Place::Prefix(Older { linked, agent })));
        prop_assert!(result.is_ok(), "{}", result.unwrap_err());
    }
}

#[cfg(unix)]
proptest! {
    #![proptest_config(ProptestConfig { cases: cases().div_ceil(3), max_shrink_iters: 200, ..ProptestConfig::default() })]

    /// The same, for a game that saves in the home's documents and in those of a prefix.
    #[test]
    fn nor_where_a_game_has_saves_in_two_places(
        (mode, n, _, ops) in scenario(),
        (plain, agent) in any::<([bool; 3], bool)>(),
        begins in prop_oneof![Just(Begins::WithBoth), Just(Begins::AtHome), Just(Begins::LeavingHome)],
    ) {
        // This agent would call the home's save by the way through the link, and a PC that has it
        // without one could not say where that is.
        let plain = [plain[0] && (agent || begins != Begins::AtHome), plain[1], plain[2]];
        let runtime = tokio::runtime::Runtime::new().unwrap();
        let result = runtime.block_on(run(mode, n, true, ops, Place::Two { plain, agent, begins }));
        prop_assert!(result.is_ok(), "{}", result.unwrap_err());
    }
}

/// A person chooses a state that grew from one only this PC still had: the PC follows, and that is
/// no save replaced without a word.
#[tokio::test]
async fn a_pc_follows_the_choice_about_a_state_only_it_had() {
    use Op::*;
    let sent_again_by_another_pc = vec![
        Mirror,
        Play(0, Choice::Mine, 0, false),
        ToggleUploads(0),
        Play(1, Choice::NoAnswer, 1, false),
        Background(0),
        Rebuild,
        PutBackAway(1, 13),
        DecideNow(Some(3)),
    ];
    let sent_again_by_itself = vec![
        Play(0, Choice::Mine, 0, false),
        PlayAway(1, 1),
        Mirror,
        Play(0, Choice::Mine, 0, true),
        Rebuild,
        Observe(0),
        DecideNow(Some(1)),
    ];
    let first = run(Run::Sync, 2, true, sent_again_by_another_pc, Place::Home).await;
    let second = run(Run::Sync, 3, true, sent_again_by_itself, Place::Home).await;
    assert_eq!((first, second), (Ok(()), Ok(())));
}

/// The state of the first PC is only in the trash of the rebuilt server when a person chooses against
/// what grew from it.
#[tokio::test]
async fn a_pc_follows_the_choice_about_a_state_in_the_trash() {
    use Op::*;
    let ops = vec![
        Play(0, Choice::Mine, 0, false),
        Mirror,
        PlayAway(0, 0),
        Play(1, Choice::Theirs, 1, true),
        Rebuild,
        PlayAway(1, 1),
        Retention(false),
        OpenChooser,
        Choose(2),
    ];
    assert_eq!(run(Run::Sync, 3, false, ops, Place::Home).await, Ok(()));
}

/// The power goes at the end of a load, so the server does not hear of it and retention takes that
/// version. Later another program replaces it on the PC.
#[tokio::test]
async fn what_retention_took_during_a_load_that_was_cut_off_need_not_stay() {
    use Op::*;
    for (second, state) in [(None, 27), (Some([false, false]), 33)] {
        let ops = vec![
            PowerCut(1, 0, Process::Service, Some([false, false])),
            Toggle(1),
            Play(0, Choice::Mine, 0, false),
            Retention(false),
            PowerCut(1, 0, Process::Service, second),
            PutBack(1, state),
        ];
        let result = run(Run::Sync, 2, true, ops, Place::Home).await;
        assert_eq!(result, Ok(()), "{second:?}");
    }
}

/// What a load that was cut off left is by chance the state another PC holds and did not send yet.
#[tokio::test]
async fn a_state_of_another_pc_is_no_mixture() {
    use Op::*;
    let ops = vec![
        PlayAway(0, 0),
        Play(0, Choice::Mine, 0, false),
        Toggle(1),
        ToggleUploads(2),
        PutBack(1, 19),
        Play(0, Choice::Mine, 0, false),
        Play(0, Choice::Mine, 0, false),
        PutBack(0, 51),
        PlayAway(0, 1),
        OpenChooser,
        Choose(1),
        Retention(false),
        PowerCut(2, 1, Process::Service, Some([false, true])),
    ];
    assert_eq!(run(Run::Sync, 3, true, ops, Place::Home).await, Ok(()));
}

/// A PC loads by hand the saves of an older version, which another program put back on another PC, while
/// a version waits for its upload. The rebuilt server has none of them. Sent again with what waits, the
/// older version is what the PC has, not one it left behind.
#[tokio::test]
async fn a_loaded_state_stays_though_another_version_has_it() {
    use Op::*;
    let ops = vec![
        Play(0, Choice::Mine, 0, false),
        Play(0, Choice::Mine, 1, false),
        Play(0, Choice::Mine, 0, false),
        Mirror,
        Play(0, Choice::Mine, 0, false),
        Play(0, Choice::Mine, 0, false),
        ToggleUploads(0),
        PutBack(0, 0),
        PutBackAway(1, 4),
        LoadByHand(0, 0),
        Rebuild,
    ];
    assert_eq!(run(Run::Sync, 2, true, ops, Place::Home).await, Ok(()));
}

/// The power goes twice, the second time while the agent settles the load cut off before: it never saw
/// the save that another program replaces next.
#[tokio::test]
async fn what_an_agent_that_died_settling_did_not_see_is_not_lost() {
    use Op::*;
    let ops = vec![
        PowerCut(1, 0, Process::Service, None),
        Missed(1, 1),
        PowerCut(1, 1, Process::Service, None),
        PutBack(1, 0),
    ];
    assert_eq!(run(Run::Sync, 2, true, ops, Place::Home).await, Ok(()));
}

/// Two versions hold what was only on the second PC: the current state grew from one, what waits for a
/// choice from the other. The PC is behind like any other.
#[tokio::test]
async fn a_state_the_head_grew_from_is_settled_though_a_branch_has_it_too() {
    use Op::*;
    let ops = vec![
        Mirror,
        ToggleUploads(0),
        Play(0, Choice::Mine, 0, false),
        Play(0, Choice::Mine, 0, false),
        PutBackAway(1, 4),
        Rebuild,
        Play(0, Choice::Mine, 0, false),
        Copy(1, 0),
        Play(0, Choice::Mine, 0, false),
    ];
    assert_eq!(run(Run::Sync, 2, true, ops, Place::Home).await, Ok(()));
}

/// Another program replaced a version the rebuilt server does not have, and it cannot be sent now: that
/// is said, and noticed again later.
#[tokio::test]
async fn a_replaced_version_that_cannot_be_sent_again_yet_is_no_failure() {
    use Op::*;
    for mode in [Run::Backup, Run::Sync] {
        let ops = vec![
            Mirror,
            Play(1, Choice::Theirs, 1, false),
            Rebuild,
            ToggleUploads(1),
            PutBack(1, 0),
            Observe(1),
        ];
        assert_eq!(run(mode, 2, true, ops, Place::Home).await, Ok(()), "{mode:?}");
    }
}

/// A state that waits here for its upload is on the server from another PC too, until that is
/// rebuilt. Another program put it back over a newer one: that one comes back, as always.
#[tokio::test]
async fn a_state_that_waits_for_its_upload_is_not_lost_with_the_server() {
    use Op::*;
    let ops = vec![
        Missed(1, 1),
        ToggleUploads(2),
        Play(0, Choice::NoAnswer, 0, true),
        Play(2, Choice::Theirs, 0, false),
        PlayAway(2, 0),
        PutBack(2, 61),
        Mirror,
        StartOver(1, Choice::NoAnswer, 57),
        Rebuild,
    ];
    assert_eq!(run(Run::Sync, 3, false, ops, Place::Home).await, Ok(()));
}

/// The server is rebuilt and does not know that a PC holds the older state, so retention takes it. Then
/// a person loads another one there.
#[tokio::test]
async fn what_a_load_by_hand_replaces_comes_out_of_the_trash_of_a_rebuilt_server() {
    use Op::*;
    let ops = vec![
        Mirror,
        Rebuild,
        Play(0, Choice::Mine, 0, false),
        Retention(false),
        LoadByHand(1, 0),
        PlayAway(2, 0),
    ];
    assert_eq!(run(Run::Backup, 3, true, ops, Place::Home).await, Ok(()));
}

/// One side has only the home's save, found through the link of another prefix; the other one has a save
/// in the game's prefix. What keeps both goes into that one, on every PC.
#[cfg(unix)]
#[tokio::test]
async fn both_kept_go_into_the_prefix_that_holds_saves() {
    use Op::*;
    let at_home = |plain, agent| Place::Two {
        plain,
        agent,
        begins: Begins::AtHome,
    };
    let on_a_pc_with_the_link = vec![
        Play(2, Choice::Mine, 0, true),
        PlayAway(1, 1),
        DecideNow(None),
        Background(2),
    ];
    let where_the_save_is_gone = vec![
        Play(0, Choice::Mine, 0, false),
        PlayAway(1, 1),
        DecideNow(None),
        PutBack(1, 34),
        PowerCut(1, 2, Process::Service, Some([false, false])),
    ];
    let linked = at_home([false, false, true], false);
    let gone = at_home([true, false, true], true);
    let first = run(Run::Sync, 3, true, on_a_pc_with_the_link, linked).await;
    let second = run(Run::Sync, 3, true, where_the_save_is_gone, gone).await;
    assert_eq!((first, second), (Ok(()), Ok(())));
}
