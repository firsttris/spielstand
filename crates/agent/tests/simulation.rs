//! Random play on two or three PCs against a real server. Whatever happens (offline play,
//! missed session ends, any answer or none to conflict questions, another program copying
//! saves between the PCs, choices in the web UI made on what it showed some steps before), every
//! save state an agent ever saw must end up as a version. In backup mode, additionally, the
//! agent must never change a save on any disk. A choice in the web UI moves the head exactly when
//! the game is still in the state the chooser showed; "keep both" also only when no save slot was
//! changed on both sides, and then holds each slot as the side that changed it. No conflict is
//! left open between two states that hold the same saves.
//!
//! `SPIELSTAND_SIM_CASES` sets the number of runs (CI: 64, nightly: thousands).

mod common;

use common::{GAME, Pc, pc, server, server_contents};
use proptest::prelude::*;
use std::sync::Arc;

use spielstand_agent::{Choice, Mode, pass::Pass};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Run {
    Sync,
    Backup,
}

#[derive(Clone, Debug)]
enum Op {
    /// Start, play in one of the two save slots, end, through the wrapper.
    Play(usize, Choice, usize),
    /// Without the server: play in a slot, end; then the PC is back online and catches up.
    PlayAway(usize, usize),
    /// A slot changes, but the session end is missed (crash, power cut).
    Missed(usize, usize),
    /// The PC loses or regains the server.
    Toggle(usize),
    /// The background service runs its catch-up.
    Background(usize),
    /// The file watcher saw a change and the files went quiet.
    Observe(usize),
    /// Another program (Stellwerk, Syncthing, a copy by hand) copies the save from one PC to
    /// another, whatever either of them holds.
    Copy(usize, usize),
    /// The web UI's conflict chooser is opened (or reloaded) and shows the game as it is now.
    OpenChooser,
    /// The person clicks one of the states the chooser showed, whatever happened since.
    Choose(usize),
    /// The person clicks "keep both" on what the chooser showed, whatever happened since.
    KeepBoth,
    /// The chooser is opened and the person decides right away: choice `Some(k)` or keep both.
    DecideNow(Option<usize>),
}

/// Every game in the simulation keeps two save slots, one file each.
const SLOTS: usize = 2;

fn choice() -> impl Strategy<Value = Choice> {
    prop_oneof![Just(Choice::Mine), Just(Choice::Theirs), Just(Choice::NoAnswer)]
}

/// Mostly the PC's own slot (two people, one slot each), sometimes the other one.
fn slot(p: usize) -> impl Strategy<Value = usize> {
    prop_oneof![3 => Just(p % SLOTS), 1 => Just((p + 1) % SLOTS)]
}

