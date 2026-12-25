//! A project started in a rooted vault as the Owner's own device starts one (needs SETUP-PROJECT, OFFER-N2): his
//! card proposed with Project's verb, the birth signed by his key, and the project started from that card.

use crate::{NO_STARTED_PROCESS_RUNS, Vault, frame_of, keystore_again};
use core_gate::core_body::part_a::project::{
    self as project_verbs, CardProposal, RenameInput, Revised, StartInput, Started,
};
use core_gate::types::CallAnswer;
use core_gate::types::{CallId, Times};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::rows::scope::{Axis, Moment, Place};
use core_people::{PersonId, Presented};
use core_project::moves::{NewCard, birth_of, root_id};
use core_project::{CardId, ProjectId, Revision, Seats, SignedRevision, Slice};
use core_secret::KeyHandle;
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
        let owner = self.owner_person();
        self.start_project_with_parents(name, vec![root_id(owner)], world)
    }

    /// Starts a child project directly under `parent` in `world`, returning its project place.
    pub fn start_child_project(&mut self, name: &str, parent: Place, world: Id) -> Place {
        let Axis::One(parent_id) = parent.project else {
            panic!("expected a project place")
        };
        self.start_project_with_parents(name, vec![ProjectId(parent_id)], world)
    }

    fn start_project_with_parents(
        &mut self,
        name: &str,
        parents: Vec<ProjectId>,
        world: Id,
    ) -> Place {
        assert!(
            !self.joining && !self.hosted,
            "the Owner's key that signs the birth is kept on the vault's first machine"
        );
        let owner = self.owner_person();
        let card = NewCard {
            name: name.into(),
            goal: None,
            lead: None,
            board: vec![owner],
            members: Vec::new(),
            parents,
            world,
            slice: Slice::default(),
        };
        let card: CardId = self.owner(
            project_verbs::PROPOSE,
            &CardProposal {
                card,
                shown_to: owner,
            },
            core_vault::log::log_place(),
        );
        let times = Times {
            recording: Moment(self.now()),
            authority: Moment(self.now()),
        };
        let Some(Presented::Key { key, .. }) = self.host().gate().present_signing_key(
            CallId::of(&[b"proofs host: the key that signs a birth"]),
            times,
        ) else {
            panic!("this machine signs with the Owner's key")
        };
        self.close();
        let birth = {
            // The birth is made from the card as it is stored, with the moment of the act that proposed it.
            let card = core_project::moves::card(&self.machine.closed_store().snapshot(), card)
                .expect("the card the Owner proposed is stored");
            let _no_started_process_runs = NO_STARTED_PROCESS_RUNS
                .read()
                .unwrap_or_else(PoisonError::into_inner);
            let keystore = keystore_again(&self.machine.keys());
            SignedRevision::sign(birth_of(&card), owner, &keystore, &KeyHandle(key.id()))
                .expect("the Owner's key signs the birth")
        };
        self.reopen();
        let started: Started = self.owner(
            project_verbs::START,
            &StartInput {
                card,
                signed: Some(birth),
            },
            core_vault::log::log_place(),
        );
        core_project::revision::place_of(started.project, world)
    }

    /// Add a member to the project's current roster, without changing their Grants.
    /// As in `start_project`, the Owner signs on the vault's first machine.
    pub fn seat_on_project(&mut self, place: Place, member: PersonId) {
        self.revise_seats(place, |seats| {
            // Signed seats are in id order, with each member listed once.
            if let Err(index) = seats.members.binary_search(&member) {
                seats.members.insert(index, member);
            }
        });
    }

    /// The project's members and its lead are these from now on; the board and every Grant stay.
    pub fn set_project_seats(&mut self, place: Place, members: &[PersonId], lead: Option<PersonId>) {
        self.revise_seats(place, |seats| {
            seats.members = members.to_vec();
            seats.members.sort();
            seats.lead = lead;
        });
    }

    /// Renames `project` to `name` through `project.rename` at `place`, returning the Gate's
    /// answer as it is (never auto-confirming any ask).
    pub fn rename_project(
        &mut self,
        who: Option<KeyHandle>,
        project: ProjectId,
        name: &str,
        place: Place,
    ) -> CallAnswer {
        let input = RenameInput {
            project,
            name: name.to_string(),
        };
        let mut frame = frame_of(&input);
        frame.place = Some(place);
        self.call(who, project_verbs::RENAME, frame, place)
    }

    /// Revises a project's signed state (seats, goal, or slice) as the Owner.
    pub fn revise_project(&mut self, place: Place, change: impl FnOnce(&mut Revision)) {
        let Axis::One(id) = place.project else {
            panic!("expected a project place")
        };
        self.revise_project_by_id(ProjectId(id), place, change);
    }

    /// Revises any project (including the root project) by id and place as the Owner.
    pub fn revise_project_by_id(
        &mut self,
        project: ProjectId,
        place: Place,
        change: impl FnOnce(&mut Revision),
    ) {
        assert!(
            !self.joining && !self.hosted,
            "the Owner's key is kept on the vault's first machine"
        );
        let mut revision: Revision = self.owner(project_verbs::DRAFT_REVISION, &project, place);
        let before = revision.clone();
        change(&mut revision);
        revision.seats = core_project::normalized(&revision.seats);
        if revision == before {
            return;
        }

        let owner = self.owner_person();
        let keys = self.host().gate().speaking_keys();
        self.close();
        let signed = {
            let _no_started_process_runs = NO_STARTED_PROCESS_RUNS
                .read()
                .unwrap_or_else(PoisonError::into_inner);
            let keystore = keystore_again(&self.machine.keys());
            let (key, _) = keys
                .into_iter()
                .find(|(key, who)| *who == owner && keystore.holds(&KeyHandle(key.id())))
                .expect("this machine holds the Owner's key");
            SignedRevision::sign(revision, owner, &keystore, &KeyHandle(key.id()))
                .expect("the Owner's key signs the revision")
        };
        self.reopen();
        let mut frame = frame_of(&Revised::Signed(signed));
        frame.place = Some(place);
        let answer = self.owner_frame(project_verbs::REVISE, frame, place);
        self.done_or_confirmed(answer, &project_verbs::REVISE);
    }

    fn revise_seats(&mut self, place: Place, change: impl FnOnce(&mut Seats)) {
        self.revise_project(place, |revision| change(&mut revision.seats));
    }
}
