//! The MCP server must describe the same Setting calls the enrolled seat can make.
use core_gate::core_body::part_a::setting::{
    CLEAR, LIST, MOVE_MARK, MarkMove, Nothing, READ, READ_AT_ROW, RowSlot, RowSlotValue, SET,
    SET_AT_ROW, Slot, SlotValue, ValueInForce,
};
use core_pack_api::base::register::Name;
use core_pack_api::decls::setting::{SettingPlace, Value as Setting};
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::store::RowKey;
use host_node::{forms::Forms, shape};
use proofs_host::kit::list;
use proofs_host::mcp::{Mcp, revision};
use proofs_host::program::{Home, Seat, text};
use proofs_host::seats::id;
use proofs_host::{Build, Vault, refused};
use serde::{Serialize, de::DeserializeOwned};
use serde_json::{Value, json};

const VAULT_KEYS: [&str; 2] = ["memory.source_levels", "memory.claim_admission"];
const ROW_KEYS: [&str; 6] = [
    "tools.source.level",
    "calendar.source.level",
    "mail.source.level",
    "linear.source.level",
    "rented.gce.source.level",
    "import.source.level",
];

fn reader(home: &Home) -> (Seat, Mcp) {
    let seat = home.seat("reader");
    home.give(seat.holder(), &["memory.read", "codemode.execute"]);
    let mcp = home.mcp(&seat, &[]);
    (seat, mcp)
}

fn help(mcp: &mut Mcp, args: Value) -> Result<String, String> {
    let [legacy, current] = [Value::Null, revision(json!({}))].map(|meta| {
        mcp.meta = meta;
        let reply = mcp.call("help", args.clone());
        let words = text(&reply["content"][0]["text"]).to_owned();
        if reply["isError"] == true {
            assert_eq!(reply["structuredContent"]["error"]["word"], "help.refused");
            Err(words)
        } else {
            Ok(words)
        }
    });
    assert_eq!(legacy, current, "{args}");
    current
}

fn tool_example(schema: &Value) -> &Value {
    list(&schema["examples"])
        .iter()
        .find(|e| e["at"]["kind"] == "tools.tool")
        .unwrap()
}

fn typed<T: Serialize + DeserializeOwned>(forms: &Forms, verb: &Name, args: Value) -> T {
    let door = forms.args(verb, &args.to_string(), None).unwrap().unwrap();
    let bytes = forms.rpc_request_bytes(verb, args).unwrap().unwrap();
    assert_eq!(door, bytes, "the two encoders of the host agree on {verb}");
    let read: T = postcard::from_bytes(&bytes).unwrap();
    let again = postcard::to_allocvec(&read).unwrap();
    assert_eq!(again, bytes, "one {verb} and nothing after it");
    read
}

