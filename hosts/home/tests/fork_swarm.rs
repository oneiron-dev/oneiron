//! The program of `docs/ops/fork-templates.md`, as it stands there: a resident starts different members from one Code
//! Mode program and keeps what one of them was told. The packs, the Gate and the JavaScript fence are the real ones. The
//! one stand-in fills `model.slot` and keeps each request it is handed, so no model and no network is reached.
mod seat_window_support;

use core_pack_api::decls::grant::pack_holder;
use host_home::linked::linked;
use host_node::forms::Forms;
use host_node::program::fenced_runner_with_forms;
use pack_model_routing::forms::Role;
use proofs_host::program::{Home, Seat, read, text};
use proofs_host::seats::{Served, key_of};
use proofs_host::shows;
use seat_window_support::{
    DoorSession, SCRIPTED_OFFER, SCRIPTED_SLOT_PACK, ScriptedSlot, ScriptedSlotBody,
    scripted_slot_declaration,
};
use serde_json::{Value, json};
use std::sync::Arc;

const GUIDE: &str = include_str!("../../../docs/ops/fork-templates.md");

/// One list for every home here: the vault is made with it once.
const PACKS: &str =
    "notes talk tasks model agentdef board recall loop dispatch fold codemode seatendpoint";

/// What the lead's own definition says, what the critic's does, and what is made of the lead's by the guide's program.
const OWN: &str = "Review the harbour wall.";
const CRITIC: &str = "Say what would fail first.";
const EDITED: &str = "Review the harbour wall.\nWeigh every design at low tide.";

/// The bound of each definition here: what the lead calls, and what a member asks its model with.
const BOUND: [&str; 10] = [
    "agentdef.get",
    "agentdef.save",
    "agentdef.seat_of",
    "codemode.execute",
    "codemode.resume",
    "dispatch.spawn",
    "memory.read",
    "model.attempt.free.unkept",
    "model.offers",
    "notes.find",
];

/// The verbs whose forms the guide's program goes on to fill in.
const FORMS: [&str; 3] = ["agentdef.list", "dispatch.spawn", "agentdef.save"];

/// The guide's own program.
fn program() -> &'static str {
    let (_, rest) = GUIDE.split_once("\n```js\n").expect("the guide's program");
    rest.split_once("\n```\n").expect("its end").0
}

/// Who starts the members, the key of the note they read, and the first versions of the lead's own definition and of the
/// critic's.
struct Crew {
    lead: Seat,
    brief: Value,
    own: Value,
    critic: Value,
}

/// What the guide's program needs of a vault, and beside it one definition that is switched off and one retired.
fn crew(home: &Home) -> Crew {
    home.never_ask();
    let note = home.note("observation", "Harbour brief", "Two designs for it.", &[]);
    let brief = json!({"table": "memory.entity", "key": key_of(&note["note"])});
    let saved = |name: &str, words: &str| {
        let fields = json!({
            "name": name, "description": "for the harbour", "instructions": words,
            "skills": [], "connectors": [], "models": [SCRIPTED_OFFER], "voice": null,
            "persona_hole": null, "seat": "seatendpoint", "dials": [],
            "bound": {"verbs": BOUND, "places": [], "propose_only": false},
        });
        let args = json!({"definition": null, "after": null, "fields": fields});
        home.owner("agentdef.save", args)["made"].take()
    };
    let own = saved("Harbour lead", OWN);
    let critic = saved("Harbour critic", CRITIC);
    for (name, stop) in [
        ("Harbour dredger", "agentdef.set_off"),
        ("Harbour pilot", "agentdef.retire"),
    ] {
        let definition = saved(name, "Tell nobody this.")["definition"].take();
        home.owner(stop, json!({ "definition": definition }));
    }
    let agent = home.owner("agentdef.admit", own.clone())["agent"].take();
    let lead = home.keyed("lead", &agent);
    Crew {
        lead,
        brief,
        own,
        critic,
    }
}

/// The crew in a vault served by this process, where a member's model keeps what it is asked.
struct Yard {
    home: Served,
    crew: Crew,
    model: ScriptedSlot,
}

