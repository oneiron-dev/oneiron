//! `replica.export_with_secrets` obeys the Setting `secret.archive_carries_values`; the plain export never carries them.

#[path = "../laboratory/mod.rs"]
mod laboratory;
use core_base::register::Name;
use core_decls::setting::Value;
use core_gate::CallAnswer;
use core_gate::core_body::part_b::replica::{FILE_SEALED_VALUES, FILE_VALUES_KEY};
use core_gate::core_body::part_b::secret::{PutArgs, PutDone, custody_record_of};
use core_replica::copies::rows::TABLE_ARCHIVE_TAKEN;
use core_replica::copies::{VaultArchive, verify_archive};
use core_rows::store::{RowKey, View};
use core_secret::broker::{Binding, Destination, Placement};
use core_secret::custody::{SealedValues, TABLE_CUSTODY};
use core_secret::settings::KEY_ARCHIVE_CARRIES_VALUES;
use core_secret::words::ARCHIVE_VALUES_OFF;
use laboratory::*;
use std::collections::BTreeMap;

const EXPORT: Name = Name::new("replica.export");
const WITH_SECRETS: Name = Name::new("replica.export_with_secrets");

fn files(answer: CallAnswer) -> BTreeMap<String, Vec<u8>> {
    decode(&done(answer).0)
}

#[test]
fn export_with_secrets_obeys_archive_carries_values() {
    let mut lab = Lab::rooted();
    let host = "api.example".into();
    let put = PutArgs {
        bindings: vec![Binding {
            account: id("service account"),
            destination: Destination {
                host,
                subdomains: false,
            },
            purpose: Name::new("secret.test_purpose"),
        }],
        placement: Placement::BearerHeader,
        paid: false,
        value: b"kept-token-value".to_vec(),
    };
    let kept: PutDone = lab.read(OWNER, Name::new("secret.put"), &put);
    let custody = RowKey::by_id(TABLE_CUSTODY, kept.secret.0);
    // How often the value was revealed, and how many archives were taken.
    let counted = |lab: &Lab| {
        let row = lab.rows().get(&custody).unwrap();
        let taken = lab.rows().scan(&TABLE_ARCHIVE_TAKEN, b"").len();
        (custody_record_of(&row).unwrap().reveals, taken)
    };

    let mut with = files(lab.call(OWNER, WITH_SECRETS, &()));
    let sealed = SealedValues::from_bytes(&with.remove(FILE_SEALED_VALUES).unwrap()).unwrap();
    assert_eq!(with.remove(FILE_VALUES_KEY).unwrap().len(), 32);
    let archive = VaultArchive::from_files(with);
    verify_archive(&archive).unwrap();
    assert_eq!((Some(sealed.archive()), sealed.count()), (archive.id(), 1));
    assert_eq!(counted(&lab), (1, 1));

    lab.set(KEY_ARCHIVE_CARRIES_VALUES, Value::Bool(false));
    let refusal = refused(lab.call(OWNER, WITH_SECRETS, &()));
    assert_eq!(refusal.word, ARCHIVE_VALUES_OFF);
    assert_eq!(counted(&lab), (1, 1));
    let plain = files(lab.call(OWNER, EXPORT, &()));
    assert!(!plain.contains_key(FILE_SEALED_VALUES) && !plain.contains_key(FILE_VALUES_KEY));
    verify_archive(&VaultArchive::from_files(plain)).unwrap();
    assert_eq!(counted(&lab), (1, 2));
}
