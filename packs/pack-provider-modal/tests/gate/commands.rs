//! Commands in a box: sent once, told once, and read by a read.

use crate::bench::Bench;
use crate::service::{Fault, On, WS_A};
use forms_compute::names::{op, words as said};
use forms_compute::rent::*;
use pack_provider_modal::words;
use serde_json::json;

#[test]
fn a_command_runs_once_and_its_output_is_read_by_stretches() {
    let mut b = Bench::new();
    let resource = b.a_box("a box");
    let ask = b.exec_ask(&resource, "a command");
    let asked: ExecSeen = b.ask(op::EXEC, &ask).unwrap();
    assert_eq!(asked.state, ExecState::Asked);
    b.ticks();
    {
        let heard = b.heard();
        let [told] = heard.execs.as_slice() else {
            panic!("one command, one word");
        };
        // Taken is not ended.
        assert_eq!((told.state, told.exit), (ExecState::Running, None));
        assert_eq!(told.lease_key, ask.lease_rev.row);
    }
    let again: ExecSeen = b.ask(op::EXEC, &ask).unwrap();
    b.ticks();
    assert_eq!((again.state, b.far.asked(On::Exec)), (ExecState::Asked, 1));
    let sent = b.far.bodies(On::Exec).remove(0);
    let command = json!(["cargo", "test", "a part with a 'quote'"]);
    assert_eq!(
        (&sent["command"], &sent["cwd"], &sent["timeout_s"]),
        (&command, &json!("/work"), &json!(2))
    );

    let out: Vec<u8> = (0..=255).collect();
    let read = b.exec_read_ask(&ask, 0, 100);
    {
        let mut far = b.far.far();
        let one = far.of(WS_A).commands.values_mut().next().unwrap();
        one.out = out.clone();
        assert_eq!(one.asked["command"], command);
    }
    let seen: ExecSeen = b.ask(op::EXEC_READ, &read).unwrap();
    assert_eq!((seen.state, seen.exit), (ExecState::Running, None));
    for (code, timed_out, state) in [
        (0, false, ExecState::Exited),
        (-7, false, ExecState::Exited),
        (124, true, ExecState::TimedOut),
    ] {
        let end = Some((code, timed_out));
        let mut far = b.far.far();
        far.of(WS_A).commands.values_mut().next().unwrap().end = end;
        drop(far);
        let seen: ExecSeen = b.ask(op::EXEC_READ, &read).unwrap();
        assert_eq!((seen.state, seen.exit), (state, Some(code)));
    }
    let mut whole = Vec::new();
    while whole.len() < out.len() {
        let read = b.exec_read_ask(&ask, whole.len() as u64, 100);
        let seen: ExecSeen = b.ask(op::EXEC_READ, &read).unwrap();
        assert_eq!(
            (seen.from, seen.out_len, seen.took_ms),
            (whole.len() as u64, 256, Some(412))
        );
        whole.extend(seen.out);
    }
    assert_eq!(whole, out);
    let beyond = b.exec_read_ask(&ask, 1_000, 100);
    let seen: ExecSeen = b.ask(op::EXEC_READ, &beyond).unwrap();
    assert_eq!((seen.out.len(), seen.out_len), (0, 256));
}

#[test]
fn a_command_goes_into_no_box_but_a_standing_one_of_this_vault() {
    let mut b = Bench::new();
    let resource = b.a_box("a box");
    let good = b.exec_ask(&resource, "a command");
    let changes: [(fn(&mut ExecAsk), _); 6] = [
        (|ask| ask.command.clear(), words::UNREADABLE),
        (|ask| ask.timeout_ms = 0, words::UNREADABLE),
        (|ask| ask.cwd = "/work/../etc".into(), words::UNREADABLE),
        (|ask| ask.resource.id = "sb-9999".into(), words::NOT_ITS_OWN),
        (|ask| ask.resource.create_key = ask.op_id, said::NOT_FOUND),
        (
            |ask| ask.ctx.binding_commit = ask.op_id,
            words::WRONG_ACCOUNT,
        ),
    ];
    for (change, word) in changes {
        let mut ask = good.clone();
        change(&mut ask);
        assert_eq!(b.ask::<ExecSeen>(op::EXEC, &ask), Err(word));
    }
    b.far.far().of(WS_A).digest = "blake3:0".into();
    let wrong = Err(words::WRONG_CONTROL_APP);
    assert_eq!(b.ask::<ExecSeen>(op::EXEC, &good), wrong);
    b.far.far().of(WS_A).digest = pack_provider_modal::wire::control_app();

    let read = b.exec_read_ask(&good, 0, 10);
    let seen: ExecSeen = b.ask(op::EXEC_READ, &read).unwrap();
    assert_eq!(seen.state, ExecState::CannotTell);
    let key = b.label_of("a box");
    let now = b.v.now();
    b.far.far().of(WS_A).end(&key, "timeout", now);
    for operation in [op::EXEC, op::EXEC_READ] {
        let heard = match operation == op::EXEC {
            true => b.ask::<ExecSeen>(operation, &good),
            false => b.ask::<ExecSeen>(operation, &read),
        };
        assert_eq!(heard, Err(said::NOT_FOUND));
    }
    assert_eq!(b.far.asked(On::Exec), 0);
}

/// Nobody heard whether the command was taken: it is asked about by its id, and not sent again.
#[test]
fn a_command_whose_reply_is_lost_is_not_sent_again() {
    let mut b = Bench::new();
    let resource = b.a_box("a box");
    for (fault, state) in [
        (Fault::ReplyLost, ExecState::Running),
        (Fault::Status(500), ExecState::CannotTell),
        (Fault::Dropped, ExecState::CannotTell),
    ] {
        let name = format!("{fault:?}");
        let ask = b.exec_ask(&resource, &name);
        let sent = b.far.asked(On::Exec);
        b.far.far().lay(On::Exec, fault);
        b.ask::<ExecSeen>(op::EXEC, &ask).unwrap();
        b.ticks();
        b.later(120_000);
        b.ticks();
        b.ask::<ExecSeen>(op::EXEC, &ask).unwrap();
        b.ticks();
        assert_eq!(b.far.asked(On::Exec), sent + 1, "{name}");
        let told = |told: &&ExecTold| told.exec_id == ask.op_id;
        let told = b.heard().execs.iter().rfind(told).map(|told| told.state);
        assert!(told.is_none_or(|told| told == state), "{name}: {told:?}");
        let read = b.exec_read_ask(&ask, 0, 10);
        let seen: ExecSeen = b.ask(op::EXEC_READ, &read).unwrap();
        assert_eq!(seen.state, state, "{name}");
    }
}
