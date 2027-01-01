use crate::{market, peer};
use core_gate::types::CallAnswer;
use core_pack_api::base::register::Name;
use core_pack_api::rows::scope::Place;
use pack_hubs::forms::*;
use pack_hubs::{ADVISORY_HOST, body, declaration, verbs};
use proofs_host::{
    Answer, Build, Route, Service, Steered, Steps, done,
    models::{encode, id},
    openings::at,
};
use std::ops::{Deref, DerefMut};

pub const REF: &str = "skills/heron-ledger";
pub const SKILL: Name = Name::new("skills.skill");
pub const SKILLS: Name = Name::new("skills");
pub const DEFINITION: Name = Name::new("agentdef.definition");
const RECORD: &str = "# Heron ledger\nCount the herons at the north shore and write the tally down.\n";

pub fn home() -> Place {
    Place::whole_world(id("home"))
}

pub fn file(path: &str, text: &str) -> PackageFile {
    PackageFile { path: path.into(), content: text.as_bytes().to_vec() }
}

pub fn skill_files() -> Vec<PackageFile> {
    let lock = r#"{"name":"heron-ledger","lockfileVersion":3,"packages":{"":{"name":"heron-ledger"},"node_modules/left-pad":{"version":"1.3.0"}}}"#;
    vec![file("SKILL.md", RECORD), file("package-lock.json", lock)]
}

pub fn tagged_skill(version: &str, tools: &str) -> Vec<PackageFile> {
    let record = format!(
        "---\nname: heron-ledger\ndescription: Count herons.\nversion: {version}\nallowed-tools: {tools}\n---\n{RECORD}"
    );
    vec![file("SKILL.md", &record)]
}

pub fn definition_files(instructions: &str) -> Vec<PackageFile> {
    use pack_agent_definitions::forms::{Bound, Definition};
    let definition = Definition {
        name: "Otter watcher".into(),
        description: "Watches the river bank".into(),
        instructions: instructions.into(),
        skills: vec![],
        connectors: vec![],
        models: vec![],
        voice: None,
        persona_hole: None,
        seat: None,
        dials: vec![],
        bound: Bound { verbs: vec![], places: vec![], propose_only: false },
    };
    vec![PackageFile { path: "definition.bin".into(), content: encode(&definition) }]
}

pub fn hash_of(files: &[PackageFile]) -> String {
    pack_hubs::package_tree::tree_hash(files.iter().map(|f| (f.path.as_str(), f.content.as_slice()))).unwrap()
}

pub fn shelf() -> HubPut {
    HubPut {
        name: "Quillfeather shelf".into(),
        kind: HubKind::HttpIndex,
        endpoint: format!("https://{}/", market::HOST_A),
        trust: HubTrust::Community,
        filler: None,
    }
}

pub struct Vault {
    inner: proofs_host::Vault,
    shelf: market::Shelf,
    pub market: Service,
    pub advisory: Service,
    pub kept: peer::Calls,
    pub steps: Steps,
}

impl Deref for Vault {
    type Target = proofs_host::Vault;
    fn deref(&self) -> &Self::Target {
        &self.inner
    }
}
impl DerefMut for Vault {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.inner
    }
}

impl Vault {
    pub fn installed() -> Self {
        let shelf = market::Shelf::default();
        let market = market::service(&shelf);
        let advisory = Service::start(vec![Route::new("POST", "/v1/querybatch", |_| {
            Answer::new(
                200,
                r#"{"results":[{"vulns":[{"id":"GHSA-jf85-cpcp-j695","modified":"2024-02-16T08:18:21Z"}]}]}"#,
            )
        })]);
        let steps = Steps::default();
        let hubs = Steered::new(body(), steps.clone());
        let kept = peer::Calls::default();
        let build = peer::peers(Build::default().with_pack(declaration(), hubs), &kept)
            .with_pack(pack_agent_definitions::declaration(), pack_agent_definitions::body())
            .reaching(market::HOST_A, &market)
            .reaching(market::HOST_B, &market)
            .reaching(ADVISORY_HOST, &advisory);
        let declarations = build.compiled.clone();
        let mut inner = proofs_host::Vault::open(build);
        for d in declarations {
            inner.install(&d);
        }
        Self { inner, shelf, market, advisory, kept, steps }
    }

    pub fn shelve(&self, name: &str, revision: &str, files: Vec<PackageFile>) {
        self.shelf.lock().unwrap().insert(name.into(), (revision.into(), files));
    }

    pub fn reference(&mut self, name: &str, trust: HubTrust) -> RefArgs {
        let put = HubPut { filler: Some(market::PACK), trust, ..shelf() };
        let hub = self.owner::<_, HubDone>(verbs::PUT, &put, home()).hub;
        RefArgs { hub, ref_string: name.into() }
    }

    pub fn follow(&mut self, r: &RefArgs, pin: HubPin, kind: Name, taker: Name, take_updates: bool) {
        let policy = pack_hubs::ref_policy::policy_of_pin(&pin).unwrap();
        let set = RefSet { hub: r.hub, ref_string: r.ref_string.clone(), pin, policy, take_updates, kind, taker };
        self.owner::<_, HubDone>(verbs::REF_SET, &set, home());
    }

    pub fn pinned_skill(&mut self) -> (RefArgs, String) {
        let r = self.reference(REF, HubTrust::Community);
        let files = skill_files();
        let hash = hash_of(&files);
        self.shelve(REF, "rev-1", files);
        self.follow(&r, HubPin::ContentHash(hash.clone()), SKILL, SKILLS, false);
        (r, hash)
    }

    pub fn fetch(&mut self, r: &RefArgs) -> PackageDone {
        self.owner(verbs::FETCH, r, home())
    }

    pub fn take(&mut self, r: &RefArgs, hash: &str) -> CallAnswer {
        let mut frame = at(home(), &package(r, hash));
        frame.binds.push(pack_hubs::package_key(hash, &r.hub, &r.ref_string));
        self.owner_frame(verbs::TAKE, frame, home())
    }

    pub fn tagged_skill_in_use(&mut self, auto: bool) -> (RefArgs, String) {
        let r = self.reference(REF, HubTrust::Community);
        self.follow(&r, HubPin::Tag("stable".into()), SKILL, peer::KEEPER, auto);
        self.shelve(REF, "v1", tagged_skill("1.0.0", r#"["mail.read", "mail.list"]"#));
        let hash = self.fetch(&r).content_hash;
        done(self.take(&r, &hash), &verbs::TAKE);
        (r, hash)
    }

    pub fn list(&mut self) -> Vec<HubListed> {
        self.owner(verbs::LIST, &Nothing {}, home())
    }

    pub fn counts<const N: usize>(&mut self, tables: [Name; N]) -> [usize; N] {
        let rows = self.rows_and_reopen();
        tables.map(|table| rows.iter().filter(|(key, _)| key.table == table).count())
    }
}

pub fn package(r: &RefArgs, hash: &str) -> PackageOfRef {
    PackageOfRef { hub: r.hub, ref_string: r.ref_string.clone(), content_hash: hash.into() }
}