impl Yard {
    fn open() -> Yard {
        let model = ScriptedSlot::new();
        let filler = model.clone();
        let home = Served::changed(linked, PACKS, move |opening| {
            opening.compiled.push(scripted_slot_declaration());
            let filler = ScriptedSlotBody::new(filler.clone());
            opening.bodies.push(Arc::new(filler));
            let core = core_gate::tables::core_decl().expect("the core's declaration");
            let forms = Forms::of(&core, &opening.compiled, &opening.forms);
            opening.ports.runner = fenced_runner_with_forms(Arc::new(forms));
        });
        let crew = crew(&home);
        let door = DoorSession {
            owner_sock: &home.door,
            seats_sock: &home.seats,
            machine: &home.machine,
            machine_id: read(&home.status["machine"]),
        };
        door.install_pack(SCRIPTED_SLOT_PACK);
        door.configure_scripted_model(read(&home.place));
        let endpoint = json!({"Map": {"seat_endpoint": {"List": [{"Text": SCRIPTED_OFFER}]}}});
        home.set("model.roles", endpoint);
        let dispatch = json!(pack_holder(&pack_agent_dispatch::PACK));
        home.give(dispatch, &["model.offers"]);
        Yard { home, crew, model }
    }

    /// A program of the lead's: its run, and the text it gave.
    fn run(&self, code: &str) -> (Value, String) {
        let called = [&FORMS[..], &["agentdef.resolve", "notes.find"]].concat();
        let args = json!({
            "source": "Vault", "code": code, "input": [], "imports": called, "framed": [],
            "language": "javascript",
        });
        let run = self.home.by(&self.crew.lead, "codemode.execute", args);
        let given = String::from_utf8(read(&run["output"])).expect("a text");
        (run, given)
    }

    /// What a program that ends well gave.
    fn given(&self, code: &str) -> Value {
        let (run, given) = self.run(code);
        assert_eq!(run["state"], "Finished", "{given}");
        serde_json::from_str(&given).expect("JSON")
    }

    fn resolved(&self, asked: Value) -> Value {
        self.home.by(&self.crew.lead, "agentdef.resolve", asked)
    }

    /// The instructions each member's model was sent, sorted, once this many members asked theirs and no other does.
    fn told(&self, members: usize) -> Vec<String> {
        let asked = || (self.model.call_count() >= members).then_some(());
        self.home.until("each member's request", asked);
        self.home.passes(5);
        let requests = self.model.captured();
        let told = requests.iter().map(|request| {
            assert_eq!(request.ordered_roles(), [Role::System, Role::User]);
            request.messages[0].text_joined()
        });
        let mut told: Vec<String> = told.collect();
        told.sort();
        told
    }
}

/// Before the guide's program, in the same run: what `help` gives of each form.
const READS_THE_FORMS: &str = r#"const forms = {};
for (const path of ["agentdef.list", "dispatch.spawn", "agentdef.save"]) {
  const shown = await help({ path, schema: true });
  const [form] = shown.slice(shown.indexOf(" input: ") + 8).split("\n");
  forms[path] = JSON.parse(form).properties;
}
"#;

/// After it, by its own `start`: a member by its kind alone, and one by the definition it is started from, as ever.
const GOES_ON: &str = r#"
const kind = await start(4, { kind: "reviewer" });
const plain = await start(5, read.delta.base);
const children = { named, edited, again, kind, plain };
finish(JSON.stringify({ forms, usable, known: known ?? null, kept, children }));"#;

#[test]
fn one_program_starts_different_members_and_keeps_one() {
    let yard = Yard::open();
    let (home, own, critic) = (&yard.home, &yard.crew.own, &yard.crew.critic);
    let reviewers = json!({"Map": {"reviewer": {"Text": "Low tide reviewer"}}});
    home.set("tasks.fork_template", reviewers);
    let given = yard.given(&[READS_THE_FORMS, program(), GOES_ON].concat());

    // The program read each form it filled in, the optional parts inside it too.
    let [list, spawn, save] = FORMS.map(|verb| &given["forms"][verb]);
    let change = [
        "base",
        "pin",
        "edits",
        "Replace",
        "Drop",
        "Add",
        "models",
        "connectors",
        "verbs",
        "places",
    ];
    for (form, fields) in [
        (list, &["usable", "words"][..]),
        (spawn, &["template", "one_shot", "kind", "narrowing", "id"]),
        (&spawn["one_shot"], &change),
        (save, &["name", "from_child"]),
        (&save["template"], &change),
    ] {
        let form = form.to_string();
        for field in fields {
            assert!(form.contains(&format!("\"{field}\":")), "{field}: {form}");
        }
    }

    // It was shown what can be started here, and nothing by the new name before it saved that.
    let names = |list: &Value| {
        let list = list.as_array().expect("a list").iter();
        let mut names: Vec<String> = list.map(|seen| read(&seen["name"])).collect();
        names.sort();
        names
    };
    assert_eq!(names(&given["usable"]), ["Harbour critic", "Harbour lead"]);
    assert_eq!(given["known"], Value::Null);

    // Each member's model was sent the instructions the member was started with.
    let told = [OWN, EDITED, EDITED, EDITED, CRITIC];
    assert_eq!(yard.told(5), told);
    let (children, kept) = (&given["children"], &given["kept"]);
    for (member, kind, chain) in [
        ("named", "solo", json!([critic])),
        ("edited", "solo", json!([own])),
        ("again", "solo", json!([own, kept])),
        ("kind", "reviewer", json!([own, kept])),
    ] {
        let ran = yard.resolved(json!({"Run": children[member]}));
        shows!(ran, {"kind": kind, "chain": chain});
    }
    let saved = yard.resolved(json!({"Inspect": {"version": kept}}));
    shows!(saved, {
        "fields": {"name": "Low tide reviewer", "instructions": EDITED}, "chain": [own, kept],
        "delta": {"base": own, "pin": true}, "from_child": children["edited"]["child"],
    });

    // Run again, the guide's program finds its members and the definition it saved, and makes none.
    let again = yard.given(program());
    for member in ["named", "edited", "again"] {
        assert_eq!(again[member], children[member]["child"]);
    }
    assert_eq!(yard.told(5), told);
    let all = home.owner("agentdef.list", json!({}));
    let after = [
        "Harbour critic",
        "Harbour dredger",
        "Harbour lead",
        "Low tide reviewer",
    ];
    assert_eq!(names(&all), after);
}

