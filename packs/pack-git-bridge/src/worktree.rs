//! A worktree through the bridge (M3 piece 3, row m3-git-bridge-core-needs): `git.worktree` asks the host to run
//! stock git on its machine, through the host's process port (`program.process`, the port the pack `program` offers
//! and the host fills), at the host's next turn: `git worktree add -b <branch> <worktree> <base>` in the repository's
//! folder, then the new branch's commit. Git's worktrees share the repository's refs and objects, so a commit the
//! caller makes in the worktree is on that branch in the repository. A seat's git runs confined as a seat's program
//! does (the vault's folders out of its reach); the Owner's own act runs as the host's user. The making is kept under
//! the worktree's folder at the act's place; what became of it reaches `git.worktree.outcome`, which only the core calls.

use core_pack_api::base::register::Refusal;
use core_pack_api::rows::store::{Batch, Draft, RowKey, View};
use core_pack_api::{ActContext, Answer, CoreCalls, FarAnswer, OutcomeTold, OutsideOutcome, PortCall, RequestFrame};

use crate::forms::{ProcessAnswer, ProcessRequest, WorktreeArgs, WorktreeSeen, WorktreeState};
use crate::{kinds, leaned, request, words};

/// The last lines of git's two outputs the host keeps.
const KEEP: u32 = 20;

fn refused(why: String) -> Refusal {
    Refusal::new(words::WORKTREE_REFUSED, why)
}

fn kept_key(folder: &str) -> RowKey {
    RowKey::new(kinds::WORKTREE, folder.as_bytes().to_vec())
}

fn sent_key(cx_act: &[u8]) -> RowKey {
    RowKey::new(kinds::WORKTREE_SENT, cx_act.to_vec())
}

/// A word for `sh -c`: in single quotes, a quote inside closed, escaped and opened again.
pub fn quoted(word: &str) -> String {
    format!("'{}'", word.replace('\'', "'\\''"))
}

/// A folder the host can be handed: absolute, one line, no NUL.
fn folder_ok(what: &str, folder: &str) -> Result<(), Refusal> {
    if !folder.starts_with('/') || folder.contains(['\n', '\r', '\0']) {
        return Err(refused(format!("the {what} {folder:?} is not an absolute folder of the machine on one line")));
    }
    Ok(())
}

/// A branch git's grammar takes as a short name (`git check-ref-format --branch`), held here before anything is sent.
pub fn branch_ok(branch: &str) -> bool {
    let bad_char = |c: char| c.is_control() || c.is_whitespace() || ['~', '^', ':', '?', '*', '[', '\\'].contains(&c);
    !branch.is_empty()
        && !branch.starts_with(['-', '/', '.'])
        && !branch.ends_with(['/', '.'])
        && !branch.ends_with(".lock")
        && !branch.contains("..")
        && !branch.contains("//")
        && !branch.contains("@{")
        && !branch.contains("/.")
        && branch != "@"
        && !branch.chars().any(bad_char)
}

/// A base revision named as git names one, never as an option.
fn base_ok(base: &str) -> bool {
    !base.is_empty() && !base.starts_with('-') && !base.chars().any(|c| c.is_control() || c.is_whitespace())
}

/// The one line `sh -c` runs in the repository's folder: the worktree on its new branch, then that branch's commit.
pub fn command(asked: &WorktreeArgs) -> String {
    format!(
        "git worktree add -b {branch} {worktree} {base} && git -C {worktree} rev-parse --verify HEAD",
        branch = quoted(&asked.branch),
        worktree = quoted(&asked.worktree),
        base = quoted(&asked.base),
    )
}

fn seen_of(view: &dyn View, folder: &str) -> Option<WorktreeSeen> {
    view.get(&kept_key(folder)).and_then(|row| row.read::<WorktreeSeen>())
}

