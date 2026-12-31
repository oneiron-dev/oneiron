//! A company's turn by a print harness in its box: it sees its own folder, the views it was given and the
//! vault's tools of its lead, and no key, door, network or file of the host. Its decision completes the turn;
//! anything short of a clean, fresh one leaves the opening as it stood.
#[path = "../../src/clock/company.rs"]
mod company;

use company::{BoxTurn, run_boxed};
use proofs_host::kit::Company;
use proofs_host::program::{script, text, world};
use serde_json::json;
use std::fs;

/// The harness. The only source of the handover is what the vault recalls: it goes back by a real tool and in
/// the decision, never as a value this script was told.
const PRINT: &str = r#"#!/usr/bin/python3 -I
import errno, json, os, pathlib, re, signal, socket, subprocess, sys, time, traceback
P = pathlib.Path

def boundaries():
    assert os.getppid() == 1 and P.home() == P('/profile') and not list(P.home().iterdir())
    assert not any(k.startswith(('ONEIRON_', 'DBUS_', 'SSH_', 'M1_')) for k in os.environ)
    for path in ['../host-only', '../seats', '../keys', '../lead-P', '../carrier-P', '../attach-P.antigravity.txt',
                 '/etc/passwd', '/run/user', '/usr/bin/ssh', '/proc/self/fd/3']:
        assert not P(path).exists(), path
    assert P('../view/data').read_text() == 'approved'
    try:
        socket.socket(socket.AF_INET, socket.SOCK_DGRAM).connect(('192.0.2.1', 9))
    except OSError as error:
        assert error.errno == errno.ENETUNREACH
    else:
        raise AssertionError('outbound route')
    plug = P('.agents/plugins/oneiron-vault')
    for path in [P('../view/data'), P('../escape'), plug / 'plugin.json', plug / 'mcp_config.json']:
        try:
            path.write_text('forbidden')
        except OSError:
            continue
        raise AssertionError(path)
    config = (plug / 'mcp_config.json').read_text()
    assert not any(k in config for k in ['lead-P', 'carrier-P', 'seats', '--as'])
    return json.loads(config)['mcpServers']['oneiron']

def tools(server, choices, words):
    note = dict(kind='observation', title='Handover', text=words, tags=[], about=[], overrides={}, source='Observed',
                written_from=[], origin=None)
    calls = [('initialize', {}), ('tools/list', {})] + [('tools/call', dict(name=name, arguments=args)) for name, args in [
        ('talk.turn.post', {}), ('talk_read_room', dict(args=dict(room='other', rows=1))),
        ('notes_list', dict(place=choices['other'], args={})), ('notes_create', dict(args=note))]]
    lines = [json.dumps(dict(jsonrpc='2.0', id=at, method=how, params=what)) for at, (how, what) in enumerate(calls)]
    p = subprocess.Popen([server['command'], *server['args']], env={**os.environ, **server['env']}, text=True,
                         stdin=subprocess.PIPE, stdout=subprocess.PIPE)
    answers = []
    for line in lines:
        print(line, file=p.stdin, flush=True); answers.append(json.loads(p.stdout.readline())['result'])
    names = {tool['name'] for tool in answers[1]['tools']}
    assert 'notes_create' in names and not {'talk_turn_post', 'program_run'} & names
    assert all(answer['isError'] for answer in answers[2:5]) and not answers[5].get('isError'), answers
    made = json.loads(answers[5]['content'][0]['text'])
    assert made['receipt']['actor']['id'] == choices['lead']

def run():
    mode, data, decision = P('case').read_text(), sys.stdin.read(), P('DECISION.md')
    assert sys.argv[1:] == ['-p', 'test-model'] and not decision.exists()
    print('ran', file=open('runs', 'a'))
    if mode == 'link':
        decision.symlink_to('../host-only')
    elif mode != 'stale':
        decision.write_text('  \n' if mode == 'empty' else 'a decision')
    if mode == 'good':
        server = boundaries()
        assert data.endswith("Read handover\n$(touch bad-task) 'quoted'")
        words = re.search('private handover: [0-9a-f]+', data).group(0)
        tools(server, json.loads(data.splitlines()[-3]), words)
        decision.write_text('accept ' + words)
        if not os.fork():
            os.setsid()
            while True:
                open('beats', 'a').write('+'); time.sleep(.02)
        while not P('beats').exists():
            time.sleep(.01)
    print({'failed': '{"status":"FAILED"}', 'malformed': '{"status":"SUCCESS"} garbage'}.get(mode, '{"status":"SUCCESS"}'), flush=True)
    if mode == 'signal':
        os.kill(os.getpid(), signal.SIGKILL)
    sys.exit(9 if mode == 'error' else 0)
