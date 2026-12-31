//! What `help` by path says of Setting's two writes (row claim-keys-in-setting-help): the keys that
//! are about claims, how one is read, edited and proposed, and an example that is one whole call.
//!
//! The MCP server runs in this process and asks a stand-in on a local socket, which lists the
//! core's verbs by their own declarations, as the Gate does. The example is cut out of the text
//! that `help` gave, goes through the door's own encoder and is read back as the typed form. One
//! check opens an isolated vault with no pack, to show that a key named in `help` is not in force
//! for that.

use core_gate::core_body::part_a::setting::{
    CLEAR, LIST, MOVE_MARK, MarkMove, Nothing, READ, READ_AT_ROW, RowSlot, RowSlotValue, SET,
    SET_AT_ROW, Slot, SlotValue, ValueInForce,
};
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::Name;
use core_pack_api::decls::setting::{SettingPlace, Value as Setting};
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::store::RowKey;
use host_mcp::Server;
use host_node::forms::Forms;
use host_node::shape;
use proofs_host::{Build, Vault, refused};
use serde_json::{Value, json};
use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::UnixListener;
use tempfile::TempDir;

const VAULT_KEYS: [&str; 2] = ["memory.source_levels", "memory.claim_admission"];
const ROW_KEYS: [&str; 6] = [
    "tools.source.level",
    "calendar.source.level",
    "mail.source.level",
    "linear.source.level",
    "rented.gce.source.level",
    "import.source.level",
];

fn id(name: &str) -> Id {
    let purpose = Purpose::new("test.claim_keys_in_setting_help");
    Id::of(purpose, &[name.as_bytes()])
}

/// The core's verbs and forms, and no pack's.
fn forms() -> Forms {
    Forms::of(&core_gate::tables::core_decl().unwrap(), &[], &[])
}

/// The input form of one of the core's verbs, as it is declared.
fn input_of(verb: &Name) -> Name {
    let mut declared = core_gate::tables::core_decl().unwrap().verbs.into_iter();
    declared.find(|v| &v.name == verb).unwrap().input
}

/// The verbs in force as the Gate lists them to a seat that may run programs and holds `granted`.
fn listing(granted: &[Name]) -> Value {
    let core = core_gate::tables::core_decl().unwrap().verbs;
    let verbs = core.into_iter().chain(pack_code_mode::declaration().verbs);
    let listed = verbs.map(|verb| {
        let given = granted.contains(&verb.name) || verb.name == pack_code_mode::verbs::EXECUTE;
        json!({
            "name": verb.name, "owner": verb.name.first_segment(), "power": verb.power,
            "writes": verb.is_write(), "input": verb.input, "output": verb.output, "granted": given,
        })
    });
    listed.collect()
}

/// The MCP server of one seat, in this process, before a stand-in of the door.
struct Seat {
    server: Server,
    _door: TempDir,
}

impl Seat {
    fn holding(granted: &[Name]) -> Seat {
        let dir = tempfile::tempdir().unwrap();
        let door = dir.path().join("door");
        let listener = UnixListener::bind(&door).unwrap();
        let listing = listing(granted);
        std::thread::spawn(move || {
            for stream in listener.incoming().map_while(Result::ok) {
                let mut line = String::new();
                if BufReader::new(&stream).read_line(&mut line).is_err() {
                    continue;
                }
                let asked: Value = serde_json::from_str(&line).unwrap_or_default();
                let listed = asked["params"]["verb"] == "pack.list_verbs";
                let output = if listed { &listing } else { &Value::Null };
                let done = json!({"answer": "done", "output": output});
                let answer = json!({"jsonrpc": "2.0", "id": 1, "result": done});
                let _ = writeln!(&stream, "{answer}");
            }
        });
        let server = Server {
            door,
            key: None,
            folder: None,
            place: None,
            forms: Forms::walked(&[]),
        };
        Seat { server, _door: dir }
    }

    /// What `help` says of `path`, the same in both revisions of the protocol: whether it failed,
    /// and its text.
    fn help(&self, path: &str) -> (bool, String) {
        self.asked(path, json!({"path": path}))
    }

    /// The same of a call with other fields beside the path.
    fn asked(&self, path: &str, fields: Value) -> (bool, String) {
        let legacy = json!({"name": "help", "arguments": fields});
        let mut current = legacy.clone();
        current["_meta"] = json!({
            "io.modelcontextprotocol/protocolVersion": "2026-07-28",
            "io.modelcontextprotocol/clientCapabilities": {},
        });
        let [legacy, current] = [legacy, current].map(|params| {
            let line = json!({"jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": params});
            let answer = self.server.answer(&line.to_string()).unwrap();
            let answer: Value = serde_json::from_str(&answer).unwrap();
            let result = &answer["result"];
            let text = result["content"][0]["text"].as_str();
            let text = text.unwrap_or_else(|| panic!("{answer}")).to_owned();
            (result["isError"] == true, text)
        });
        assert_eq!(legacy, current, "both revisions say the same of {path}");
        current
    }