fn op(pcs: usize) -> impl Strategy<Value = Op> {
    prop_oneof![
        4 => (0..pcs, choice()).prop_flat_map(|(p, c)| slot(p).prop_map(move |s| Op::Play(p, c, s))),
        2 => (0..pcs).prop_flat_map(|p| slot(p).prop_map(move |s| Op::PlayAway(p, s))),
        1 => (0..pcs).prop_flat_map(|p| slot(p).prop_map(move |s| Op::Missed(p, s))),
        2 => (0..pcs).prop_map(Op::Toggle),
        2 => (0..pcs).prop_map(Op::Background),
        2 => (0..pcs).prop_map(Op::Observe),
        2 => (0..pcs, 0..pcs).prop_map(|(a, b)| Op::Copy(a, b)),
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

struct World {
    run: Run,
    pcs: Vec<Pc>,
    online: Vec<bool>,
    /// Every state an agent must keep.
    written: Vec<String>,
    /// One pass per PC for the whole history: background syncs and observations share the
    /// heads it fetched for as long as it lets them (see `pass`).
    passes: Vec<Arc<Pass>>,
    /// A change nobody looked at yet, per PC and slot; overwriting it erases it before anyone
    /// could.
    unobserved: Vec<[Option<String>; SLOTS]>,
    /// What the conflict chooser shows: the game's detail when it was opened.
    shown: Option<serde_json::Value>,
}

impl World {
    fn agent(&self, p: usize) -> spielstand_agent::Agent {
        if self.online[p] {
            self.pcs[p].agent.clone()
        } else {
            self.pcs[p].offline()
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

    /// Runs an agent step; in backup mode the disk must be the same afterwards.
    async fn agent_step<F, Fut>(&mut self, p: usize, label: &str, step: F) -> Result<(), String>
    where
        F: FnOnce(spielstand_agent::Agent) -> Fut,
        Fut: std::future::Future<Output = Result<(), String>>,
    {
        let before = self.pcs[p].read_slots();
        step(self.agent(p)).await.map_err(|e| format!("{label}: {e}"))?;
        self.unobserved[p] = Default::default();
        if self.run == Run::Backup && self.pcs[p].read_slots() != before {
            return Err(format!(
                "{label}: backup mode changed pc{p}'s saves from {before:?} to {:?}",
                self.pcs[p].read_slots()
            ));
        }
        Ok(())
    }
}

/// pc0 plays both slots and uploads; the others get the same files (loaded, or in backup mode
/// copied by the other program) and record them.
async fn start_in_step(w: &mut World) -> Result<(), String> {
    for slot in 0..SLOTS {
        w.replace(0, slot, &format!("start slot {slot}"), true);
    }
    w.agent_step(0, "start", |a| async move {
        a.after_session(GAME, 60)
            .await
            .map(|_| ())
            .map_err(|e| format!("{e:#}"))
    })
    .await?;
    for p in 1..w.pcs.len() {
        if w.run == Run::Backup {
            for slot in 0..SLOTS {
                w.replace(p, slot, &format!("start slot {slot}"), false);
            }
        }
        w.agent_step(p, "start", |a| async move {
            a.sync_game(GAME, Mode::Background)
                .await
                .map(|_| ())
                .map_err(|e| format!("{e:#}"))
        })
        .await?;
    }
    Ok(())
}

#[expect(
    clippy::too_many_lines,
    reason = "from before the check; to be split in a pull request of its own"
)]
async fn run(run: Run, n: usize, in_step: bool, ops: Vec<Op>) -> Result<(), String> {
    let s = server().await;
    let mut pcs: Vec<Pc> = vec![];
    for i in 0..n {
        pcs.push(pc(&s, &format!("pc{i}"), false).await);
    }
    if run == Run::Backup {
        let refs: Vec<&Pc> = pcs.iter().collect();
        s.set_mode(GAME, Some("backup"), &refs).await;
    }
    let mut w = World {
        run,
        pcs,
        online: vec![true; n],
        written: vec![],
        unobserved: vec![Default::default(); n],
        shown: None,
        passes: vec![],
    };
    w.passes = w.pcs.iter().map(|pc| Arc::new(pc.agent.pass())).collect();
    if in_step {
        start_in_step(&mut w).await?;
    }

    for (step, op) in ops.iter().enumerate() {
        let label = format!("step {step} {op:?}");
        match op.clone() {
            Op::Play(p, answer, slot) => {
                w.pcs[p].ui.answers.lock().unwrap().push_back(answer);
                w.agent_step(p, &label, |a| async move {
                    a.prepare_launch(GAME).await;
                    Ok(())
                })
                .await?;
                let content = format!("pc{p} step {step} slot {slot}");
                w.replace(p, slot, &content, true);
                w.agent_step(p, &label, |a| async move {
                    a.after_session(GAME, 60)
                        .await
                        .map(|_| ())
                        .map_err(|e| format!("{e:#}"))
                })
                .await?;
            }
            Op::PlayAway(p, slot) => {
                let online = w.online[p];
                w.online[p] = false;
                w.agent_step(p, &label, |a| async move {
                    a.prepare_launch(GAME).await;
                    Ok(())
                })
                .await?;
                let content = format!("pc{p} step {step} slot {slot} away");
                w.replace(p, slot, &content, true);
                w.agent_step(p, &label, |a| async move {
                    a.after_session(GAME, 60)
                        .await
                        .map(|_| ())
                        .map_err(|e| format!("{e:#}"))
                })
                .await?;
                w.online[p] = true;
                w.agent_step(p, &label, |a| async move {
                    a.flush().await.map_err(|e| format!("{e:#}"))?;
                    a.sync_game(GAME, Mode::Background)
                        .await
                        .map(|_| ())
                        .map_err(|e| format!("{e:#}"))
                })
                .await?;
                w.online[p] = online;
            }
            Op::Missed(p, slot) => {
                let content = format!("pc{p} step {step} slot {slot} unsaved");
                w.replace(p, slot, &content, true);
            }
            Op::Toggle(p) => w.online[p] = !w.online[p],
            Op::Background(p) if w.online[p] => {
                let pass = w.passes[p].clone();
                w.agent_step(p, &label, |a| async move {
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
                w.agent_step(p, &label, |a| async move {
                    a.observe_in(GAME, Some(&pass))
                        .await
                        .map(|_| ())
                        .map_err(|e| format!("{e:#}"))
                })
                .await?;
            }
            Op::Copy(a, b) if a != b => {
                for slot in 0..SLOTS {
                    if let Ok(content) = std::fs::read_to_string(w.pcs[a].slot_file(slot)) {
                        w.replace(b, slot, &content, false);
                    }
                }
            }
            Op::Copy(..) => {}
            Op::OpenChooser => {
                let detail = s.game(GAME).await;
                w.shown = detail["conflict"].as_bool().unwrap_or(false).then_some(detail);
            }
            Op::Choose(k) => {
                if let Some(shown) = w.shown.take() {
                    choose(&s, &shown, k).await.map_err(|e| format!("{label}: {e}"))?;
                }
            }
            Op::DecideNow(decision) => {
                let detail = s.game(GAME).await;
                if detail["conflict"] == true {
                    let decided = match decision {
                        Some(k) => choose(&s, &detail, k).await,
                        None => keep_both(&s, &detail).await,
                    };
                    decided.map_err(|e| format!("{label}: {e}"))?;
                }
            }
            Op::KeepBoth => {
                if let Some(shown) = w.shown.take() {
                    keep_both(&s, &shown).await.map_err(|e| format!("{label}: {e}"))?;
                }
            }
        }
    }

    // Everyone comes back and catches up.
    for p in 0..n {
        w.online[p] = true;
        let label = format!("final pc{p}");
        w.agent_step(p, &label, |a| async move {
            a.flush().await.map_err(|e| format!("{e:#}"))?;
            a.sync_game(GAME, Mode::Background)
                .await
                .map_err(|e| format!("{e:#}"))?;
            a.flush().await.map(|_| ()).map_err(|e| format!("{e:#}"))
        })
        .await?;
    }
    // A game without versions has no page: nothing to compare.
    let detail = s.game(GAME).await;
    if let Some(head) = detail["head"].as_str()
        && let Some(same) = state(&detail)
            .1
            .iter()
            .find(|b| files_of(&detail, b) == files_of(&detail, head))
    {
        return Err(format!("open branch {same} holds the saves of the head {head}"));
    }
    let contents = server_contents(&s, GAME).await;
    for kept in &w.written {
        if !contents.contains(kept) {
            return Err(format!("lost {kept:?}; server has {contents:?}"));
        }
    }
    Ok(())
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
        (unchanged, status) => Err(format!(
            "choosing {version} (state unchanged: {unchanged}) answered {status}; now {:?}",
            state(&after)
        )),
    }
}

/// The SHA-256 of each file of version `id`, as the web UI lists it.
fn files_of(detail: &serde_json::Value, id: &str) -> std::collections::BTreeMap<String, String> {
    detail["versions"]
        .as_array()
        .unwrap()
        .iter()
        .find(|v| v["meta"]["id"] == id)
        .map(|v| {
            v["meta"]["files"]
                .as_array()
                .unwrap()
                .iter()
                .map(|f| {
                    (
                        f["path"].as_str().unwrap().into(),
                        f["sha256"].as_str().unwrap().into(),
                    )
                })
                .collect()
        })
        .unwrap_or_default()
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
    let expected = match (offered, unchanged) {
        (false, _) => 400,
        (true, true) => 200,
        (true, false) => 409,
    };
    if status != expected {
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
    let ancestor = files_of(shown, view["ancestor"]["id"].as_str().unwrap());
    let (ours, theirs) = (files_of(shown, head), files_of(shown, branch));
    let paths: std::collections::BTreeSet<&String> =
        ancestor.keys().chain(ours.keys()).chain(theirs.keys()).collect();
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
        let result = runtime.block_on(run(mode, n, in_step, ops));
        prop_assert!(result.is_ok(), "{}", result.unwrap_err());
    }
}
