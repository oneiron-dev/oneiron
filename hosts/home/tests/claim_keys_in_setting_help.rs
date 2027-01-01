//! The MCP server must describe the same Setting calls the enrolled seat can make.
use core_gate::core_body::part_a::setting::{
    CLEAR, LIST, MOVE_MARK, MarkMove, Nothing, READ, READ_AT_ROW, RowSlot, RowSlotValue, SET,
    SET_AT_ROW, Slot, SlotValue, ValueInForce,
};
use core_pack_api::base::register::Name;
use core_pack_api::decls::setting::{SettingPlace, Value as Setting};
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::store::RowKey;
use host_mcp::Server;
use host_node::forms::Forms;
use host_node::shape;
use proofs_host::program::{Home, text};
use proofs_host::seats::id;
use proofs_host::{Build, Vault, refused};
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

fn forms() -> Forms {
    Forms::of(&core_gate::tables::core_decl().unwrap(), &[], &[])
}

fn input_of(verb: &Name) -> Name {
    let mut declared = core_gate::tables::core_decl().unwrap().verbs.into_iter();
    declared.find(|v| &v.name == verb).unwrap().input
}

struct Help(Server);

impl Help {
    fn with(home: &Home, label: &str, power: &str) -> Self {
        let seat = home.seat(label);
        home.give(seat.holder(), &["codemode.execute", power]);
        Self(Server {
            door: home.seats.clone(),
            key: Some(seat.key()),
            folder: Some(seat.folder),
            place: Some(home.place.to_string()),
            forms: Forms::walked(&[]),
        })
    }

    fn help(&self, path: &str) -> (bool, String) {
        self.asked(path, json!({"path": path}))
    }

    fn asked(&self, path: &str, fields: Value) -> (bool, String) {
        let legacy = json!({"name": "help", "arguments": fields});
        let mut current = legacy.clone();
        current["_meta"] = json!({
            "io.modelcontextprotocol/protocolVersion": "2026-07-28",
            "io.modelcontextprotocol/clientCapabilities": {},
        });
        let [legacy, current] = [legacy, current].map(|params| {
            let line = json!({"jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": params});
            let answer = self.0.answer(&line.to_string()).unwrap();
            let answer: Value = serde_json::from_str(&answer).unwrap();
            let result = &answer["result"];
            (
                result["isError"] == true,
                text(&result["content"][0]["text"]).to_owned(),
            )
        });
        assert_eq!(legacy, current, "both revisions say the same of {path}");
        current
    }

    fn shown(&self, verb: &Name) -> Value {
        let (failed, text) = self.asked(verb.as_str(), json!({"path": verb, "schema": true}));
        assert!(!failed, "{text}");
        let (_, after) = text.split_once(" input: ").unwrap();
        serde_json::from_str(after.lines().next().unwrap()).unwrap()
    }
}

fn tool_example(schema: &Value) -> Value {
    let examples = schema["examples"].as_array().unwrap();
    let about_a_tool = |example: &&Value| example["at"]["kind"] == "tools.tool";
    examples.iter().find(about_a_tool).unwrap().clone()
}