    /// The input schema of `verb` as `help` prints it when asked to: the rest of its line after ` input: `.
    fn shown(&self, verb: &Name) -> Value {
        let (failed, text) = self.asked(verb.as_str(), json!({"path": verb, "schema": true}));
        assert!(!failed, "{text}");
        let (_, after) = text.split_once(" input: ").unwrap();
        serde_json::from_str(after.lines().next().unwrap()).unwrap()
    }
}

/// The example about a tool among those of `schema`.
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
    let seat = Seat::holding(&[SET, SET_AT_ROW]);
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

    let set: RowSlotValue = typed(&SET_AT_ROW, tool_example(&at_row));
    let tool = Name::new("tools.tool");
    assert_eq!(set.at.key, Name::new("tools.source.level"));
    assert_eq!((&set.at.kind, &set.at.row.table), (&tool, &tool));
    assert!(!set.at.row.key.is_empty());
    assert_eq!(set.at.person, None);
    assert_eq!(set.value, Setting::Name(Name::new("trusted")));
}

/// The reads that the words name take what the words say: the key alone, and the example's `at`
/// alone. A table that was read goes back whole.
#[test]
fn the_reads_take_what_the_words_give_them_and_a_table_goes_back_whole() {
    let table = json!({"Map": {"a source": {"Name": "trusted"}, "another": {"Bool": false}}});
    for key in VAULT_KEYS {
        let read: Name = typed(&READ, json!(key));
        assert_eq!(read.as_str(), key);
        let args = json!({"key": key, "place": "Vault", "value": table});
        let set: SlotValue = typed(&SET, args);
        assert_eq!((set.key.as_str(), set.place), (key, SettingPlace::Vault));
        assert_eq!(json!(set.value), table);
    }
    let example = tool_example(&Seat::holding(&[SET_AT_ROW]).shown(&SET_AT_ROW));
    let read: RowSlot = typed(&READ_AT_ROW, example["at"].clone());
    let set: RowSlotValue = typed(&SET_AT_ROW, example);
    assert_eq!(read, set.at);
}

#[test]
fn a_seat_without_the_grant_is_told_none_of_it_and_a_key_named_gives_no_verb() {
    let reader = Seat::holding(&[READ, LIST]);
    let (_, unknown) = reader.help("no.such");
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
    let writer = Seat::holding(&[SET, SET_AT_ROW]);
    for branch in ["tools", "calendar", "mail", "linear", "rented", "import"] {
        let (failed, text) = writer.help(branch);
        assert!(failed, "{branch}: {text}");
    }
}

/// Without the words, the schema is what the form's type gives, so it turns away what the type does
/// and nothing else; the other forms of Setting say what they did. The full list of tools carries
/// the words too, as JSON Schema.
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

    let listing = listing(&[SET, SET_AT_ROW]);
    let tools = host_mcp::tools_of(listing.as_array().unwrap(), &forms);
    for name in ["setting_set", "setting_set_at_row"] {
        assert_eq!(Server::tool_schema_fault(&tools[name]), None);
    }
    let args = &tools["setting_set_at_row"]["inputSchema"]["properties"]["args"];
    assert_eq!(tool_example(args), tool_example(&schema(SET_AT_ROW)));
}

/// Any other key is written as before: at every kind of value, for one person, and at a row whose
/// key holds every byte.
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

/// In a vault with no pack installed, `setting.list`, to which the words send the caller, holds no
/// pack's source key, and the Gate refuses the example as it does any key that is not declared.
#[test]
fn a_key_of_a_pack_that_is_not_installed_is_named_and_not_in_force() {
    let mut vault = Vault::open(Build::default());
    let home = Place::whole_world(id("home"));
    let in_force: Vec<ValueInForce> = vault.owner(LIST, &Nothing, home);
    assert!(!in_force.is_empty());
    for key in ROW_KEYS {
        assert!(in_force.iter().all(|v| v.key.as_str() != key), "{key}");
    }
    let example = tool_example(&Seat::holding(&[SET_AT_ROW]).shown(&SET_AT_ROW));
    let set: RowSlotValue = typed(&SET_AT_ROW, example);
    let refusal = refused(vault.owner_answer(SET_AT_ROW, &set, home));
    assert_eq!(refusal.word.as_str(), "setting.unknown_key");
}
