mod asked_by_packs;
mod example_packs;
mod renewal;
mod roster_read;
mod sign_in;
mod sudo_mode;

use core_gate::core_body::part_a::memory::SearchQuery;
use core_gate::core_body::part_b::secret::{self as secret_verbs, UseArgs};
use core_gate::types::CallId;
use core_pack_api::ActInput;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::Name;
use core_pack_api::decls::grant::Holder;
use core_pack_api::rows::memory::TABLE_RECORD;
use core_pack_api::rows::scope::Place;
use core_secret::SecretId;
use core_secret::broker::{Binding, Destination, OutsideRequest};
use core_vault::log::log_place as vault_place;
use proofs_host::{Answer, Authority, Build, Route, Service, Vault, done, holds};

fn a_world() -> Place {
    Place::whole_world(Id::of(Purpose::new("proofs.host_test"), &[b"a world"]))
}

#[test]
#[ignore = "GAP core-gate open: a copy that joined writes the defaults of its build only at its next open, so until then a person's Grant by a role is not in force on the paired machine"]
fn a_members_grant_is_in_force_on_a_paired_machine_once_the_copies_rest() {
    let mut vault = Vault::open(Build::default());
    let mut second = vault.pair_a_second_machine();
    let ben = vault.let_in("Ben", Some(a_world()));
    vault.exchange_with(&mut second);
    let search = SearchQuery {
        words: Some("seeds".into()),
        vector: None,
        tables: vec![TABLE_RECORD],
        limit: 0,
        inside: Vec::new(),
    };
    let (_, receipt) = done(
        second.call_as(&ben.key, Name::new("memory.search"), &search, a_world()),
        &Name::new("memory.search"),
    );
    assert_eq!(receipt.actor, Holder::person(ben.person), "the call on the second machine is the member's");
    assert!(!receipt.under.is_empty(), "and it runs under their Grant");
}

#[test]
fn a_call_moves_the_clock_ten_milliseconds_on_whoever_names_its_id() {
    let mut vault = Vault::open(Build::default());
    let (read, start) = (Name::new("people.read"), vault.now());
    done(vault.call(None, read.clone(), ActInput::default(), vault_place()), &read);
    assert_eq!(vault.now(), start + 10, "a call under the vault's next id");
    let named = CallId::of(&[b"an id the test names"]);
    done(vault.call_with_id(None, named, read.clone(), ActInput::default(), vault_place()), &read);
    assert_eq!(vault.now(), start + 20, "a call under an id the test names");

    let ben = vault.let_in("Ben", Some(a_world()));
    let before = vault.now();
    vault.owner_answer(read.clone(), &(), vault_place());
    assert_eq!(vault.now(), before + 10);
    vault.call_as(&ben.key, read, &(), vault_place());
    assert_eq!(vault.now(), before + 20);
}

const MAIL: &str = "mail.example";
const VALUE: &str = "stand-in-token-0001";

fn mail_binding(purpose: &Name) -> Binding {
    Binding {
        account: Id::of(Purpose::new("proofs.host_test"), &[b"an account"]),
        destination: Destination { host: MAIL.into(), subdomains: false },
        purpose: purpose.clone(),
    }
}

fn send_mail(secret: SecretId, binding: Binding) -> UseArgs {
    let request = OutsideRequest { host: MAIL.into(), method: "POST".into(), path: "/send".into() };
    UseArgs { secret, binding, request }
}

fn login(vault: &mut Vault) -> UseArgs {
    let binding = mail_binding(&secret_verbs::USE);
    let secret = vault.keep_login(binding.account, MAIL, &[secret_verbs::USE], VALUE.as_bytes());
    send_mail(SecretId(secret), binding)
}

#[test]
fn the_owners_export_with_kept_values_carries_them_sealed_and_a_restore_keeps_them_again() {
    let mut vault = Vault::open(Build::default());
    let secret = login(&mut vault).secret;
    let custody = |vault: &mut Vault| {
        let mut records = vault
            .rows_and_reopen()
            .into_iter()
            .filter(|(key, _)| key.table == core_secret::custody::TABLE_CUSTODY)
            .map(|(_, row)| secret_verbs::custody_record_of(&row).expect("a custody record"));
        let record = records.next().expect("the one kept login");
        assert!(records.next().is_none(), "more than one custody record");
        assert_eq!(record.id, secret);
        record
    };
    let reveals_before = custody(&mut vault).reveals;

    let files = vault.archive_with_kept_values();
    assert_eq!(files.get("secrets.key").map(|key| key.len()), Some(32));
    let sealed = files
        .get("secrets.sealed")
        .and_then(|bytes| core_secret::custody::SealedValues::from_bytes(bytes))
        .expect("the sealed values");
    assert_eq!(sealed.count(), 1);
    assert!(
        files.values().all(|bytes| !holds(bytes, VALUE.as_bytes())),
        "no file of the export holds the value in the open"
    );
    assert_eq!(custody(&mut vault).reveals, reveals_before + 1);

    let mut restored = vault.restore_on_a_new_machine(files);
    assert_eq!(custody(&mut restored).state, core_secret::ValueState::Kept);
    let bearer = format!("Bearer {VALUE}");
    let masked = restored.masked_by_the_keystore(&bearer);
    assert!(!masked.contains(VALUE) && masked != bearer);
}

#[test]
fn a_build_that_reaches_a_destination_over_tls_is_heard_once_and_only_under_the_authority_it_trusts() {
    let authority = Authority::new();
    let routes = vec![Route::new("POST", "/send", |_| Answer::new(200, "queued"))];
    let service = Service::start_over_tls(routes, authority.certificate_for(MAIL));
    let send = |trust| {
        let mut vault = Vault::open(Build::default().reaching_over_tls(MAIL, &service, trust));
        let args = login(&mut vault);
        done(vault.owner_answer(secret_verbs::USE, &args, vault_place()), &secret_verbs::USE);
        vault.ticks(4);
    };
    send(&authority);
    let seen = service.seen();
    assert_eq!(seen.len(), 1);
    assert_eq!(seen[0].header("host"), Some(MAIL));
    assert_eq!(seen[0].header("authorization"), Some(format!("Bearer {VALUE}").as_str()));

    send(&Authority::new());
    assert_eq!(service.seen().len(), 1, "untrusted session delivered a request");
    let heard = service.heard_without_a_session();
    assert!(matches!(heard.as_slice(), [hello] if !hello.is_empty() && !holds(hello, VALUE.as_bytes())));
}
