//! The Setting `store.compression` through the real Gate: a key of the machine, on by default, that
//! the Gate hands to its Store before the first record of an open and after each change. What the
//! Store does with it is proved in `core-store/tests/store_compression.rs`; here the journal of a
//! vault in a folder is read with its file key, for the form each record was written in.

use core_base::fingerprint::{Id, Purpose};
use core_base::register::{Name, RegisterBuilder};
use core_decls::setting::{PlaceKind, SetBy, SlotValue, Value};
use core_gate::core_body::part_a::setting::SET;
use core_gate::open::{FORMAT_STAMP, OpenArgs, OpenRequest, Start, StoreAt};
use core_gate::tables::{build_tables, core_decl, keys, kinds_for_store};
use core_gate::{CallAnswer, CallId, CallReq, Gate, Times};
use core_pack_api::ActInput;
use core_rows::form::FORM_V1;
use core_rows::scope::Moment;
use core_secret::{FileKey, Keystore};
use core_setting::{SettingPlace, words};
use core_store::Store;
use std::path::PathBuf;
use std::sync::Arc;

/// The first byte under the seal of a compressed record.
const COMPRESSED: u8 = 0xff;
const FRAME_HEAD: usize = 40;

fn at(ms: u64) -> Times {
    Times {
        authority: Moment(ms),
        recording: Moment(ms),
    }
}

/// A vault's folder, its keystore's folder and the Store's file key.
struct Fixture {
    _dir: tempfile::TempDir,
    vault: PathBuf,
    keys: PathBuf,
    file_key: Arc<FileKey>,
}

impl Fixture {
    fn new() -> Fixture {
        let dir = tempfile::tempdir().expect("a temporary folder");
        let (vault, keys) = (dir.path().join("vault"), dir.path().join("keys"));
        let mut keystore = Keystore::open(&keys).expect("the keystore opens");
        let (_, file_key) = keystore.file_key_for_folder(&vault).expect("a file key");
        Fixture {
            _dir: dir,
            vault,
            keys,
            file_key: Arc::new(file_key),
        }
    }

    fn args(&self, ms: u64) -> OpenArgs {
        let keystore = Keystore::open(&self.keys).expect("the keystore opens");
        OpenArgs::new(StoreAt::Folder(self.vault.clone()), keystore, at(ms))
    }

    fn make(&self) -> Gate {
        let args = self.args(1_000).start(Start::OwnersKey);
        args.first_person("Anne").open().expect("a rooted vault")
    }

    fn open_again(&self, ms: u64) -> Gate {
        Gate::open_existing(OpenRequest::from(self.args(ms))).expect("the vault opens again")
    }

    /// The first byte under the seal of every record of the journal, in order.
    fn forms(&self) -> Vec<u8> {
        let bytes = std::fs::read(self.vault.join("oneiron.journal")).expect("the journal");
        let (mut forms, mut at, mut number) = (Vec::new(), 0, 0);
        while at < bytes.len() {
            let len = u32::from_le_bytes(bytes[at..at + 4].try_into().unwrap()) as usize;
            let sealed = &bytes[at + FRAME_HEAD..at + FRAME_HEAD + len];
            let opened = self
                .file_key
                .open(number, sealed)
                .expect("the record opens");
            // Number 0 is the head of the journal, which is in neither form.
            if number > 0 {
                forms.push(opened[0]);
            }
            at += FRAME_HEAD + len;
            number += 1;
        }
        forms
    }

    /// Gives the closed vault's Store a table with one more kind, so that the next open of the Gate
    /// writes its own table again: a record before anything of the vault is read back.
    fn leave_another_table_of_kinds(&self) {
        let (store, mut writer) =
            Store::open(&self.vault, self.file_key.clone(), FORMAT_STAMP).expect("the store opens");
        let tables = build_tables(&core_decl().expect("the core"), &[], &store.snapshot());
        let tables = tables.expect("the core's tables");
        let mut kinds = RegisterBuilder::new("kind");
        for kind in kinds_for_store(&tables).iter() {
            let declared = kinds.declare(&kind.owner, kind.name.clone(), kind.what.clone());
            declared.expect("declared once");
        }
        let one = kinds_for_store(&tables).iter().next().expect("a kind");
        let extra = Name::new("test.one_more_kind");
        let mut what = one.what.clone();
        what.name = extra.clone();
        kinds
            .declare(&Name::new("test"), extra, what)
            .expect("declared once");
        writer.set_kinds(&kinds.close()).expect("the table is kept");
    }
}

