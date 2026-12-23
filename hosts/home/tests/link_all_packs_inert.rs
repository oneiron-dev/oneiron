//! The program links every pack of the repository, each inert: a vault that installed none of them answers their
//! verbs as unknown and holds no row of theirs, and the door can read every form they name before they are installed.
use core_gate::tables::{build_tables, core_decl};
use core_pack_api::Declaration;
use core_pack_api::base::hex;
use core_pack_api::base::register::Name;
use core_pack_api::rows::store::{Row, RowKey, View};
use proofs_host::program::{Home, text, word};
use serde_json::{Value, json};
use std::collections::BTreeSet;

/// One of each way a pack is linked: with its forms, by its declaration alone, a further pack of its crate, a wire.
const INSTALLED: [&str; 4] = ["documents", "care", "rented.runpod", "wire_gemini"];

fn linked(home: &Home) -> Vec<Declaration> {
    let linked = home.ask("linked", json!({}))["result"]["packs"].take();
    let packs = linked.as_array().unwrap().iter();
    packs
        .map(|pack| {
            Declaration::decode(&hex::decode_vec_any_case(text(&pack["declaration_raw"])).unwrap())
                .unwrap()
        })
        .collect()
}

/// The rows of a vault that installed no pack.
struct NoRows;

impl View for NoRows {
    fn get(&self, _: &RowKey) -> Option<Row> {
        None
    }

    fn scan(&self, _: &Name, _: &[u8]) -> Vec<(Vec<u8>, Row)> {
        Vec::new()
    }

    fn seq(&self) -> u64 {
        0
    }
}

/// Letters that two packs ask for, or that the core has, are refused to nobody: one pack's things would be cited as
/// ordinary ones and no vault would say why. So it is told here: each pack has the letters it asks for.
#[test]
fn no_two_shipped_packs_ask_for_the_same_letters() {
    let packs = host_home::linked::linked().compiled;
    let tables = build_tables(&core_decl().unwrap(), &packs, &NoRows).unwrap();
    let asked: Vec<_> = packs.iter().flat_map(|pack| &pack.cited).collect();
    assert!(!asked.is_empty());
    for (kind, citation) in asked {
        assert_eq!(tables.cited.get(kind), Some(citation), "{kind}");
    }
}

#[test]
fn a_vault_that_installed_none_of_them_holds_no_row_of_theirs_and_answers_as_usual() {
    let mut home = Home::with(&["notes"]);
    let packs = linked(&home);
    let names: BTreeSet<&str> = packs.iter().map(|pack| pack.name.as_str()).collect();
    assert!(
        names.len() == packs.len() && INSTALLED.iter().all(|name| names.contains(name)),
        "each once"
    );
    let unknown = |home: &Home, pack: &Declaration| {
        let Some(verb) = pack.verbs.first() else {
            return;
        };
        let call = json!({"verb": verb.name, "args": null, "place": home.place});
        assert_eq!(
            word(&home.ask("call", call)),
            "gate.no_such_verb",
            "{}",
            pack.name
        );
    };
    let others = || packs.iter().filter(|pack| pack.name.as_str() != "notes");
    others().for_each(|pack| unknown(&home, pack));

    // Of a pack that hands its forms to the program, the door reads each one its verbs take or give.
    let reads = |form: &str| {
        !home.ask("form_schema", json!({ "form": form }))["result"]["schema"].is_null()
    };
    let mut whole = vec![];
    for pack in &packs {
        let own = format!("{}.form.", pack.name);
        let forms: BTreeSet<&str> = pack
            .verbs
            .iter()
            .flat_map(|verb| [verb.input.as_str(), verb.output.as_str()])
            .collect();
        let (read, unread): (Vec<&str>, Vec<&str>) = forms
            .into_iter()
            .filter(|form| form.starts_with(&own))
            .partition(|form| reads(form));
        assert!(
            read.is_empty() || unread.is_empty(),
            "{}: {unread:?}",
            pack.name
        );
        if !read.is_empty() {
            whole.push(pack.name.as_str());
        }
    }
    for pack in [
        "codemode", "gpu", "keepsake", "model", "notes", "plan", "talk", "tasks", "views", "web",
    ] {
        assert!(whole.contains(&pack), "{pack} is not among {whole:?}");
    }

    INSTALLED.iter().for_each(|pack| home.install(pack));
    let active = home.owner("pack.list_catalogue", Value::Null)["packs"].take();
    let active: Vec<&str> = active
        .as_array()
        .unwrap()
        .iter()
        .filter(|pack| pack["state"] == "Active")
        .map(|pack| text(&pack["name"]))
        .collect();
    assert!(
        INSTALLED.iter().all(|pack| active.contains(pack)),
        "{active:?}"
    );
    let still = || others().filter(|pack| !active.contains(&pack.name.as_str()));
    still().for_each(|pack| unknown(&home, pack));
    home.stop();
    let rows = home.machine.stored_rows();
    for pack in still() {
        let own = format!("{}.", pack.name);
        assert!(
            !rows
                .iter()
                .any(|(key, _)| key.table.as_str().starts_with(&own)),
            "{own}"
        );
    }
}
