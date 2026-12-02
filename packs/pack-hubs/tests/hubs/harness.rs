//! The set-up: `proofs-host`'s vault with the hubs pack, the marketplace that fills its transport, the saver that
//! calls its scanner, and the REAL agent-definitions pack that fills its taker; two stand-in services on loopback
//! (the marketplace, the advisory service).

use crate::market::{self, Shelf};
use crate::{keeper, saver};
use core_gate::types::CallAnswer;
use core_pack_api::ActInput;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::Name;
use core_pack_api::rows::scope::Place;
use pack_hubs::forms::*;
use pack_hubs::{ADVISORY_HOST, PACK, body, declaration, verbs};
use proofs_host::{Answer, Build, Route, Service, done};
use std::ops::{Deref, DerefMut};

const TEST: Purpose = Purpose::new("hubs.real_vault_test");

/// Words found nowhere else: the hub's name, its ref, and the text of the package's record.
pub const HUB_NAME: &str = "Quillfeather shelf";
pub const REF: &str = "skills/heron-ledger";
pub const SKILL_TEXT: &str = "# Heron ledger\nCount the herons at the north shore and write the tally down.\n";
/// A lock file as npm writes it, naming one dependency.
pub const LOCK: &str = r#"{"name":"heron-ledger","lockfileVersion":3,"packages":{"":{"name":"heron-ledger"},"node_modules/left-pad":{"version":"1.3.0"}}}"#;

pub fn home() -> Place {
    Place::whole_world(Id::of(TEST, &[b"home world"]))
}

pub fn elsewhere() -> Place {
    Place::whole_world(Id::of(TEST, &[b"another world"]))
}

pub fn endpoint(host: &str) -> String {
    format!("https://{host}/")
}

/// The skill package most tests fetch: its record and a lock file.
pub fn skill_files() -> Vec<PackageFile> {
    vec![PackageFile { path: "SKILL.md".into(), content: SKILL_TEXT.as_bytes().to_vec() }, PackageFile { path: "package-lock.json".into(), content: LOCK.as_bytes().to_vec() }]
}

/// A package of one file: an agent definition in the taker's own portable form.
pub fn definition_files(instructions: &str) -> Vec<PackageFile> {
    use pack_agent_definitions::forms::{Bound, Definition};
    let definition = Definition {
        name: "Otter watcher".into(),
        description: "Watches the river bank".into(),
        instructions: instructions.into(),
        skills: Vec::new(),
        connectors: Vec::new(),
        models: Vec::new(),
        voice: None,
        persona_hole: None,
        seat: None,
        bound: Bound { verbs: Vec::new(), places: Vec::new(), propose_only: false },
        dials: Vec::new(),
    };
    vec![PackageFile { path: "definition.bin".into(), content: postcard::to_allocvec(&definition).expect("plain data") }]
}

/// A definition that may use more than [`definition_files`]'s: its bound names a verb, where that one names none.
pub fn wider_definition_files(instructions: &str) -> Vec<PackageFile> {
    use pack_agent_definitions::forms::Definition;
    let mut definition: Definition = postcard::from_bytes(&definition_files(instructions)[0].content).expect("the definition");
    definition.bound.verbs = vec![Name::new("notes.put")];
    vec![PackageFile { path: "definition.bin".into(), content: postcard::to_allocvec(&definition).expect("plain data") }]
}

pub fn hash_of(files: &[PackageFile]) -> String {
    pack_hubs::package_tree::tree_hash(files.iter().map(|file| (file.path.as_str(), file.content.as_slice()))).expect("a tree")
}

pub struct Vault {
    pub vault: proofs_host::Vault,
    pub shelf: Shelf,
    pub market: Service,
    pub advisory: Service,
    /// Every call of the recording taker's entry.
    pub kept: keeper::Calls,
}

impl Deref for Vault {
    type Target = proofs_host::Vault;
    fn deref(&self) -> &proofs_host::Vault {
        &self.vault
    }
}

impl DerefMut for Vault {
    fn deref_mut(&mut self) -> &mut proofs_host::Vault {
        &mut self.vault
    }
}

