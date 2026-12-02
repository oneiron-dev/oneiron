//! A project started in a rooted vault as the Owner's own device starts one (needs SETUP-PROJECT, OFFER-N2): his
//! card proposed with Project's verb, the birth signed by his key, and the project started from that card.

use crate::{NO_STARTED_PROCESS_RUNS, Vault};
use core_gate::core_body::part_a::project::{self as project_verbs, CardProposal, StartInput, Started};
use core_gate::types::{CallId, Times};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::rows::scope::{Moment, Place};
use core_people::Presented;
use core_project::moves::{NewCard, birth_of, root_id};
use core_project::{CardId, SignedRevision, Slice};
use core_secret::{KeyHandle, Keystore};
use std::sync::PoisonError;

impl Vault {
    /// The Owner starts the project `name` in the vault's root project, its rows in `world`, and gets back the
    /// project's place (`core_project::revision::place_of`). It runs `project.propose` and then `project.start` with
    /// a birth signed by the Owner's key, which this machine keeps: the vault is closed while his key signs and
    /// opened again. The roster holds the Owner alone, on its board. A person acts there by a Grant whose reach is
    /// that place (`vault.let_in(label, Some(place))`): a seat on the roster gives no power. Only on the vault's
    /// first machine (a paired or hosted one keeps no key of his). It does NOT write a row by hand or give a Grant,
    /// and no key leaves it.
    pub fn start_project(&mut self, name: &str, world: Id) -> Place {
        assert!(!self.joining && !self.hosted, "the Owner's key that signs the birth is kept on the vault's first machine");
        let owner = self.owner_person();
        let card = NewCard { name: name.into(), goal: None, lead: None, board: vec![owner], members: Vec::new(), parents: vec![root_id(owner)], world, slice: Slice::default() };
        let card: CardId = self.owner(project_verbs::PROPOSE, &CardProposal { card, shown_to: owner }, core_vault::log::log_place());
        let times = Times { recording: Moment(self.now()), authority: Moment(self.now()) };
        let Some(Presented::Key { key, .. }) = self.host().gate().present_signing_key(CallId::of(&[b"proofs host: the key that signs a birth"]), times) else {
            panic!("this machine signs with the Owner's key")
        };
        self.close();
        let birth = {
            // The birth is made from the card as it is stored, with the moment of the act that proposed it.
            let card = core_project::moves::card(&self.machine.closed_store().snapshot(), card).expect("the card the Owner proposed is stored");
            let _no_started_process_runs = NO_STARTED_PROCESS_RUNS.read().unwrap_or_else(PoisonError::into_inner);
            let keystore = Keystore::open(&self.machine.keys()).expect("the keystore opens again");
            SignedRevision::sign(birth_of(&card), owner, &keystore, &KeyHandle(key.id())).expect("the Owner's key signs the birth")
        };
        self.reopen();
        let started: Started = self.owner(project_verbs::START, &StartInput { card, signed: Some(birth) }, core_vault::log::log_place());
        core_project::revision::place_of(started.project, world)
    }
}
