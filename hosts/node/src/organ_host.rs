//! The host's organ port (`core_gate::host::OrganHost`, need G32): the builds of organs this host declared, run by
//! its supervisor of processes ([`crate::child`]) as [`ChildPolicy::Organ`] behind a fence this host proved, and the
//! Gate's messages carried to them.
//!
//! One child lives for each build under each Grant, so two Grants never share a child, and it stays warm between
//! calls: the next call of the same build under the same Grant goes to the same process. A message is the postcard
//! form of an [`OrganRequest`], and its answer the postcard form of an [`OrganReply`] and nothing more. A child ends,
//! killed and reaped before the call that found it out answers: when its step is refused (past its time or its bytes,
//! a pipe that ended, a Grant taken back), when its answer is no reply, when a new call finds it still waiting on the
//! answer of an earlier one (that call was left: what the child holds of it is not carried into another), when its
//! Grant is taken back ([`OrganHost::revoke_grant`]) and when its pack is no longer in force
//! ([`OrganHost::stop_build`]).
//!
//! What it can NOT do: start a build the supervisor did not declare, run behind a fence the host did not prove, or
//! hand a child anything but the Gate's message. One call is answered at a time: a step holds the table of children,
//! so a stop of a build waits for the step that runs, and a revoke ends that step's child through the supervisor.

use crate::child::{ChildBudget, ChildLease, ChildPolicy, ChildSpec, Supervisor};
use core_base::fingerprint::Id;
use core_base::register::{Name, Refusal};
use core_gate::host::{OrganHost, OrganReply, OrganRequest};
use core_pack::words::ORGAN_FRAME;
use core_pack_api::ContentHash;
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

/// The Gate answers a nested act that no child of this build under this Grant waits on: its child ended, or was
/// started again by another call. Nothing is sent.
pub const ORGAN_CALL_LOST: Name = Name::new("host.organ_call_lost");

/// One live child and the step of the nested act it waits on, when it waits on one.
struct Session {
    lease: ChildLease,
    awaits: Option<u64>,
}

/// The children by their build and the Grant they run under.
type Sessions = BTreeMap<(ContentHash, Id), Session>;

/// The base host's organ host over its [`Supervisor`]: every organ starts behind `fence` within `budget`.
pub struct NodeOrganHost {
    supervisor: Arc<Supervisor>,
    fence: Name,
    budget: ChildBudget,
    sessions: Mutex<Sessions>,
}

impl NodeOrganHost {
    /// An organ host of the builds `supervisor` declared, each behind the fence named `fence` (one the supervisor
    /// proved) and within `budget` for every step.
    pub fn new(supervisor: Arc<Supervisor>, fence: Name, budget: ChildBudget) -> NodeOrganHost {
        NodeOrganHost {
            supervisor,
            fence,
            budget,
            sessions: Mutex::new(Sessions::new()),
        }
    }

    fn sessions(&self) -> MutexGuard<'_, Sessions> {
        self.sessions.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn start(&self, build: ContentHash, grant: Id) -> Result<Session, Refusal> {
        let spec = ChildSpec {
            policy: ChildPolicy::Organ,
            build,
            fence: self.fence.clone(),
            grant,
            budget: self.budget.clone(),
        };
        let lease = self.supervisor.start(&spec)?;
        Ok(Session {
            lease,
            awaits: None,
        })
    }
}

impl OrganHost for NodeOrganHost {
    fn has_build(&self, build: &ContentHash) -> bool {
        self.supervisor.has_build(*build)
    }

    fn call(
        &self,
        build: ContentHash,
        grant: Id,
        request: &OrganRequest,
    ) -> Result<OrganReply, Refusal> {
        let mut sessions = self.sessions();
        // Taken out for the step: on every refusal below it is dropped, and its child is killed and reaped with it.
        let warm = sessions.remove(&(build, grant));
        let mut session = match (request, warm) {
            (OrganRequest::Start { .. }, Some(warm)) if warm.awaits.is_none() => warm,
            (OrganRequest::Start { .. }, left) => {
                drop(left);
                self.start(build, grant)?
            }
            (OrganRequest::Resume { step, .. }, Some(warm)) if warm.awaits == Some(*step) => warm,
            (OrganRequest::Resume { step, .. }, _) => {
                let why = format!(
                    "no child of the build {} waits on the step {step}",
                    build.short()
                );
                return Err(Refusal::new(ORGAN_CALL_LOST, why));
            }
        };
        let message = postcard::to_allocvec(request).map_err(|why| {
            Refusal::new(ORGAN_FRAME, format!("the request does not encode: {why}"))
        })?;
        let answer = session.lease.step(&message)?;
        let Ok((reply, [])) = postcard::take_from_bytes::<OrganReply>(&answer) else {
            let why = format!(
                "the organ of the build {} answered {} bytes that are no reply",
                build.short(),
                answer.len()
            );
            return Err(Refusal::new(ORGAN_FRAME, why));
        };
        session.awaits = match &reply {
            OrganReply::CallVerb { step, .. } => Some(*step),
            OrganReply::Done { .. } | OrganReply::Refused { .. } => None,
        };
        sessions.insert((build, grant), session);
        Ok(reply)
    }