impl Vault {
    /// A rooted vault with the five packs installed by the core's verb and one tick each: no step by hand. The
    /// advisory stand-in answers as the advisory service's batch query does: one result per query, in order, a
    /// result with `vulns` (each an `id` and a `modified` time) or an empty object.
    pub fn installed() -> Vault {
        let shelf = Shelf::default();
        let market_service = market::service(&shelf);
        let advisory = Service::start(vec![Route::new("POST", "/v1/querybatch", |_| Answer::new(200, r#"{"results":[{"vulns":[{"id":"GHSA-jf85-cpcp-j695","modified":"2024-02-16T08:18:21Z"}]}]}"#))]);
        let (market_decl, market_body) = market::market();
        let (saver_decl, saver_body) = saver::saver();
        let kept = keeper::Calls::default();
        let (keeper_decl, keeper_body) = keeper::keeper(&kept);
        let agents = pack_agent_definitions::declaration();
        let build = Build::default()
            .with_pack(declaration(), body())
            .with_pack(market_decl.clone(), market_body)
            .with_pack(saver_decl.clone(), saver_body)
            .with_pack(keeper_decl.clone(), keeper_body)
            .with_pack(agents.clone(), pack_agent_definitions::body())
            .reaching(market::HOST_A, &market_service)
            .reaching(market::HOST_B, &market_service)
            .reaching(ADVISORY_HOST, &advisory);
        let mut vault = proofs_host::Vault::open(build);
        for declaration in [declaration(), market_decl, saver_decl, keeper_decl, agents] {
            vault.install(&declaration);
        }
        Vault { vault, shelf, market: market_service, advisory, kept }
    }

    /// The marketplace holds this package under this ref.
    pub fn shelve(&self, ref_string: &str, revision: &str, files: Vec<PackageFile>) {
        self.shelf.lock().expect("the shelf").insert(ref_string.into(), (revision.into(), files));
    }

    pub fn put_hub(&mut self, name: &str, host: &str, trust: HubTrust) -> Id {
        let put = HubPut { name: name.into(), kind: HubKind::HttpIndex, endpoint: endpoint(host), trust, filler: Some(market::PACK) };
        self.owner::<_, HubDone>(verbs::PUT, &put, home()).hub
    }

    /// Follows `ref_string` frozen to a content hash, for packages of `kind` that `taker` takes.
    pub fn follow(&mut self, hub: Id, ref_string: &str, content_hash: &str, kind: Name, taker: Name) -> HubDone {
        let set = RefSet { hub, ref_string: ref_string.into(), pin: HubPin::ContentHash(content_hash.into()), policy: HubSyncPolicy::ContentHashFrozen, take_updates: false, kind, taker };
        self.owner(verbs::REF_SET, &set, home())
    }

    /// A hub at the first marketplace host that follows the skill package, pinned to its hash, and the hash.
    pub fn hub_following_the_skill(&mut self) -> (Id, String) {
        let files = skill_files();
        let hash = hash_of(&files);
        self.shelve(REF, "rev-1", files);
        let hub = self.put_hub(HUB_NAME, market::HOST_A, HubTrust::Community);
        self.follow(hub, REF, &hash, Name::new("skills.skill"), Name::new("skills"));
        (hub, hash)
    }

    /// An agent definition taken from a ref that follows a tag: something in use that an update can be for. The
    /// hub, and the hash that was taken.
    pub fn definition_in_use(&mut self, ref_string: &str) -> (Id, String) {
        let files = definition_files("Count the otters at dusk and say how many.");
        let hash = hash_of(&files);
        self.shelve(ref_string, "rev-7", files);
        let hub = self.put_hub(HUB_NAME, market::HOST_A, HubTrust::Verified);
        let set = RefSet { hub, ref_string: ref_string.into(), pin: HubPin::Tag("stable".into()), policy: HubSyncPolicy::PinnedRef, take_updates: false, kind: Name::new("agentdef.definition"), taker: pack_agent_definitions::PACK };
        self.owner::<_, HubDone>(verbs::REF_SET, &set, home());
        self.fetch(hub, ref_string);
        done(self.take_from(hub, ref_string, &hash, home()), &verbs::TAKE);
        (hub, hash)
    }

    /// The same, and the Owner switches the taken definition ON by the taker's own verb: a version in use.
    pub fn definition_active(&mut self, ref_string: &str) -> (Id, String) {
        use pack_agent_definitions::forms::SwitchArgs;
        let (hub, hash) = self.definition_in_use(ref_string);
        let definition = self.definitions().remove(0).newest.definition;
        let on = self.owner_answer(pack_agent_definitions::verbs::SET_ON, &SwitchArgs { definition }, home());
        self.done_or_confirmed(on, &pack_agent_definitions::verbs::SET_ON);
        assert!(self.definitions()[0].on, "the definition that was taken is in use");
        (hub, hash)
    }

    /// The definitions that stand in the taker's rows, as the Owner lists them.
    pub fn definitions(&mut self) -> Vec<pack_agent_definitions::forms::DefinitionListed> {
        self.owner(pack_agent_definitions::verbs::LIST, &pack_agent_definitions::forms::ListArgs { words: None, with_retired: false }, home())
    }

    pub fn fetch(&mut self, hub: Id, ref_string: &str) -> PackageDone {
        self.owner(verbs::FETCH, &RefArgs { hub, ref_string: ref_string.into() }, home())
    }

    pub fn origins(&mut self, content_hash: &str) -> Vec<OriginRow> {
        self.owner(verbs::ORIGIN, &PackageArgs { content_hash: content_hash.into() }, home())
    }

    pub fn list(&mut self) -> Vec<HubListed> {
        self.owner(verbs::LIST, &Nothing {}, home())
    }

    /// `hubs.take` of the package fetched from `hub` at `ref_string`, at `place`: the verb takes its place from the
    /// input's frame, and the call names the package's row, whose content goes to the taker.
    pub fn take_from(&mut self, hub: Id, ref_string: &str, content_hash: &str, place: Place) -> CallAnswer {
        let frame = ActInput { place: Some(place), args: postcard::to_allocvec(&package_of(hub, ref_string, content_hash)).expect("plain data"), binds: vec![pack_hubs::package_key(content_hash, &hub, ref_string)], ..ActInput::default() };
        self.owner_frame(verbs::TAKE, frame, place)
    }

    /// `hubs.drop` of the package fetched from `hub` at `ref_string`.
    pub fn drop_from(&mut self, hub: Id, ref_string: &str, content_hash: &str) -> PackageDone {
        self.owner(verbs::DROP, &package_of(hub, ref_string, content_hash), home())
    }

    /// How many stored rows a table of the pack holds, after a close; the vault is opened again.
    pub fn stored_in(&mut self, table: &Name) -> usize {
        let rows = self.stored_rows().into_iter().filter(|(key, _)| &key.table == table).count();
        self.reopen();
        rows
    }

    /// The keys of the stored rows of one table of the pack, after a close; the vault is opened again.
    pub fn keys_in(&mut self, table: &Name) -> Vec<core_pack_api::rows::store::RowKey> {
        let keys = self.stored_rows().into_iter().map(|(key, _)| key).filter(|key| &key.table == table).collect();
        self.reopen();
        keys
    }

    /// The tables whose stored rows hold `value`, after a close; the vault is opened again.
    pub fn holding(&mut self, value: &str) -> Vec<String> {
        let tables = self.tables_holding(value.as_bytes());
        self.reopen();
        tables
    }

    pub fn switch_the_pack_on(&mut self) {
        done(self.owner_answer(core_pack::verbs::SWITCH_ON, &PACK, core_vault::log::log_place()), &core_pack::verbs::SWITCH_ON);
    }

    pub fn switch_the_pack_off(&mut self) {
        done(self.owner_answer(core_pack::verbs::SWITCH_OFF, &PACK, core_vault::log::log_place()), &core_pack::verbs::SWITCH_OFF);
    }
}

/// One fetched package, by its source and its hash.
pub fn package_of(hub: Id, ref_string: &str, content_hash: &str) -> PackageOfRef {
    PackageOfRef { hub, ref_string: ref_string.into(), content_hash: content_hash.into() }
}

/// The word a call was refused with.
pub fn word_of(answer: CallAnswer) -> String {
    match answer {
        CallAnswer::Refused { refusal, .. } => refusal.word.to_string(),
        other => panic!("the act was not refused: {other:?}"),
    }
}

/// The one update of a hub as `hubs.updates` shows it to the Owner.
pub fn shown_update(vault: &mut Vault, hub: Id) -> UpdateSeen {
    let mut shown: Vec<UpdateSeen> = vault.owner(verbs::UPDATES, &HubArgs { hub }, home());
    assert_eq!(shown.len(), 1, "one update stands: {shown:?}");
    shown.remove(0)
}

/// The settlement of exactly the update that was shown.
pub fn settling(shown: &UpdateSeen, take: bool) -> UpdateSettle {
    UpdateSettle { hub: shown.update.hub, ref_string: shown.update.ref_string.clone(), take, proposal: shown.proposal, ref_version: shown.ref_version }
}
