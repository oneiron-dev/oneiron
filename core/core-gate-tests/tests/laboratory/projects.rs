//! Projects of a test's vault, started in the real way.

use super::{Lab, OWNER};
use core_gate::core_body::part_a::project::{CardProposal, PROPOSE, START, StartInput, Started};
use core_gate::open::vault_place;
use core_people::PersonId;
use core_project::moves::{NewCard, birth_of, card};
use core_project::{CardId, ProjectId, Revision, SignedRevision, Slice};
use core_rows::scope::Place;

impl Lab {
    /// A revision of a project's seats, signed with the Owner's key on this machine.
    pub fn sign_revision(&self, revision: Revision) -> SignedRevision {
        let key = self.gate.signing_key.unwrap();
        SignedRevision::sign(revision, self.owner, &self.gate.keystore, &key).unwrap()
    }

    pub fn root_project(&self) -> ProjectId {
        core_project::read::root_project(&self.rows()).unwrap()
    }

    /// The Owner starts a project in the root, with him on its board and `lead` as its lead.
    pub fn start_project(&mut self, name: &str, lead: Option<PersonId>) -> (ProjectId, Place) {
        let root = self.root_project();
        self.start_project_under(name, root, lead)
    }

    /// The Owner starts a project in the root with explicit `lead` and `board` seats.
    pub fn start_project_with_board(
        &mut self,
        name: &str,
        lead: Option<PersonId>,
        board: Vec<PersonId>,
    ) -> (ProjectId, Place) {
        let root = self.root_project();
        self.start_project_under_with_board(name, root, lead, board)
    }

    /// The Owner starts a child project under `parent`, with him on its board and `lead` as its lead.
    pub fn start_project_under(
        &mut self,
        name: &str,
        parent: ProjectId,
        lead: Option<PersonId>,
    ) -> (ProjectId, Place) {
        let owner = self.owner;
        self.start_project_under_with_board(name, parent, lead, vec![owner])
    }

    fn start_project_under_with_board(
        &mut self,
        name: &str,
        parent: ProjectId,
        lead: Option<PersonId>,
        board: Vec<PersonId>,
    ) -> (ProjectId, Place) {
        let owner = self.owner;
        let project = NewCard {
            name: name.into(),
            goal: None,
            lead,
            board,
            members: lead.into_iter().collect(),
            parents: vec![parent],
            world: vault_place().world,
            slice: Slice::default(),
        };
        let proposal = CardProposal {
            card: project,
            shown_to: owner,
        };
        let proposed: CardId = self.read(OWNER, PROPOSE, &proposal);
        let birth = birth_of(&card(&self.rows(), proposed).unwrap());
        let start = StartInput {
            card: proposed,
            signed: Some(self.sign_revision(birth)),
        };
        let started: Started = self.read(OWNER, START, &start);
        let read = core_project::read::read_in_force(&self.rows(), started.project);
        (started.project, read.unwrap().place)
    }
}