/// The Owner sets `key` at `place`; the word of the refusal, if it is refused.
fn set(gate: &mut Gate, key: Name, place: SettingPlace, value: Value, ms: u64) -> Option<Name> {
    let label = Id::of(
        Purpose::new("test.store_compression_setting"),
        &[&ms.to_le_bytes()],
    );
    let call = CallId::of(&[&label.to_stored()]);
    let presented = gate
        .present_signing_key(call, at(ms))
        .expect("the Owner's key is here");
    let args = SlotValue { key, place, value };
    let input = ActInput {
        args: postcard::to_allocvec(&args).expect("the arguments encode"),
        ..ActInput::default()
    };
    let request = CallReq {
        call,
        verb: SET,
        input: input.encode(),
        presented,
        for_whom: None,
        place: core_vault::log::log_place(),
    };
    match gate.call(request, at(ms)) {
        CallAnswer::Done { .. } => None,
        CallAnswer::Refused { refusal, .. } => Some(refusal.word),
        other => panic!("neither done nor refused: {other:?}"),
    }
}

/// Another act of the Owner that writes a record: a value of another key at this machine.
fn another_act(gate: &mut Gate, ms: u64) {
    let here = SettingPlace::Machine(gate.machine());
    let value = Value::Int(64 * 1024 * 1024 + ms as i64);
    let refused = set(gate, keys::COMPACTION_THRESHOLD_BYTES, here, value, ms);
    assert_eq!(refused, None);
}

#[test]
fn the_key_is_a_normal_one_of_the_machine_and_on_by_default() {
    let core = core_decl().expect("the core's declaration");
    let mut found = core.keys.iter().filter(|key| key.name == keys::COMPRESSION);
    let key = found.next().expect("the core declares it");
    assert!(found.next().is_none());
    assert_eq!(key.name.as_str(), "store.compression");
    assert_eq!(key.places, [PlaceKind::Machine]);
    assert_eq!(
        (&key.default, &key.strictest),
        (&Value::Bool(true), &Value::Bool(true))
    );
    assert_eq!(key.set_by, SetBy::Normal);
    assert!(key.refuses_work.is_none(), "it refuses no work");
}

#[test]
fn a_vault_compresses_from_its_first_record_on_and_as_long_as_its_machine_says_so() {
    let f = Fixture::new();
    let mut gate = f.make();
    let here = SettingPlace::Machine(gate.machine());
    let forms = f.forms();
    assert!(forms.len() > 1 && forms.iter().all(|form| *form == COMPRESSED));

    // Its place is the machine and its value a yes or a no: Setting's own refusals say so.
    let mut set_it = |gate: &mut Gate, place: &SettingPlace, value, ms| {
        set(gate, keys::COMPRESSION, place.clone(), value, ms)
    };
    let refused = set_it(&mut gate, &SettingPlace::Vault, Value::Bool(false), 1_100);
    assert_eq!(refused, Some(words::PLACE_NOT_ADMITTED));
    let refused = set_it(&mut gate, &here, Value::Int(0), 1_200);
    assert_eq!(refused, Some(words::WRONG_TYPE));
    another_act(&mut gate, 1_300);
    assert_eq!(f.forms().last(), Some(&COMPRESSED));

    for (round, on) in [(2, false), (3, true)] {
        let ms = round * 1_000;
        let (was, is) = match on {
            true => (FORM_V1, COMPRESSED),
            false => (COMPRESSED, FORM_V1),
        };
        // The act that changes it is written as things stood; every record after it, as it says.
        let before = f.forms().len();
        assert_eq!(set_it(&mut gate, &here, Value::Bool(on), ms), None);
        assert_eq!(f.forms()[before..], [was], "round {round}");
        another_act(&mut gate, ms + 100);
        assert_eq!(f.forms()[before..], [was, is], "round {round}");

        // An open again, whose first record comes before the vault is read back.
        drop(gate);
        f.leave_another_table_of_kinds();
        let before = f.forms().len();
        gate = f.open_again(ms + 200);
        let forms = f.forms();
        assert!(
            forms.len() > before,
            "the open wrote its table of kinds again"
        );
        assert!(
            forms[before..].iter().all(|form| *form == is),
            "round {round}: every record of the open is written as this machine says"
        );
        another_act(&mut gate, ms + 300);
        assert_eq!(f.forms().last(), Some(&is), "round {round}");
    }
}