/// `git.worktree`: checks the arguments, keeps the making as `Making` and journals one run to the host's port.
pub fn make(cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, asked: WorktreeArgs) -> Result<Answer, Refusal> {
    folder_ok("repository", &asked.repository)?;
    folder_ok("worktree", &asked.worktree)?;
    if !branch_ok(&asked.branch) {
        return Err(refused(format!("the branch {:?} is outside git's grammar for a branch's name", asked.branch)));
    }
    if !base_ok(&asked.base) {
        return Err(refused(format!("the base {:?} is no revision's name", asked.base)));
    }
    if let Some(standing) = seen_of(view, &asked.worktree).filter(|s| matches!(s.state, WorktreeState::Making | WorktreeState::Made)) {
        return Err(refused(format!("a worktree is kept under the folder {} already, on the branch {} ({:?})", asked.worktree, standing.asked.branch, standing.state)));
    }
    let owners = cx.actor_is_owner(&core.owners()?) && !core.called_by_a_body();
    let run = ProcessRequest { worktree: asked.repository.clone(), command: command(&asked), env: Vec::new(), keep: KEEP, tree: false, owners };
    let frame = RequestFrame { host: request::HOST.into(), method: request::METHOD.into(), path: request::PATH.into(), body: serde_json::to_vec(&run).expect("plain data"), ..RequestFrame::default() };
    core.call_port(&PortCall::new(leaned::PROCESS_PORT, leaned::PROCESS_RUN), &frame.encode(), None).journalled()?;
    let seen = WorktreeSeen { asked, who: cx.actor.id, state: WorktreeState::Making, commit: None, exit: None, last_lines: Vec::new() };
    let batch = Batch::new()
        .put(Draft::of(kept_key(&seen.asked.worktree), kinds::WORKTREE, cx.place, &seen))
        .put(Draft::of(sent_key(&cx.act.to_stored()), kinds::WORKTREE_SENT, cx.place, &seen.asked.worktree));
    Ok(Answer { batch, output: postcard::to_allocvec(&seen).expect("plain data"), ..Answer::default() })
}

/// `git.worktree.read`: the worktree kept under a folder.
pub fn read(view: &dyn View, folder: String) -> Result<Answer, Refusal> {
    let seen = seen_of(view, &folder).ok_or_else(|| Refusal::new(words::NO_SUCH_WORKTREE, format!("no worktree is kept under the folder {folder} here")))?;
    Ok(Answer { output: postcard::to_allocvec(&seen).expect("plain data"), ..Answer::default() })
}