    fn revoke_grant(&self, grant: Id) {
        // The supervisor first: it ends a child in the middle of its step too, and starts none under the Grant again.
        self.supervisor.revoke(&grant);
        self.sessions().retain(|(_, under), _| *under != grant);
    }

    fn stop_build(&self, build: ContentHash) {
        self.sessions().retain(|(of, _), _| *of != build);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::child::{Fence, PROCESS_FENCE, PinnedBuild};
    use crate::fenced_code::fixture_driver;
    use core_gate::words::NOT_AVAILABLE_HERE;
    use core_grant::{Holder, Reach};
    use core_pack_api::decls::grant::powers;
    use core_pack_api::{ActInput, BodyForm, Declaration, VerbDecl, Version};
    use core_secret::KeyHandle;
    use core_vault::log::log_place;
    use proofs_host::large_files::filing;
    use proofs_host::{Build, Vault, done, refused};
    use std::time::Duration;

    const PACK: Name = Name::new("example");
    /// Answers the child's process id and how many calls it has started.
    const COUNT: Name = Name::new("example.count");
    /// Asks for one nested act, the verb its arguments name, and answers what came of it.
    const RELAY: Name = Name::new("example.relay");
    /// Asks for two nested acts under the same step.
    const STUTTER: Name = Name::new("example.stutter");
    /// Answers bytes that are no reply.
    const GARBLE: Name = Name::new("example.garble");

    /// The organ of the tests: it reads the supervisor's frames (a length, a flag, the data, with a tag of 16 bytes
    /// before each message, said again before its answer) and speaks the postcard forms of the Gate's requests and
    /// replies.
    const ORGAN: &str = r#"import os, sys
pipe_in, pipe_out = sys.stdin.buffer, sys.stdout.buffer
tag, calls = b'', 0

def number(n):
    low, more = n & 127, n >> 7
    return bytes([low | 128]) + number(more) if more else bytes([low])

def blob(data):
    return number(len(data)) + data

def take_number(data, at):
    n = shift = 0
    while True:
        n, shift, at = n | (data[at] & 127) << shift, shift + 7, at + 1
        if data[at - 1] < 128:
            return n, at

def take_blob(data, at):
    size, at = take_number(data, at)
    return data[at:at + size], at + size

def hear():
    global tag
    data = b''
    while True:
        head = pipe_in.read(5)
        if len(head) < 5:
            os._exit(0)
        data += pipe_in.read(int.from_bytes(head[:4], 'little'))
        if head[4] == 0:
            tag = data[:16]
            return data[16:]

def say(reply):
    said = tag + reply
    pipe_out.write(len(said).to_bytes(4, 'little') + b'\0' + said)
    pipe_out.flush()

def ask(step, verb, args):
    say(b'\1' + number(step) + blob(verb) + blob(args))
    answer = hear()
    _, at = take_number(answer, 1)
    said, _ = take_blob(answer, at + 1)
    return [b'answered', b'not at hand ' + said, b'refused ' + said][answer[at]]

def done(output):
    say(b'\0' + blob(output))

while True:
    request = hear()
    verb, at = take_blob(request, 1)
    args, _ = take_blob(request, at)
    calls += 1
    if verb == b'example.count':
        done(b'%d %d' % (os.getpid(), calls))
    elif verb == b'example.relay':
        inner, _, inner_args = args.partition(b'\n')
        done(ask(1, inner, inner_args))
    elif verb == b'example.stutter':
        ask(1, b'pack.list_verbs', b'')
        done(ask(1, b'pack.list_verbs', b''))
    elif verb == b'example.garble':
        say(b'\7\7\7')
    else:
        say(b'\2' + blob(b'example.no_such_verb') + blob(b'the organ has no such verb'))
"#;

    fn organ() -> PinnedBuild {
        fixture_driver(ORGAN).0
    }

    /// An organ host of `builds` behind the process fence.
    fn host_of(builds: Vec<PinnedBuild>) -> Arc<NodeOrganHost> {
        let supervisor = Arc::new(Supervisor::new(builds, vec![Fence::process()]));
        let budget = ChildBudget {
            step: Duration::from_secs(10),
            answer_bytes: 1 << 20,
            frame_bytes: 1 << 16,
            memory_bytes: 1 << 30,
            processes: 64,
            descriptors: 64,
            setting: Name::new("test.organ_step_budget"),
        };
        Arc::new(NodeOrganHost::new(supervisor, PROCESS_FENCE, budget))
    }

    /// A vault with the filing pack and a pack whose body is the organ `build`, opened with `host` as its organ host.
    fn vault_of(host: Option<&Arc<NodeOrganHost>>, build: ContentHash) -> Vault {
        let (files, body) = filing();
        let host = host.map(|host| host.clone() as Arc<dyn OrganHost>);
        let build_with = Build::default()
            .with_pack(files.clone(), body)
            .opening_with(move |opening| opening.ports.organ_host = host.clone());
        let mut vault = Vault::open(build_with);
        vault.install(&files);
        let mut pack = Declaration::new(PACK, Version::new(1, 0, 0));
        pack.body = BodyForm::Organ { build };
        for verb in [COUNT, RELAY, STUTTER, GARBLE] {
            let (input, output) = (Name::new("example.input"), Name::new("example.output"));
            pack.verbs.push(VerbDecl::read(verb, input, output));
        }
        pack.grant_asked.powers.extend([powers::READ, COUNT]);
        vault.install(&pack);
        vault
    }

    /// The Owner's call of `verb` with `args`.
    fn call(vault: &mut Vault, verb: Name, args: &[u8]) -> core_gate::types::CallAnswer {
        let frame = ActInput {
            args: args.to_vec(),
            ..ActInput::default()
        };
        vault.owner_frame(verb, frame, log_place())
    }

    /// What [`COUNT`] answered: the child's process id, and its calls so far.
    fn counted(answer: core_gate::types::CallAnswer) -> (u32, u32) {
        let (output, _) = done(answer, &COUNT);
        let text = String::from_utf8(output).expect("the organ answers text");
        let (pid, calls) = text.split_once(' ').expect("a process id and a count");
        (
            pid.parse().expect("a process id"),
            calls.parse().expect("a count"),
        )
    }

    fn count(vault: &mut Vault) -> (u32, u32) {
        counted(call(vault, COUNT, b""))
    }

    fn count_as(vault: &mut Vault, key: &KeyHandle) -> (u32, u32) {
        counted(vault.call_as(key, COUNT, &(), log_place()))
    }

    /// What the organ answered of the nested act [`RELAY`] asked for.
    fn relay(vault: &mut Vault, asked: &[u8]) -> String {
        let (output, _) = done(call(vault, RELAY, asked), &RELAY);
        String::from_utf8(output).expect("the organ answers text")
    }

    /// A child still exists until reaped, including while it waits as a zombie.
    fn alive(pid: u32) -> bool {
        let pid = libc::pid_t::try_from(pid).unwrap();
        assert!(pid > 0);
        // SAFETY: signal zero probes this one PID without delivering a signal.
        if unsafe { libc::kill(pid, 0) } == 0 {
            return true;
        }
        match std::io::Error::last_os_error().raw_os_error() {
            Some(libc::ESRCH) => false,
            Some(libc::EPERM) => true,
            error => panic!("cannot check PID {pid}: {error:?}"),
        }
    }

    /// PK6 and PK22: with no organ host, or with one that did not declare the pinned build, the installed verb is
    /// reported as not available here, and no process is started for it.
    #[test]
    fn up5_organ_without_host_or_build_is_not_available_here() {
        let organ = organ();
        let mut bare = vault_of(None, organ.hash);
        assert_eq!(
            refused(call(&mut bare, COUNT, b"")).word,
            NOT_AVAILABLE_HERE
        );
        let host = host_of(Vec::new());
        let mut without_build = vault_of(Some(&host), organ.hash);
        let answer = call(&mut without_build, COUNT, b"");
        assert_eq!(refused(answer).word, NOT_AVAILABLE_HERE);
        assert!(host.sessions().is_empty());
    }

    /// The organ's verb is answered by a real process of the pinned build, and the next call under the same Grant
    /// goes to the same process.
    #[test]
    fn up5_organ_real_child_process_answers_verb_and_reuses_warm_lease() {
        let organ = organ();
        let host = host_of(vec![organ.clone()]);
        let mut vault = vault_of(Some(&host), organ.hash);
        let (first, second) = (count(&mut vault), count(&mut vault));
        assert_ne!(first.0, std::process::id());
        assert_eq!((first.1, second), (1, (first.0, 2)));
        assert!(alive(first.0));
    }

    /// A nested act an organ asks for is judged under the organ's own pack too: what its Grant gives is answered, and
    /// what only the caller's Grant gives is refused, though the caller may do it alone.
    #[test]
    fn up5_organ_nested_call_verb_enforces_pack_grant_and_blocks_escalation() {
        let organ = organ();
        let host = host_of(vec![organ.clone()]);
        let mut vault = vault_of(Some(&host), organ.hash);
        vault.file("a", b"the file", log_place());
        assert_eq!(vault.open_file("a", log_place()), b"the file");
        assert_eq!(relay(&mut vault, b"pack.list_verbs"), "answered");
        let missing = core_grant::words::MISSING_POWER;
        assert_eq!(
            relay(&mut vault, b"filing.read\n\x01a"),
            format!("refused {missing}")
        );
    }

    /// A child answers one call at a time: a nested act that would start the same organ under the same Grant again
    /// is refused before the host hears of it, and the call that asked goes on.
    #[test]
    fn up5_organ_nested_call_of_its_own_verb_is_refused_not_crossed() {
        let organ = organ();
        let host = host_of(vec![organ.clone()]);
        let mut vault = vault_of(Some(&host), organ.hash);
        let too_deep = core_gate::call::words::NESTED_TOO_DEEP;
        assert_eq!(
            relay(&mut vault, b"example.count"),
            format!("refused {too_deep}")
        );
        assert_eq!(
            count(&mut vault).1,
            2,
            "the one child answered the relay and this"
        );
    }

    /// A Grant taken back ends the child that ran under it, and no other. A pack switched off ends every child of
    /// its build. Each is gone, killed and reaped, when the Owner's act is done.
    #[test]
    fn up5_organ_grant_revoke_and_pack_switch_off_kill_live_child() {
        let organ = organ();
        let host = host_of(vec![organ.clone()]);
        let mut vault = vault_of(Some(&host), organ.hash);
        let (owners, _) = count(&mut vault);
        let guest = vault.let_in("guest", None);
        let grant = vault.grant(Holder::person(guest.person), None, &[COUNT], Reach::Vault);
        let (guests, calls) = count_as(&mut vault, &guest.key);
        assert!(
            guests != owners && calls == 1,
            "a Grant has a child of its own"
        );
        assert!(alive(owners) && alive(guests));
        vault.take_back(grant);
        assert!(!alive(guests) && alive(owners));
        let off = core_pack::verbs::SWITCH_OFF;
        done(vault.owner_answer(off.clone(), &PACK, log_place()), &off);
        assert!(!alive(owners));
        assert!(host.sessions().is_empty());
    }

    /// An answer that is no reply ends the child before the call is refused, and the next call starts another.
    #[test]
    fn up5_organ_malformed_reply_kills_child_and_refuses_cleanly() {
        let organ = organ();
        let host = host_of(vec![organ.clone()]);
        let mut vault = vault_of(Some(&host), organ.hash);
        let (garbling, _) = count(&mut vault);
        assert_eq!(refused(call(&mut vault, GARBLE, b"")).word, ORGAN_FRAME);
        assert!(!alive(garbling));
        let (next, calls) = count(&mut vault);
        assert!(next != garbling && calls == 1);
    }

    /// An organ that asks twice under one step is refused by the Gate, and the child left waiting is not asked
    /// again: the next call ends it and starts another.
    #[test]
    fn up5_organ_step_that_does_not_rise_is_refused() {
        let organ = organ();
        let host = host_of(vec![organ.clone()]);
        let mut vault = vault_of(Some(&host), organ.hash);
        let (stuttering, _) = count(&mut vault);
        assert_eq!(refused(call(&mut vault, STUTTER, b"")).word, ORGAN_FRAME);
        let (next, calls) = count(&mut vault);
        assert!(next != stuttering && calls == 1 && !alive(stuttering));
    }
}
