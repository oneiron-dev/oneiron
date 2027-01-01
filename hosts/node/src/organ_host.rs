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
    use crate::guest_tests::{call, open};
    use core_gate::words::NOT_AVAILABLE_HERE;
    use core_grant::{Holder, Reach};
    use core_pack_api::decls::grant::powers;
    use core_pack_api::{BodyForm, Declaration, VerbDecl, Version};
    use core_vault::log::log_place;
    use proofs_host::{Build, Vault, done, refused};
    use std::time::Duration;

    const PACK: Name = Name::new("example");
    const COUNT: Name = Name::new("example.count");
    const RELAY: Name = Name::new("example.relay");
    const STUTTER: Name = Name::new("example.stutter");
    const GARBLE: Name = Name::new("example.garble");

    // Postcard requests and replies travel in supervisor frames with a 16-byte echo tag.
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
"#;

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

    fn vault_of(host: Option<&Arc<NodeOrganHost>>, build: ContentHash) -> Vault {
        let host = host.map(|host| host.clone() as Arc<dyn OrganHost>);
        let build_with =
            Build::default().opening_with(move |opening| opening.ports.organ_host = host.clone());
        let mut vault = open(build_with);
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

    fn installed() -> (Arc<NodeOrganHost>, Vault) {
        let (organ, _) = fixture_driver(ORGAN);
        let build = organ.hash;
        let host = host_of(vec![organ]);
        let vault = vault_of(Some(&host), build);
        (host, vault)
    }

    #[test]
    fn a_missing_host_or_build_cannot_start_a_child() {
        let empty = host_of(vec![]);
        let (organ, _) = fixture_driver(ORGAN);
        for host in [None, Some(&empty)] {
            let mut vault = vault_of(host, organ.hash);
            assert_eq!(
                refused(call(&mut vault, COUNT, b"")).word,
                NOT_AVAILABLE_HERE
            );
        }
        assert!(empty.sessions().is_empty());
    }

    #[test]
    fn nested_calls_need_the_packs_own_grant_and_cannot_reenter_its_child() {
        let (_host, mut vault) = installed();
        vault.file("a", b"the file", log_place());
        assert_eq!(vault.open_file("a", log_place()), b"the file");
        assert_eq!(relay(&mut vault, b"pack.list_verbs"), "answered");
        let missing = core_grant::words::MISSING_POWER;
        assert_eq!(
            relay(&mut vault, b"filing.read\n\x01a"),
            format!("refused {missing}")
        );
        let too_deep = core_gate::call::words::NESTED_TOO_DEEP;
        assert_eq!(
            relay(&mut vault, b"example.count"),
            format!("refused {too_deep}")
        );
        assert_eq!(count(&mut vault).1, 4);
    }

    #[test]
    fn each_grant_reuses_a_child_until_revocation_or_switch_off() {
        let (host, mut vault) = installed();
        let (owner, calls) = count(&mut vault);
        assert_ne!(owner, std::process::id());
        assert_eq!(calls, 1);
        assert_eq!(count(&mut vault), (owner, 2));
        let guest = vault.let_in("guest", None);
        let grant = vault.grant(Holder::person(guest.person), None, &[COUNT], Reach::Vault);
        let (other, calls) = counted(vault.call_as(&guest.key, COUNT, &(), log_place()));
        assert!(other != owner && calls == 1);
        assert!(alive(owner) && alive(other));
        vault.take_back(grant);
        assert!(!alive(other) && alive(owner));
        let off = core_pack::verbs::SWITCH_OFF;
        done(vault.owner_answer(off.clone(), &PACK, log_place()), &off);
        assert!(!alive(owner));
        assert!(host.sessions().is_empty());
    }

    #[test]
    fn a_bad_frame_or_repeated_step_cannot_be_reused() {
        let (_host, mut vault) = installed();
        let (mut pid, _) = count(&mut vault);
        for verb in [GARBLE, STUTTER] {
            assert_eq!(
                refused(call(&mut vault, verb.clone(), b"")).word,
                ORGAN_FRAME
            );
            if verb == GARBLE {
                assert!(!alive(pid), "invalid reply must be reaped immediately");
            }
            let (next, calls) = count(&mut vault);
            assert!(next != pid && calls == 1 && !alive(pid));
            pid = next;
        }
    }
}
