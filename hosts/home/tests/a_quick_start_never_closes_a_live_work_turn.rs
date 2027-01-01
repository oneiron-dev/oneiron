use crate::kept::{Desk, Kept};
use host_node::hook::{ENDED_WITHOUT_END_MARK, HARNESS_GONE_GRACE_SECONDS};
use std::process::{Child, Command, Stdio};

const WORK: &str = "ONEIRON_MARK_SCOPE=work";

impl Desk {
    fn under(&self, name: &str, env: Option<&str>) {
        let room = self.main_room();
        let session = self.home.session(&self.seat, &room, name, "mend the gate");
        let script = env.map(|env| format!("#!/bin/sh\n{env} \"$@\"\n"));
        #[cfg(target_os = "macos")]
        crate::mac_session::start(&session, script.as_deref());
        #[cfg(not(target_os = "macos"))]
        match script {
            Some(script) => session.start_under(&script),
            None => session.start(),
        };
    }

    fn for_session(&self, name: &str) -> Kept {
        let rows = self.home.turns(&self.room, 40);
        let opened = format!("session: {name}");
        let mut turns = proofs_host::kit::list(&rows["turns"])
            .iter()
            .map(Kept::from_turn);
        turns
            .find(|t| t.says(&opened))
            .unwrap_or_else(|| panic!("no turn of {name}: {rows}"))
    }
}

fn lasting() -> Child {
    // EOF on drop also stops the harness if an assertion unwinds.
    Command::new("/bin/cat")
        .stdin(Stdio::piped())
        .spawn()
        .unwrap()
}

#[test]
fn a_harness_that_ends_with_its_start_leaves_its_turn_open_through_the_grace() {
    let desk = Desk::for_work();
    desk.under("work", Some(""));
    #[cfg(target_os = "macos")]
    crate::mac_session::gone(&desk.seat, "work", false);
    assert!(!desk.mark("work").contains("harness-source "));
    desk.under("talk", None);
    desk.for_session("work")
        .incomplete(&[], &[ENDED_WITHOUT_END_MARK]);
    desk.age_mark("work", HARNESS_GONE_GRACE_SECONDS + 5, 0);
    desk.under("talk-again", None);
    desk.for_session("work")
        .complete(&[ENDED_WITHOUT_END_MARK], &[]);
}

#[test]
fn a_named_harness_keeps_its_turn_open_while_it_lives_and_not_a_moment_longer() {
    let desk = Desk::for_work();
    let mut harness = lasting();
    let pid = harness.id();
    let named = format!("ONEIRON_HARNESS_PID={pid}");
    #[cfg(target_os = "macos")]
    let named = format!("ONEIRON_HARNESS_MACHINE=remote {named}");
    desk.under("work", Some(&named));
    #[cfg(target_os = "macos")]
    crate::mac_session::kept(&desk.seat, "work");
    let mark = desk.mark("work");
    #[cfg(not(target_os = "macos"))]
    let line = format!("harness {pid}/");
    #[cfg(target_os = "macos")]
    let line = "harness far remote".to_owned();
    assert!(
        mark.contains(&line) && mark.contains("harness-source explicit"),
        "{mark}"
    );
    desk.under("talk", None);
    desk.age_mark("work", HARNESS_GONE_GRACE_SECONDS + 5, 0);
    desk.under("talk-again", None);
    desk.for_session("work")
        .incomplete(&[], &[ENDED_WITHOUT_END_MARK]);
    harness.kill().unwrap();
    harness.wait().unwrap();
    #[cfg(target_os = "macos")]
    crate::mac_session::expired(&desk.seat, "work");
    desk.under("talk-once-more", None);
    desk.for_session("work")
        .complete(&[ENDED_WITHOUT_END_MARK], &[]);
}

#[test]
fn a_room_start_never_closes_a_work_turn_and_the_next_work_start_does() {
    let desk = Desk::for_work();
    desk.under("work", Some(WORK));
    #[cfg(target_os = "macos")]
    crate::mac_session::gone(&desk.seat, "work", false);
    assert!(desk.mark("work").lines().any(|l| l == "scope work"));
    desk.age_mark("work", HARNESS_GONE_GRACE_SECONDS + 5, 0);
    desk.under("talk", None);
    desk.for_session("work")
        .incomplete(&[], &[ENDED_WITHOUT_END_MARK]);
    desk.under("work-next", Some(WORK));
    desk.for_session("work")
        .complete(&[ENDED_WITHOUT_END_MARK], &[]);
    let mut talk = lasting();
    desk.under(
        "talk-held",
        Some(&format!("ONEIRON_HARNESS_PID={}", talk.id())),
    );
    talk.kill().unwrap();
    talk.wait().unwrap();
    #[cfg(target_os = "macos")]
    crate::mac_session::gone(&desk.seat, "talk-held", true);
    desk.under("work-last", Some(WORK));
    desk.for_session("talk-held")
        .incomplete(&[], &[ENDED_WITHOUT_END_MARK]);
}