/// `git.worktree.outcome`: what became of the making, told by the core.
pub fn outcome(view: &dyn View, told: OutcomeTold) -> Result<Answer, Refusal> {
    let Some(folder) = view.get(&sent_key(&told.act.to_stored())).and_then(|row| row.read::<String>()) else { return Ok(Answer::default()) };
    let key = kept_key(&folder);
    let Some(kept) = view.get(&key) else { return Ok(Answer::default()) };
    let Some(mut seen) = kept.read::<WorktreeSeen>() else { return Ok(Answer::default()) };
    match told.outcome {
        OutsideOutcome::Sent { answer } => match FarAnswer::read(&answer).and_then(|far| serde_json::from_slice::<ProcessAnswer>(&far.body).ok()) {
            Some(ended) => {
                let commit = ended.out.last().map(|line| line.trim().to_string()).filter(|line| line.len() == 40 && line.bytes().all(|b| b.is_ascii_hexdigit()));
                seen.state = if ended.exit == Some(0) && commit.is_some() { WorktreeState::Made } else { WorktreeState::Failed };
                seen.commit = commit;
                seen.exit = ended.exit;
                seen.last_lines = ended.out.into_iter().chain(ended.err).collect();
            }
            None => seen.state = WorktreeState::Cut,
        },
        OutsideOutcome::Failed { word } if word.as_str() == "gate.send_failed" => {
            seen.state = WorktreeState::Failed;
            seen.last_lines = vec![format!("the host did not start git: {}", word.as_str())];
        }
        OutsideOutcome::Failed { .. } | OutsideOutcome::NotConfirmed => seen.state = WorktreeState::Cut,
    }
    let batch = Batch::new().put(Draft::of(key, kinds::WORKTREE, kept.place, &seen));
    Ok(Answer { batch, output: postcard::to_allocvec(&()).expect("plain data"), ..Answer::default() })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_branch_outside_gits_grammar_is_refused_before_anything_is_sent() {
        for good in ["seat/wren-1", "row/m3-git-bridge", "main", "a.b"] {
            assert!(branch_ok(good), "{good} is a branch's name");
        }
        for bad in ["", "-b", "/a", "a/", "a..b", "a b", "a~1", "a^", "a:b", "a?", "a*", "a[", "a\\b", "a.lock", "@", "a@{1}", "a/.b", ".a", "a\nb"] {
            assert!(!branch_ok(bad), "{bad:?} is refused");
        }
    }

    #[test]
    fn the_command_quotes_every_word_the_caller_names() {
        let asked = WorktreeArgs { repository: "/r".into(), branch: "seat/a".into(), worktree: "/tmp/it's here".into(), base: "main".into() };
        assert_eq!(command(&asked), "git worktree add -b 'seat/a' '/tmp/it'\\''s here' 'main' && git -C '/tmp/it'\\''s here' rev-parse --verify HEAD");
        assert_eq!(quoted("$(rm -rf /)"), "'$(rm -rf /)'", "a word in single quotes is never run");
    }
    // Guards against a seat, agent or calling body getting git run as the host user on the host machine.
    #[test]
    fn only_the_owners_own_direct_act_runs_a_worktree_as_the_host_user() {
        use core_pack_api::base::fingerprint::{Id, Purpose};
        use core_pack_api::decls::grant::Holder;
        use core_pack_api::rows::memory::MemoryCalls;
        use core_pack_api::rows::scope::{Moment, Place, ScopeValue};
        use core_pack_api::rows::store::{BlobHash, ByteRange, Row};
        use core_pack_api::{BoundEnvelope, PortAnswer, RequestKey};
        use std::cell::RefCell;

        fn id(label: &str) -> Id {
            Id::of(Purpose::new("git.worktree_test"), &[label.as_bytes()])
        }

        struct NoRows;
        impl View for NoRows {
            fn get(&self, _: &RowKey) -> Option<Row> {
                None
            }
            fn scan(&self, _: &core_pack_api::base::register::Name, _: &[u8]) -> Vec<(Vec<u8>, Row)> {
                Vec::new()
            }
            fn seq(&self) -> u64 {
                0
            }
        }

        struct Capturing {
            owner: Id,
            nested: bool,
            sent: RefCell<Option<ProcessRequest>>,
        }
        impl CoreCalls for Capturing {
            fn call_verb(&self, _: &core_pack_api::base::register::Name, _: &[u8]) -> core_pack_api::InnerCall {
                unreachable!("a worktree making calls no verb")
            }
            fn fill_outcome(&self, _: &PortCall) -> Option<PortAnswer> {
                None
            }
            fn call_port(&self, call: &PortCall, bytes: &[u8], bound: Option<&BoundEnvelope>) -> PortAnswer {
                assert_eq!(call, &PortCall::new(leaned::PROCESS_PORT, leaned::PROCESS_RUN));
                assert!(bound.is_none());
                let frame = RequestFrame::read(bytes).expect("the sent request reads");
                let run: ProcessRequest = serde_json::from_slice(&frame.body).expect("the sent run reads");
                assert!(self.sent.replace(Some(run)).is_none(), "one run is sent");
                PortAnswer::Journalled(RequestKey { act: id("act"), number: 0 })
            }
            fn stage_blob(&self, _: &[u8]) -> Result<BlobHash, Refusal> {
                unreachable!("a worktree making stages no bytes")
            }
            fn read_blob(&self, _: &dyn View, _: &RowKey, _: &BlobHash, _: ByteRange) -> Result<Vec<u8>, Refusal> {
                unreachable!("a worktree making reads no bytes")
            }
            fn memory(&self) -> &dyn MemoryCalls {
                unreachable!("a worktree making reads no row of Memory's")
            }
            fn owners(&self) -> Result<Vec<Id>, Refusal> {
                Ok(vec![self.owner])
            }
            fn called_by_a_body(&self) -> bool {
                self.nested
            }
        }

        fn owners_flag(actor: Id, nested: bool) -> bool {
            let core = Capturing { owner: id("owner"), nested, sent: RefCell::new(None) };
            let holder = Holder::person(actor);
            let cx = ActContext {
                actor: holder,
                for_whom: holder,
                place: Place::whole_world(id("world")),
                settings: Default::default(),
                at: Moment(0),
                act: id("act"),
                scope: ScopeValue::nothing(holder.id, Moment(0)),
            };
            let asked = WorktreeArgs { repository: "/repo".into(), branch: "seat/a".into(), worktree: "/wt/a".into(), base: "main".into() };
            make(&cx, &NoRows, &core, asked).expect("the making is journalled to the host's port");
            core.sent.borrow().as_ref().expect("one run was sent").owners
        }

        let (owner, seat) = (id("owner"), id("seat"));
        assert!(!owners_flag(seat, false), "a seat's or agent's worktree runs confined, not as the host user");
        assert!(!owners_flag(owner, true), "a body calling for the owner is not the owner's direct act");
        assert!(owners_flag(owner, false), "the owner's own direct act runs as the host user");
    }
}
