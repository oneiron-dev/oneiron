//! The host says what each path to a model is, and the Gate believes it only for exactly the path that was wired, a
//! live session of this vault, and a peer that is still a machine of the Owner's.

#[path = "../laboratory/mod.rs"]
mod laboratory;
use core_base::register::Name;
use core_gate::effect::{LookUp, OutsidePort, SendOutcome};
use core_gate::host::model_channel::ChannelKind::{External, InProcess, Paired, Supervised};
use core_gate::host::model_channel::*;
use core_machine::MachineId;
use core_pack_api::{ContentHash, PortCall, Version};
use core_people::PersonId;
use laboratory::*;
use std::sync::{Arc, Mutex};

struct Far;

impl OutsidePort for Far {
    fn send(&self, _: core_base::fingerprint::Id, request: &[u8]) -> SendOutcome {
        SendOutcome::Sent {
            answer: request.to_vec(),
        }
    }
    fn look_up(&self, _: core_base::fingerprint::Id, _: &[u8]) -> LookUp {
        LookUp::CannotTell
    }
}

fn outside() -> PortCall {
    PortCall::new(Name::new("far"), Name::new("far.send"))
}

fn path(transport: Transport) -> ModelPath {
    model_path(
        PortCall::new(Name::new("model"), Name::new("model.ask")),
        transport,
    )
}

fn runtime() -> Transport {
    Transport::Runtime(Arc::new(EchoRuntime))
}

fn facts<'a>(lab: &'a Lab, path: &'a ModelPath) -> Facts<'a> {
    Facts {
        path,
        vault: lab.vault_id(),
        owner: lab.owner,
        machines: &lab.gate.folded.machine,
    }
}

#[test]
fn gate_proves_the_model_channel() {
    let mut lab = Lab::rooted();
    let peer = Paired(MachineId(lab.pair().machine()));
    let (home, mut far) = (path(runtime()), path(Transport::Http(Arc::new(Far))));
    far.outside.push(outside());
    let believed = |link: Link, path: &ModelPath| {
        let registry = Registry::new(vec![link]);
        registry
            .resolve(&facts(&lab, path))
            .map(|bound| bound.kind())
    };
    let elsewhere = External(id("a destination"));
    for (path, kind) in [
        (&home, InProcess),
        (&home, Supervised),
        (&home, peer),
        (&far, elsewhere),
    ] {
        let link = lab.model_link(path.clone(), kind);
        assert_eq!(believed(link, path), Some(kind));
    }
    // What goes over the wire to elsewhere is never at home, and what is at home sends nothing outside.
    for kind in [InProcess, Supervised, peer] {
        let wired = path(Transport::Http(Arc::new(Far)));
        assert_eq!(believed(lab.model_link(wired.clone(), kind), &wired), None);
        let mut leaks = home.clone();
        leaks.outside.push(outside());
        assert_eq!(believed(lab.model_link(leaks.clone(), kind), &leaks), None);
    }
    let stranger = Paired(MachineId(id("no machine of ours")));
    assert_eq!(
        believed(lab.model_link(home.clone(), stranger), &home),
        None
    );

    // Another path than the wired one, in any part.
    let changes: [fn(&mut ModelPath); 9] = [
        |p| p.body = path(runtime()).body,
        |p| p.pin.version = Version::new(2, 0, 0),
        |p| p.pin.hash = ContentHash::of(b"other"),
        |p| p.call.operation = Name::new("model.other"),
        |p| p.call.filler = None,
        |p| p.call.filler = Some(Name::new("other")),
        |p| p.entry = Name::new("standin.other"),
        |p| p.transport = runtime(),
        |p| p.outside.push(outside()),
    ];
    for change in changes {
        let mut other = home.clone();
        change(&mut other);
        assert_eq!(
            believed(lab.model_link(home.clone(), InProcess), &other),
            None
        );
    }
    // Another session than the one that was expected, or none.
    let changes: [fn(&mut Session); 3] = [
        |s| s.vault = id("another vault"),
        |s| s.kind = Supervised,
        |s| s.transport = runtime(),
    ];
    for change in changes {
        let mut session = lab.session(&home, InProcess);
        change(&mut session);
        let mut link = lab.model_link(home.clone(), InProcess);
        link.attest = Some(Arc::new(move || Some(session.clone())));
        assert_eq!(believed(link, &home), None);
    }
    let mut unattested = lab.model_link(home.clone(), InProcess);
    unattested.attest = None;
    assert_eq!(believed(unattested, &home), None);
    let twice = [(); 2].map(|_| lab.model_link(home.clone(), InProcess));
    let twice = Registry::new(twice.into());
    assert!(
        twice.resolve(&facts(&lab, &home)).is_none(),
        "two links of one path"
    );
}

/// A channel once proved is looked at again when it is used: the session, the vault, the person and the peer.
#[test]
fn a_proved_channel_is_used_only_while_it_stands() {
    let mut lab = Lab::rooted();
    let peer = MachineId(lab.pair().machine());
    let home = path(runtime());
    let live = Arc::new(Mutex::new(lab.session(&home, Paired(peer))));
    let link = |live: &Arc<Mutex<Session>>| {
        let live = live.clone();
        let mut link = lab.model_link(home.clone(), Paired(peer));
        link.attest = Some(Arc::new(move || Some(live.lock().unwrap().clone())));
        link
    };
    let registry = Registry::new(vec![link(&live)]);
    let now = facts(&lab, &home);
    let ask = |bound, facts: &Facts| {
        registry.with_channel(bound, facts, |transport, generation| match transport {
            Transport::Runtime(port) => port.accept(generation, b"a question").unwrap(),
            Transport::Http(_) => unreachable!(),
        })
    };
    let proved = || registry.resolve(&now).unwrap();
    assert_eq!(ask(proved(), &now), Some(b"a question".to_vec()));
    assert!(
        !Registry::new(vec![link(&live)]).revalidate(&proved(), &now),
        "another host's proof"
    );

    let mut machines = lab.gate.folded.machine.clone();
    machines.remove(&peer);
    let elsewhere = [
        Facts {
            vault: id("another vault"),
            ..now
        },
        Facts {
            owner: PersonId(id("another person")),
            ..now
        },
        Facts {
            machines: &machines,
            ..now
        },
    ];
    for facts in &elsewhere {
        assert!(!registry.revalidate(&proved(), facts));
        assert_eq!(ask(proved(), facts), None);
    }
    let before = proved();
    live.lock().unwrap().generation = id("the next session");
    assert!(!registry.revalidate(&before, &now));
    assert_eq!(ask(before, &now), None);
    assert!(ask(proved(), &now).is_some());
}