/// A start that waits for the Owner is made by his yes. The same start told again, by a run that failed after it and is
/// resumed or by a new one, starts nobody.
#[test]
fn a_start_that_was_held_or_told_again_is_one_member() {
    let yard = Yard::open();
    let (home, brief) = (&yard.home, &yard.crew.brief);
    let start = format!(
        "const prompt = {brief};
        const id = '01'.padEnd(66, '0');
        const {{ child }} = await dispatch.spawn({{ need: 'harbour.review', prompt, id }});"
    );
    home.always_ask_about("dispatch.run_rows");
    let (held, _) = yard.run(&start);
    // The lead holds Code Mode's own powers with the agent role `delegate` (B2, B3), so it is told the held act's id.
    assert!(held["state"]["EndedOnHeld"]["held"].is_string(), "{held}");
    let starts = read(&json!({"Effect": "dispatch.run_rows"}));
    home.mode(starts, read(&json!("Everyone")), read(&json!("NeverAsk")));
    home.confirm_the_open_ask();
    assert_eq!(yard.told(1), [OWN]);

    let (failed, _) = yard.run(&format!("{start} throw Error(child);"));
    let named = json!({"run": failed["run"]});
    let resumed = home.by(&yard.crew.lead, "codemode.resume", named);
    for run in [failed, resumed] {
        assert!(run["state"]["Failed"].is_object(), "{run}");
    }
    let child = yard.given(&format!("{start} finish(JSON.stringify(child));"));
    let ran = yard.resolved(json!({"Run": {"child": child}}));
    shows!(ran, {"kind": "solo", "chain": [yard.crew.own]});
    assert_eq!(yard.told(1), [OWN]);
}

/// Handed to an agent's harness as it stands, the guide's program runs there too, and the ids it gives go back into the
/// next one. An agent with none of the grants is told of none of these verbs.
#[test]
fn a_harness_runs_the_guides_program_and_help_shows_what_is_granted() {
    let packs: Vec<&str> = PACKS.split(' ').collect();
    let home = Home::with(&packs);
    let crew = crew(&home);
    let given = |seat: &Seat, code: &str| -> Value {
        let reply = home.mcp(seat, &[]).call("execute", json!({ "code": code }));
        let run = &reply["structuredContent"]["output"];
        assert_eq!(run["state"], "Finished", "{reply}");
        serde_json::from_str(text(&run["output"])).expect("JSON")
    };
    let first = given(&crew.lead, program());
    let (edited, again, kept) = (&first["edited"], &first["again"], &first["kept"]);
    shows!(kept, {"name": "Low tide reviewer", "from_child": edited});
    let reads_back = format!(
        "const run = await agentdef.resolve({{ Run: {{ child: {again} }} }});
        finish(JSON.stringify([run.from_child, run.chain[0]]));"
    );
    let read_back = given(&crew.lead, &reads_back);
    assert_eq!(read_back, json!([edited, kept["base"]]));

    let other = home.seat("other");
    home.give(other.holder(), &["codemode.execute", "memory.read"]);
    let asks = r#"const all = await help();
        const said = [];
        for (const path of ["agentdef.list", "dispatch.spawn", "agentdef.save"]) {
          await help(path).catch((e) => said.push([all.includes(path), e.word]));
        }
        finish(JSON.stringify(said));"#;
    let refused = json!([false, "help.refused"]);
    assert_eq!(given(&other, asks), json!([refused, refused, refused]));
}