#[test]
fn help_by_path_names_every_claim_key_and_its_example_is_one_whole_call() {
    let home = Home::with(&["codemode"]);
    let (seat, mut mcp) = reader(&home);
    home.give(seat.holder(), &[SET.as_str()]);
    let core = core_gate::tables::core_decl().unwrap();
    let forms = Forms::of(&core, &[], &[]);
    let schema = |verb: &Name| {
        let declared = core.verbs.iter().find(|v| &v.name == verb).unwrap();
        forms.schema(&declared.input).unwrap()
    };
    let mut check_write = |verb: Name, keys: &[&str], hints: [&str; 2], own: Value| {
        let reply = help(&mut mcp, json!({"path": verb, "schema": true})).unwrap();
        let (_, after) = reply.split_once(" input: ").unwrap();
        let shown: Value = serde_json::from_str(after.lines().next().unwrap()).unwrap();
        assert_eq!(shown, schema(&verb), "{verb}");
        assert_ne!(shown, own);
        let says = text(&shown["description"]);
        let hints = hints.into_iter().chain(["propose", "setting.list"]);
        for word in keys.iter().copied().chain(hints) {
            assert!(says.contains(word), "{verb} says {word}: {says}");
        }
        let mut fields = shown.clone();
        let object = fields.as_object_mut().unwrap();
        object.remove("description");
        object.remove("examples");
        assert_eq!(fields, own, "{verb}");
        shown
    };
    let vault_shape = shape::schema::<SlotValue>();
    check_write(SET, &VAULT_KEYS, ["setting.read,", "table"], vault_shape);
    let row_hints = ["setting.read_at_row,", "illustrative"];
    let row_shape = shape::schema::<RowSlotValue>();
    let at_row = check_write(SET_AT_ROW, &ROW_KEYS, row_hints, row_shape);

    for (verb, own) in [
        (READ, shape::schema::<Name>()),
        (LIST, shape::schema::<Nothing>()),
        (CLEAR, shape::schema::<Slot>()),
        (READ_AT_ROW, shape::schema::<RowSlot>()),
        (MOVE_MARK, shape::schema::<MarkMove>()),
    ] {
        assert_eq!(schema(&verb), own, "{verb}");
    }

    let example = tool_example(&at_row);
    let read: RowSlot = typed(&forms, &READ_AT_ROW, example["at"].clone());
    let set: RowSlotValue = typed(&forms, &SET_AT_ROW, example.clone());
    assert_eq!(read, set.at);
    let tool = Name::new("tools.tool");
    assert_eq!(set.at.key, Name::new("tools.source.level"));
    assert_eq!((&set.at.kind, &set.at.row.table), (&tool, &tool));
    assert!(!set.at.row.key.is_empty());
    assert_eq!(set.at.person, None);
    assert_eq!(set.value, Setting::Name(Name::new("trusted")));

    let table = json!({"Map": {"a source": {"Name": "trusted"}, "another": {"Bool": false}}});
    for key in VAULT_KEYS {
        let read: Name = typed(&forms, &READ, json!(key));
        assert_eq!(read.as_str(), key);
        let args = json!({"key": key, "place": "Vault", "value": table});
        let set: SlotValue = typed(&forms, &SET, args);
        assert_eq!((set.key.as_str(), set.place), (key, SettingPlace::Vault));
        assert_eq!(json!(set.value), table);
    }

    let mut vault = Vault::open(Build::default());
    let bare = Place::whole_world(id("home"));
    let in_force: Vec<ValueInForce> = vault.owner(LIST, &Nothing, bare);
    assert!(!in_force.is_empty());
    for key in ROW_KEYS {
        assert!(in_force.iter().all(|v| v.key.as_str() != key), "{key}");
    }
    let refusal = refused(vault.owner_answer(SET_AT_ROW, &set, bare));
    assert_eq!(refusal.word.as_str(), "setting.unknown_key");

    let listing = home.by(&seat, "pack.list_verbs", Value::Null);
    let tools = host_mcp::tools_of(list(&listing), &forms);
    for name in ["setting_set", "setting_set_at_row"] {
        assert_eq!(host_mcp::Server::tool_schema_fault(&tools[name]), None);
    }
    let args = &tools["setting_set_at_row"]["inputSchema"]["properties"]["args"];
    assert_eq!(tool_example(args), example);
}

#[test]
fn a_seat_without_the_grant_is_told_none_of_it_and_a_key_named_gives_no_verb() {
    let home = Home::with(&["codemode"]);
    let (seat, mut mcp) = reader(&home);
    let mut ask = |path: &str| help(&mut mcp, json!({"path": path}));
    let unknown = ask("no.such").unwrap_err();
    for verb in [SET, SET_AT_ROW] {
        let why = ask(verb.as_str()).unwrap_err();
        assert_eq!(why.replace(verb.as_str(), "no.such"), unknown);
    }
    for path in ["", "setting", "setting.read", "setting.list"] {
        let text = ask(path).unwrap();
        for key in VAULT_KEYS.iter().chain(&ROW_KEYS) {
            assert!(!text.contains(key), "{path:?} says {key}: {text}");
        }
    }
    home.give(seat.holder(), &[SET.as_str()]);
    ask(SET_AT_ROW.as_str()).unwrap();
    for branch in ["tools", "calendar", "mail", "linear", "rented", "import"] {
        ask(branch).unwrap_err();
    }
}

#[test]
fn every_other_key_value_and_row_is_written_as_before() {
    let forms = Forms::of(&core_gate::tables::core_decl().unwrap(), &[], &[]);
    let person = id("a person");
    let row = RowKey::new(Name::new("memory.entity"), Vec::from_iter(0..=u8::MAX));
    for value in [
        Setting::Bool(true),
        Setting::Int(i64::MIN),
        Setting::Text("memory.source_levels".into()),
        Setting::Name(Name::new("trusted")),
        Setting::List(vec![Setting::Int(1), Setting::Absent]),
        Setting::Map([("tools.source.level".into(), Setting::Bool(false))].into()),
        Setting::Absent,
    ] {
        let slot = SlotValue {
            key: Name::new("some.other_key"),
            place: SettingPlace::Person(person),
            value: value.clone(),
        };
        assert_eq!(typed::<SlotValue>(&forms, &SET, json!(slot)), slot);
        let at = RowSlot {
            key: Name::new("some.other_key"),
            kind: Name::new("some.kind"),
            row: row.clone(),
            person: Some(person),
        };
        let slot = RowSlotValue { at, value };
        let decoded: RowSlotValue = typed(&forms, &SET_AT_ROW, json!(slot));
        assert_eq!(decoded, slot);
    }
}