/// `args` as the bytes the door hands the Gate, read back as the typed form.
fn typed<T: serde::Serialize + serde::de::DeserializeOwned>(verb: &Name, args: Value) -> T {
    let forms = forms();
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
    let seat = Help::with(&home, "writer", SET.as_str());
    let forms = forms();
    let shown = |verb: Name, keys: &[&str], more: &[&str]| {
        let schema = seat.shown(&verb);
        let whole = forms.schema(&input_of(&verb));
        assert_eq!(whole.as_ref(), Some(&schema), "shown whole");
        let says = schema["description"].as_str().unwrap();
        for word in keys.iter().chain(more) {
            assert!(says.contains(word), "{verb} says {word}: {says}");
        }
        schema
    };
    let more = ["setting.read,", "table", "propose", "setting.list"];
    shown(SET, &VAULT_KEYS, &more);
    let more = [
        "setting.read_at_row,",
        "illustrative",
        "propose",
        "setting.list",
    ];
    let at_row = shown(SET_AT_ROW, &ROW_KEYS, &more);

    let example = tool_example(&at_row);
    let read: RowSlot = typed(&READ_AT_ROW, example["at"].clone());
    let set: RowSlotValue = typed(&SET_AT_ROW, example);
    assert_eq!(read, set.at);
    let tool = Name::new("tools.tool");
    assert_eq!(set.at.key, Name::new("tools.source.level"));
    assert_eq!((&set.at.kind, &set.at.row.table), (&tool, &tool));
    assert!(!set.at.row.key.is_empty());
    assert_eq!(set.at.person, None);
    assert_eq!(set.value, Setting::Name(Name::new("trusted")));

    let table = json!({"Map": {"a source": {"Name": "trusted"}, "another": {"Bool": false}}});
    for key in VAULT_KEYS {
        let read: Name = typed(&READ, json!(key));
        assert_eq!(read.as_str(), key);
        let args = json!({"key": key, "place": "Vault", "value": table});
        let set: SlotValue = typed(&SET, args);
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

    let listing = home.owner("pack.list_verbs", Value::Null);
    let tools = host_mcp::tools_of(listing.as_array().unwrap(), &forms);
    for name in ["setting_set", "setting_set_at_row"] {
        assert_eq!(Server::tool_schema_fault(&tools[name]), None);
    }
    let args = &tools["setting_set_at_row"]["inputSchema"]["properties"]["args"];
    assert_eq!(tool_example(args), tool_example(&at_row));
}

#[test]
fn a_seat_without_the_grant_is_told_none_of_it_and_a_key_named_gives_no_verb() {
    let home = Home::with(&["codemode"]);
    let reader = Help::with(&home, "reader", "memory.read");
    let (failed, unknown) = reader.help("no.such");
    assert!(failed, "{unknown}");
    for verb in [SET, SET_AT_ROW] {
        let (failed, why) = reader.help(verb.as_str());
        assert!(failed, "{why}");
        assert_eq!(why.replace(verb.as_str(), "no.such"), unknown);
    }
    for path in ["", "setting", "setting.read", "setting.list"] {
        let (failed, text) = reader.help(path);
        assert!(!failed, "{text}");
        for key in VAULT_KEYS.iter().chain(&ROW_KEYS) {
            assert!(!text.contains(key), "{path:?} says {key}: {text}");
        }
    }
    let writer = Help::with(&home, "writer", SET.as_str());
    for branch in ["tools", "calendar", "mail", "linear", "rented", "import"] {
        let (failed, text) = writer.help(branch);
        assert!(failed, "{branch}: {text}");
    }
}

#[test]
fn the_words_restrict_nothing_and_stand_in_the_two_writes_alone() {
    let forms = forms();
    let schema = |verb: Name| forms.schema(&input_of(&verb)).unwrap();
    for (verb, own) in [
        (SET, shape::schema::<SlotValue>()),
        (SET_AT_ROW, shape::schema::<RowSlotValue>()),
    ] {
        let mut said = schema(verb.clone());
        assert_ne!(said, own);
        let fields = said.as_object_mut().unwrap();
        fields.remove("description");
        fields.remove("examples");
        assert_eq!(said, own, "{verb}");
    }
    for (verb, own) in [
        (READ, shape::schema::<Name>()),
        (LIST, shape::schema::<Nothing>()),
        (CLEAR, shape::schema::<Slot>()),
        (READ_AT_ROW, shape::schema::<RowSlot>()),
        (MOVE_MARK, shape::schema::<MarkMove>()),
    ] {
        assert_eq!(schema(verb.clone()), own, "{verb}");
    }
}

#[test]
fn every_other_key_value_and_row_is_written_as_before() {
    let person = id("a person");
    let row = RowKey::new(
        Name::new("memory.entity"),
        (0..=u8::MAX).collect::<Vec<_>>(),
    );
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
        assert_eq!(typed::<SlotValue>(&SET, json!(slot)), slot);
        let at = RowSlot {
            key: Name::new("some.other_key"),
            kind: Name::new("some.kind"),
            row: row.clone(),
            person: Some(person),
        };
        let slot = RowSlotValue { at, value };
        assert_eq!(typed::<RowSlotValue>(&SET_AT_ROW, json!(slot)), slot);
    }
}