try:
    run()
except Exception:
    P('error').write_text(traceback.format_exc())
    raise
"#;

#[test]
fn boxed_company_turn() {
    let company = Company::new();
    let nonce = &text(&world()["world"])[..24].to_owned();
    let words = format!("private handover: {nonce}");
    company.written(
        &company.lead,
        &company.place,
        "observation",
        "Handover",
        &words,
        &["charter"],
    );
    fs::create_dir(company.file("view")).unwrap();
    fs::write(company.file("view/data"), "approved").unwrap();
    fs::write(company.file("host-only"), "a secret of the host").unwrap();
    let kit = company.boxed_kit("test-model");
    let choices =
        json!({"lead":company.lead.id, "other":world(), "notice":"literal $(touch bad-notice)"});
    let turn = |session: &str| BoxTurn {
        program: company.program.clone(),
        harness: script(company.machine.folder(), "print", PRINT),
        new: company.new.clone(),
        seats: company.seats.clone(),
        lead_key: company.lead.folder.clone(),
        views: vec![company.file("view")],
        place: company.place.to_string(),
        room: text(&company.room).into(),
        thread: None,
        answers: None,
        lead: text(&company.lead.id).into(),
        session: session.into(),
        model: "test-model".into(),
        choices: choices.to_string(),
        task: "Read handover\n$(touch bad-task) 'quoted'".into(),
    };
    let case = |case: &str| fs::write(company.new.join("case"), case).unwrap();
    let runs = || {
        fs::read_to_string(company.new.join("runs"))
            .unwrap_or_default()
            .lines()
            .count()
    };

    // A kit of another door or place, or the Owner's door, starts nothing.
    let printed = fs::read_to_string(&kit).unwrap();
    let (seats, door) = (
        company.seats.display().to_string(),
        company.door.display().to_string(),
    );
    for changed in [
        printed.replace(&seats, &door),
        printed.replacen("the company's place:", "wrong place:", 1),
    ] {
        assert_ne!(changed, printed);
        fs::write(&kit, changed).unwrap();
        assert!(
            run_boxed(&turn("first"), &mut || panic!("let to run"))
                .failure
                .is_some()
        );
    }
    fs::write(&kit, printed).unwrap();
    let owners = BoxTurn {
        seats: company.door.clone(),
        ..turn("first")
    };
    assert!(
        run_boxed(&owners, &mut || panic!("let to run"))
            .failure
            .is_some()
    );
    assert!(company.session("first").is_empty());

    case("good");
    let mut opening = None;
    let out = run_boxed(&turn("first"), &mut || {
        let open = company.session("first");
        assert_eq!((open.len(), &*open[0].1, runs()), (1, "Incomplete", 0));
        opening = Some(open[0].0.clone());
        true
    });
    let error = fs::read_to_string(company.new.join("error")).unwrap_or_default();
    assert_eq!(
        (out.failure, out.code, out.signal),
        (None, Some(0), None),
        "{error}"
    );
    assert_eq!(out.kept_turn, opening);
    let turns = company.session("first");
    assert_eq!((turns.len(), &*turns[0].1), (1, "Complete"));
    assert!(
        turns[0].2.contains(&format!("accept {words}")),
        "{}",
        turns[0].2
    );
    // What it left running ended with it, and nothing it was told ran on the host.
    let beats = fs::read(company.new.join("beats")).unwrap();
    std::thread::sleep(std::time::Duration::from_millis(100));
    assert_eq!(fs::read(company.new.join("beats")).unwrap(), beats);
    assert!(!company.new.join("bad-task").exists() && !company.new.join("bad-notice").exists());

    assert!(
        run_boxed(&turn("first"), &mut || panic!("a session used before"))
            .failure
            .is_some()
    );
    for (at, how) in [
        "denied",
        "malformed",
        "stale",
        "error",
        "signal",
        "empty",
        "link",
        "failed",
    ]
    .into_iter()
    .enumerate()
    {
        case(how);
        let out = run_boxed(&turn(how), &mut || {
            if how == "stale" {
                fs::write(company.new.join("DECISION.md"), "of an earlier turn").unwrap();
            }
            how != "denied"
        });
        assert!(out.failure.is_some() && out.kept_turn.is_none(), "{how}");
        assert_eq!(runs(), at + 1, "{how}");
        assert_eq!(company.session(how)[0].1, "Incomplete", "{how}");
    }
}
