//! Owner-side framing and signing for starting a child or nested subproject with a real Scope home
//! room, naming the root project's lead, and changing a standing project's members or lead.
//!
//! Nothing here writes to the store or bypasses the Gate: this module only reads the vault's
//! current snapshot, validates the requested frame, and signs Project's structured `Revision` with
//! this machine's local Owner signing key in Project's existing signature format. The caller still
//! submits the resulting `args_raw` to `project.start` or `project.revise` through `Gate::call`.

use crate::Gate;
use crate::core_body::part_a::project::{Revised, StartInput};
use core_base::fingerprint::Id;
use core_base::register::Refusal;
use core_people::{PersonId, PersonKind, SignerSeen, whom_signer_proves};
use core_project::moves::{
    CardState, birth_of_with_home_room, card, draft_change, project_of_card, scope_home_room_of,
};
use core_project::read::{history, read_in_force, root_project};
use core_project::revision::place_of;
pub use core_project::{CardId, ProjectId};
use core_project::{RevisionKind, Seats, SignedRevision, normalized, words};
use core_rows::scope::{Axis, Moment, Place};
use core_rows::store::View;
use core_secret::KeyHandle;
use std::collections::BTreeSet;

/// A closed change of a standing project's seats: members added, members removed, and/or the lead
/// named. Closed by type: it cannot touch the board, parents, goal, slice, home room, or place,
/// and cannot name nobody or both add and remove the same person.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SeatChange {
    project: ProjectId,
    add_members: BTreeSet<PersonId>,
    remove_members: BTreeSet<PersonId>,
    lead: Option<PersonId>,
}

impl SeatChange {
    /// Builds a validated seat change for `project`. Refuses a change that names nobody
    /// (`project.no_change`) or that both adds and removes the same person (`project.malformed`).
    pub fn new(
        project: ProjectId,
        add_members: impl IntoIterator<Item = PersonId>,
        remove_members: impl IntoIterator<Item = PersonId>,
        lead: Option<PersonId>,
    ) -> Result<Self, Refusal> {
        let add_members: BTreeSet<PersonId> = add_members.into_iter().collect();
        let remove_members: BTreeSet<PersonId> = remove_members.into_iter().collect();
        if add_members.is_empty() && remove_members.is_empty() && lead.is_none() {
            return Err(Refusal::new(
                words::NO_CHANGE,
                "a seat change must name at least one member to add, member to remove, or lead",
            ));
        }
        if add_members.iter().any(|p| remove_members.contains(p)) {
            return Err(Refusal::new(
                words::MALFORMED,
                "a person cannot be both added to and removed from members in one change",
            ));
        }
        Ok(Self {
            project,
            add_members,
            remove_members,
            lead,
        })
    }

    pub fn project(&self) -> ProjectId {
        self.project
    }

    pub fn add_members(&self) -> &BTreeSet<PersonId> {
        &self.add_members
    }

    pub fn remove_members(&self) -> &BTreeSet<PersonId> {
        &self.remove_members
    }

    pub fn lead(&self) -> Option<PersonId> {
        self.lead
    }

    /// People the change places into a seat (`add_members` and `lead`), who must be in the vault.
    fn incoming_people(&self) -> impl Iterator<Item = PersonId> + '_ {
        self.add_members.iter().copied().chain(self.lead)
    }

    /// People named in `remove_members` who are not currently in `before.members`. A put-out
    /// member seated now may be removed; anyone else named in `remove_members` must be in the
    /// vault.
    fn unseated_removals<'a>(&'a self, before: &'a Seats) -> impl Iterator<Item = PersonId> + 'a {
        self.remove_members
            .iter()
            .copied()
            .filter(|person| !before.members.contains(person))
    }
}

/// What the Owner host command `project-frame` asks for.
/// Closed by type: arbitrary bytes cannot be passed in for signing, and IDs cannot be swapped.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CompanyFrameRequest {
    /// Root project id and default vault place. No signing, no writes.
    Root,
    /// Child or nested subproject id, projected project place, and signed `project.start` input
    /// for `card`.
    Card(CardId),
    /// Root project id, root place, and signed `project.revise` input naming `lead` on the root.
    Lead(PersonId),
    /// Standing project id, its place in force, and signed `project.revise` input changing its
    /// seats (members added, members removed, and/or lead named).
    Seats(SeatChange),
}

/// Framed project identity, place, and (when signing) postcard-encoded input bytes for the named
/// existing verb (`project.start` or `project.revise`). Never carries any key material.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CompanyFrame {
    pub project: ProjectId,
    pub place: Place,
    pub args_raw: Option<Vec<u8>>,
}

impl Gate {
    /// Reads the root frame (`Root`), or frames and signs a child or nested subproject birth
    /// (`Card`), root lead revision (`Lead`), or standing project seat change (`Seats`) using this
    /// machine's local Owner signing key. Makes no writes.
    pub fn company_frame(
        &self,
        request: CompanyFrameRequest,
        at: Moment,
    ) -> Result<CompanyFrame, Refusal> {
        self.serves()?;
        let view = self.store.snapshot();
        let root = root_project(&view)
            .ok_or_else(|| Refusal::new(words::UNKNOWN_PROJECT, "the vault has no root project"))?;
        let root_in_force = read_in_force(&view, root).ok_or_else(|| {
            Refusal::new(
                words::UNKNOWN_PROJECT,
                "no state in force of the root project",
            )
        })?;
        let root_place = root_in_force.place;

        match request {
            CompanyFrameRequest::Root => Ok(CompanyFrame {
                project: root,
                place: root_place,
                args_raw: None,
            }),
            CompanyFrameRequest::Card(card_id) => {
                let (key, signer) = self.local_owner_signer()?;
                let row = card(&view, card_id)
                    .ok_or_else(|| Refusal::new(words::CARD_MISSING, "no such card"))?;
                if row.state == CardState::Dismissed {
                    return Err(Refusal::new(words::CARD_CLOSED, "the card was dismissed"));
                }
                if row.shown_to != signer {
                    return Err(Refusal::new(
                        words::NOT_SHOWN_TO,
                        "only the person the card was shown to frames its birth",
                    ));
                }
                let project = project_of_card(row.card);
                validate_card_parents(&view, project, &row.proposed.parents, root_place.world)?;
                if row.proposed.world != root_place.world {
                    return Err(Refusal::new(
                        words::PLACE_FIXED,
                        "the card's world must be the root project's world",
                    ));
                }
                let seated = row
                    .proposed
                    .lead
                    .iter()
                    .chain(row.proposed.board.iter())
                    .chain(row.proposed.members.iter());
                for person in seated {
                    if !self.folded.people.is_in(person) {
                        return Err(Refusal::new(
                            words::NOT_IN_VAULT,
                            "a seat names someone who is not in the vault",
                        ));
                    }
                }
                let place = Place {
                    project: Axis::One(project.0),
                    ..root_place
                };
                if place != place_of(project, row.proposed.world) {
                    return Err(Refusal::new(
                        words::PLACE_FIXED,
                        "the projected child place does not match the project's place",
                    ));
                }
                let home_room = scope_home_room_of(&row, signer);
                if let CardState::Confirmed(confirmed_project) = row.state {
                    let existing_home = read_in_force(&view, confirmed_project)
                        .map(|f| f.home_room)
                        .or_else(|| {
                            history(&view, confirmed_project)
                                .into_iter()
                                .find(|r| r.body.kind == RevisionKind::Birth)
                                .map(|r| r.body.home_room)
                        });
                    if confirmed_project != project || existing_home != Some(home_room) {
                        return Err(Refusal::new(
                            words::HOME_ROOM_FIXED,
                            "the card was already confirmed with another home room",
                        ));
                    }
                }
                let body = birth_of_with_home_room(&row, home_room);
                let signed =
                    SignedRevision::sign(body, signer, &self.keystore, &key).ok_or_else(|| {
                        Refusal::new(
                            crate::words::NO_KEY_HERE,
                            "the local signing key could not sign the birth revision",
                        )
                    })?;
                let input = StartInput {
                    card: card_id,
                    signed: Some(signed),
                };
                let args_raw = postcard::to_allocvec(&input).expect("StartInput encodes");
                Ok(CompanyFrame {
                    project,
                    place,
                    args_raw: Some(args_raw),
                })
            }
            CompanyFrameRequest::Lead(lead) => {
                let (key, signer) = self.local_owner_signer()?;
                if !self.folded.people.is_in(&lead) {
                    return Err(Refusal::new(
                        words::NOT_IN_VAULT,
                        "the named root lead is not a person in the vault",
                    ));
                }
                let mut body = draft_change(&view, root, at)?;
                body.seats.lead = Some(lead);
                body.seats = normalized(&body.seats);
                let signed =
                    SignedRevision::sign(body, signer, &self.keystore, &key).ok_or_else(|| {
                        Refusal::new(
                            crate::words::NO_KEY_HERE,
                            "the local signing key could not sign the root revision",
                        )
                    })?;
                let input = Revised::Signed(signed);
                let args_raw = postcard::to_allocvec(&input).expect("Revised encodes");
                Ok(CompanyFrame {
                    project: root,
                    place: root_place,
                    args_raw: Some(args_raw),
                })
            }
            CompanyFrameRequest::Seats(change) => self.frame_seats(&view, change, at),
        }
    }

    fn frame_seats(
        &self,
        view: &dyn View,
        change: SeatChange,
        at: Moment,
    ) -> Result<CompanyFrame, Refusal> {
        let (key, signer) = self.local_owner_signer()?;
        self.require_all_in_vault(
            change.incoming_people(),
            "a named person is not in the vault",
        )?;
        let mut body = draft_change(view, change.project(), at)?;
        let before_seats = normalized(&body.seats);
        self.require_all_in_vault(
            change.unseated_removals(&before_seats),
            "a named person is not in the vault",
        )?;
        body.seats
            .members
            .retain(|member| !change.remove_members().contains(member));
        body.seats
            .members
            .extend(change.add_members().iter().copied());
        if let Some(lead) = change.lead() {
            body.seats.lead = Some(lead);
        }
        body.seats = normalized(&body.seats);
        if body.seats == before_seats {
            return Err(Refusal::new(
                words::NO_CHANGE,
                "the requested seat change makes no difference to the project's seats",
            ));
        }
        let seated = body
            .seats
            .lead
            .iter()
            .chain(body.seats.board.iter())
            .chain(body.seats.members.iter())
            .copied();
        self.require_all_in_vault(seated, "a seat names someone who is not in the vault")?;
        let place = body.place;
        let signed = SignedRevision::sign(body, signer, &self.keystore, &key).ok_or_else(|| {
            Refusal::new(
                crate::words::NO_KEY_HERE,
                "the local signing key could not sign the project revision",
            )
        })?;
        let args_raw = postcard::to_allocvec(&Revised::Signed(signed)).expect("Revised encodes");
        Ok(CompanyFrame {
            project: change.project(),
            place,
            args_raw: Some(args_raw),
        })
    }

    fn require_all_in_vault(
        &self,
        people: impl IntoIterator<Item = PersonId>,
        why: &'static str,
    ) -> Result<(), Refusal> {
        if people
            .into_iter()
            .all(|person| self.folded.people.is_in(&person))
        {
            Ok(())
        } else {
            Err(Refusal::new(words::NOT_IN_VAULT, why))
        }
    }

    fn local_owner_signer(&self) -> Result<(KeyHandle, PersonId), Refusal> {
        if !self.folded.rooted {
            return Err(Refusal::new(
                crate::words::NO_KEY_HERE,
                "the vault is not rooted; no local Owner signing key is in force",
            ));
        }
        let key = self.signing_key.ok_or_else(|| {
            Refusal::new(
                crate::words::NO_KEY_HERE,
                "this machine holds no signing key",
            )
        })?;
        let public = self.keystore.public(&key).ok_or_else(|| {
            Refusal::new(
                crate::words::NO_KEY_HERE,
                "this machine's signing key is not in its keystore",
            )
        })?;
        let signer = whom_signer_proves(
            &self.folded.people,
            &self.folded.rooting(),
            &SignerSeen::key_now(public),
        )
        .map(|p| p.person)
        .ok_or_else(|| {
            Refusal::new(
                words::KEY_NOT_SIGNERS,
                "this machine's signing key does not speak for a person of the vault",
            )
        })?;
        if !self.folded.owners().contains(&signer) {
            return Err(Refusal::new(
                core_scope::words::NOT_THE_OWNER,
                "this machine's signing key does not speak for an Owner of the vault",
            ));
        }
        if self.folded.people.kind(&signer) != Some(PersonKind::Human) {
            return Err(Refusal::new(
                words::AGENT_NEVER_CONFIRMS,
                "only a human Owner signs a project frame on the Owner's side",
            ));
        }
        Ok((key, signer))
    }
}

fn validate_card_parents(
    view: &dyn View,
    project: ProjectId,
    parents: &[ProjectId],
    root_world: Id,
) -> Result<(), Refusal> {
    if parents.is_empty() {
        return Err(Refusal::new(
            words::NO_PARENT,
            "a project other than the vault sits inside at least one parent",
        ));
    }
    for &parent in parents {
        if parent == project {
            return Err(Refusal::new(
                words::WRONG_PROJECT,
                "a project cannot be its own parent",
            ));
        }
        let parent_in_force = read_in_force(view, parent).ok_or_else(|| {
            Refusal::new(
                words::UNKNOWN_PROJECT,
                "the card names an unknown parent project",
            )
        })?;
        if parent_in_force.place.world != root_world {
            return Err(Refusal::new(
                words::PLACE_FIXED,
                "a parent project must sit in the root project's world",
            ));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core_body::part_a::project::{CardProposal, Nothing, Started};
    use crate::core_body::part_a::scope::{LinkRoomProject, ScopeRoom};
    use crate::core_body::part_b::people::{InvitationArgs, InviteArgs, Invited};
    use crate::open::{OpenArgs, Start, StoreAt, vault_place};
    use crate::walk::bench::{at, done_as};
    use crate::{CallAnswer, CallId, CallReq};
    use CompanyFrameRequest::{Card, Lead, Root, Seats as SeatsRequest};
    use core_base::register::Name;
    use core_pack_api::{ActInput, PlaceFrom};
    use core_people::Presented;
    use core_project::Slice;
    use core_project::moves::NewCard;
    use core_rows::store::{Batch, Change, Draft, Expected, RowKey, Stamp};
    use core_scope::room::RoomRoster;
    use core_secret::Keystore;
    use serde::{Serialize, de::DeserializeOwned};

    fn open_at(store: StoreAt, keys: Keystore, start: Start) -> Gate {
        OpenArgs::new(store, keys, at(1000))
            .start(start)
            .first_person("Ann")
            .open()
            .unwrap()
    }

    fn frame(gate: &Gate, ms: u64, request: CompanyFrameRequest) -> Result<CompanyFrame, Refusal> {
        let before = gate.seq();
        let result = gate.company_frame(request, Moment(ms));
        assert_eq!(gate.seq(), before, "framing must never write");
        result
    }

    fn rooted() -> (Gate, PersonId, CompanyFrame) {
        let gate = open_at(StoreAt::InMemory, Keystore::in_memory(), Start::OwnersKey);
        let owner = gate.first_person().unwrap();
        let root = frame(&gate, 2000, Root).unwrap();
        (gate, owner, root)
    }

    fn raw(
        gate: &mut Gate,
        ms: u64,
        verb: &'static str,
        place: Place,
        args: Vec<u8>,
    ) -> CallAnswer {
        let call = CallId::of(&[verb.as_bytes(), &ms.to_le_bytes()]);
        let verb = Name::new(verb);
        let presented = if gate.folded.rooted {
            gate.present_signing_key(call, at(ms)).unwrap()
        } else {
            Presented::OneMachine
        };
        let placed = gate
            .verbs
            .get(&verb)
            .is_some_and(|v| v.entry.decl.place == PlaceFrom::Input);
        let input = ActInput {
            args,
            place: placed.then_some(place),
            ..Default::default()
        }
        .encode();
        gate.call(
            CallReq {
                call,
                verb,
                input,
                presented,
                for_whom: None,
                place,
            },
            at(ms),
        )
    }

    fn call<T: DeserializeOwned>(
        gate: &mut Gate,
        ms: u64,
        verb: &'static str,
        place: Place,
        args: &impl Serialize,
    ) -> T {
        done_as(raw(
            gate,
            ms,
            verb,
            place,
            postcard::to_allocvec(args).unwrap(),
        ))
    }

    fn refused(answer: CallAnswer, word: &str) {
        let CallAnswer::Refused { refusal, .. } = answer else {
            panic!("expected {word}, got {answer:?}")
        };
        assert_eq!(refusal.word.as_str(), word);
    }

    fn agent(gate: &mut Gate, label: &str, ms: u64) -> PersonId {
        let invite = InviteArgs {
            kind: PersonKind::Agent,
            label: label.into(),
            lasts: 86_400_000,
            by_link: false,
            asks_account: false,
        };
        let invited: Invited = call(gate, ms, "people.invite", vault_place(), &invite);
        let accept = InvitationArgs {
            invitation: invited.invitation,
        };
        let person: PersonId = call(gate, ms + 10, "people.accept", vault_place(), &accept);
        assert_eq!(person, invited.person);
        person
    }

    fn child(
        parent: &CompanyFrame,
        owner: PersonId,
        lead: Option<PersonId>,
        name: &str,
    ) -> NewCard {
        let mut members = vec![owner];
        members.extend(lead);
        NewCard {
            name: name.into(),
            goal: None,
            lead,
            board: vec![owner],
            members,
            parents: vec![parent.project],
            world: parent.place.world,
            slice: Slice::default(),
        }
    }

    struct Birth {
        card: CardId,
        frame: CompanyFrame,
    }

    impl Birth {
        fn propose(g: &mut Gate, card: NewCard, ms: u64) -> Self {
            let proposal = CardProposal {
                card,
                shown_to: g.first_person().unwrap(),
            };
            let card = call(g, ms, "project.propose", vault_place(), &proposal);
            let frame = frame(g, ms + 10, Card(card)).unwrap();
            assert_eq!(
                frame.place,
                Place {
                    project: Axis::One(frame.project.0),
                    ..vault_place()
                }
            );
            Self { card, frame }
        }

        fn start(&self, g: &mut Gate, ms: u64) -> Started {
            let args = self.frame.args_raw.clone().unwrap();
            let started: Started = done_as(raw(g, ms, "project.start", vault_place(), args));
            assert_eq!(started.project, self.frame.project);
            let row = card(&g.store.snapshot(), self.card).unwrap();
            assert_eq!(
                started.home_room,
                scope_home_room_of(&row, g.first_person().unwrap())
            );
            assert_ne!(
                started.home_room,
                core_project::revision::home_room_of(started.project)
            );
            started
        }

        fn check_replay(&self, g: &mut Gate, started: Started, count: usize, ms: u64) {
            assert_eq!(self.start(g, ms), started);
            let again = frame(g, ms + 10, Card(self.card)).unwrap();
            assert_eq!(again.project, self.frame.project);
            assert_eq!(again.place, self.frame.place);
            let repeated: Started = done_as(raw(
                g,
                ms + 20,
                "project.start",
                vault_place(),
                again.args_raw.unwrap(),
            ));
            assert_eq!(repeated, started);
            assert_eq!(g.folded.scope.rooms.len(), count);
            assert_eq!(
                g.store.snapshot().scan(&core_scope::TABLE_ROOM, b"").len(),
                count
            );
        }
    }

    fn seats(g: &mut Gate, project: ProjectId, ms: u64) -> Seats {
        call::<Option<Seats>>(g, ms, "project.read_seats", vault_place(), &project).unwrap()
    }

    fn check_child(
        g: &mut Gate,
        started: &Started,
        lead: PersonId,
        parent: ProjectId,
        place: Place,
        count: usize,
        ms: u64,
    ) {
        let seats = seats(g, started.project, ms);
        assert_eq!(seats.lead, Some(lead));
        assert_eq!(seats.parents, [parent]);
        let rooms: Vec<ScopeRoom> = call(g, ms + 10, "scope.read_rooms", vault_place(), &Nothing);
        assert_eq!(rooms.len(), count);
        assert!(
            rooms
                .iter()
                .any(|r| r.room == started.home_room && r.place == place)
        );
    }

    fn link(g: &mut Gate, started: &Started, place: Place, ms: u64) {
        let pair = LinkRoomProject {
            room: started.home_room,
            project: started.project.0,
        };
        let linked: LinkRoomProject = call(g, ms, "scope.link_room_project", place, &pair);
        assert_eq!(linked, pair);
    }

    #[test]
    fn child_start_creates_real_scope_home_and_repeated_confirm_keeps_one_room() {
        let (mut g, owner, root) = rooted();
        assert_eq!(root.place, vault_place());
        assert_eq!(root.args_raw, None);
        let lead = agent(&mut g, "child-lead", 2100);
        let birth = Birth::propose(&mut g, child(&root, owner, Some(lead), "atelier"), 2200);
        let place = birth.frame.place;
        refused(
            raw(&mut g, 2260, "scope.make_room", place, Vec::new()),
            "project.unknown_project",
        );
        let started = birth.start(&mut g, 2300);
        check_child(&mut g, &started, lead, root.project, place, 1, 2310);
        link(&mut g, &started, place, 2330);
        refused(
            raw(&mut g, 2340, "scope.make_room", place, Vec::new()),
            "scope.place_has_a_room",
        );
        birth.check_replay(&mut g, started, 1, 2350);
    }

    #[test]
    fn reopening_preserves_real_room_child_seats_and_root_lead() {
        let data = tempfile::tempdir().unwrap();
        let keys = tempfile::tempdir().unwrap();
        let open = |start| {
            open_at(
                StoreAt::Folder(data.path().join("vault")),
                Keystore::open(keys.path()).unwrap(),
                start,
            )
        };
        let mut gate = open(Start::OwnersKey);
        let owner = gate.first_person().unwrap();
        let root = frame(&gate, 2000, Root).unwrap();
        let child_lead = agent(&mut gate, "child-lead", 2100);
        let root_lead = agent(&mut gate, "root-lead", 2200);
        let birth = Birth::propose(
            &mut gate,
            child(&root, owner, Some(child_lead), "studio"),
            2300,
        );
        let started = birth.start(&mut gate, 2400);
        let place = birth.frame.place;
        link(&mut gate, &started, place, 2410);
        let revision = frame(&gate, 2420, Lead(root_lead)).unwrap();
        let _: core_project::RevisionId = done_as(raw(
            &mut gate,
            2430,
            "project.revise",
            revision.place,
            revision.args_raw.unwrap(),
        ));
        drop(gate);

        let mut g = open(Start::NoRootYet);
        assert_eq!(g.first_person(), Some(owner));
        assert!(g.folded.rooted);
        assert_eq!(g.folded.scope.rooms.len(), 1);
        let snapshot = g.store.snapshot();
        let row = snapshot
            .get(&RowKey::by_id(core_scope::TABLE_ROOM, started.home_room))
            .unwrap();
        let room = RoomRoster::from_bytes(&row.body).unwrap();
        assert_eq!(room.room(), started.home_room);
        assert_eq!(*room.place(), place);
        assert_eq!(
            core_scope::room::linked_project(&snapshot, started.home_room),
            Some(started.project.0)
        );
        check_child(&mut g, &started, child_lead, root.project, place, 1, 3000);
        let lead: Option<PersonId> = call(
            &mut g,
            3020,
            "project.read_root_lead",
            vault_place(),
            &Nothing,
        );
        assert_eq!(lead, Some(root_lead));
        let root = seats(&mut g, root.project, 3030);
        assert_eq!(root.lead, Some(root_lead));
        assert!(root.board.contains(&owner));
    }

    #[test]
    fn seats_frame_requires_rooted_owner_signer_and_preserves_other_fields() {
        let mut unrooted = open_at(StoreAt::InMemory, Keystore::in_memory(), Start::NoRootYet);
        let root = frame(&unrooted, 2000, Root).unwrap();
        let member = agent(&mut unrooted, "unrooted-member", 2100);
        let change = SeatChange::new(root.project, [member], [], None).unwrap();
        assert_eq!(
            frame(&unrooted, 2200, SeatsRequest(change))
                .unwrap_err()
                .word,
            crate::words::NO_KEY_HERE
        );
        let (mut g, owner, root) = rooted();
        let lead = agent(&mut g, "child-lead", 2100);
        let mate = agent(&mut g, "board-mate", 2150);
        let newcomer = agent(&mut g, "newcomer", 2200);
        let goal = Some(core_project::GoalRecord {
            goal: "tend the orchard".into(),
            why: Some("keep the trees healthy".into()),
        });
        let mut card = child(&root, owner, Some(lead), "orchard");
        card.goal = goal.clone();
        card.board.push(mate);
        let birth = Birth::propose(&mut g, card, 2250);
        let started = birth.start(&mut g, 2350);
        let change = SeatsRequest(SeatChange::new(started.project, [newcomer], [], None).unwrap());
        let key = g.signing_key.take();
        assert_eq!(
            frame(&g, 2400, change.clone()).unwrap_err().word,
            crate::words::NO_KEY_HERE
        );
        g.signing_key = Some(g.keystore.generate());
        assert_eq!(
            frame(&g, 2410, change.clone()).unwrap_err().word,
            words::KEY_NOT_SIGNERS
        );
        g.signing_key = key;
        let result = frame(&g, 2420, change).unwrap();
        assert_eq!(result.project, started.project);
        assert_eq!(result.place, birth.frame.place);
        let Revised::Signed(signed) = postcard::from_bytes(&result.args_raw.unwrap()).unwrap()
        else {
            panic!("missing signature")
        };
        assert_eq!(signed.signer, owner);
        assert_eq!(signed.body.project, started.project);
        assert_eq!(signed.body.goal, goal);
        assert_eq!(signed.body.home_room, started.home_room);
        assert_eq!(signed.body.place, birth.frame.place);
        assert_eq!(signed.body.slice, Slice::default());
        assert_eq!(signed.body.seats.lead, Some(lead));
        assert_eq!(signed.body.seats.parents, [root.project]);
        let mut board = [owner, mate];
        board.sort();
        assert_eq!(signed.body.seats.board, board);
        let mut members = [owner, lead, newcomer];
        members.sort();
        assert_eq!(signed.body.seats.members, members);
    }

    #[test]
    fn nested_subproject_card_frames_and_starts_with_parent_chain_and_real_room() {
        let (mut g, owner, root) = rooted();
        let lead = agent(&mut g, "parent-lead", 2100);
        let sub_lead = agent(&mut g, "sub-lead", 2150);
        let parent = Birth::propose(&mut g, child(&root, owner, Some(lead), "division"), 2200);
        let first = parent.start(&mut g, 2300);
        let sub = Birth::propose(
            &mut g,
            child(&parent.frame, owner, Some(sub_lead), "squad"),
            2400,
        );
        let started = sub.start(&mut g, 2500);
        let place = sub.frame.place;
        check_child(&mut g, &started, sub_lead, first.project, place, 2, 2510);
        link(&mut g, &started, place, 2530);
        let chain: core_scope::ParentChain = call(
            &mut g,
            2540,
            "project.read_parent_chain",
            place,
            &started.project,
        );
        assert_eq!(
            chain.ancestors,
            [(0, place), (1, parent.frame.place), (2, root.place)]
        );
        let children: Vec<core_project::ProjectSeen> = call(
            &mut g,
            2550,
            "project.read_children",
            parent.frame.place,
            &first.project,
        );
        assert_eq!(children.len(), 1);
        assert_eq!(children[0].project, started.project);
        assert_eq!(children[0].name.as_deref(), Some("squad"));
        assert_eq!(children[0].lead, Some(sub_lead));
        assert_eq!(children[0].home_room, started.home_room);
        sub.check_replay(&mut g, started, 2, 2560);
    }

    // Malformed historical cards cannot be proposed through the public door.
    fn inject(
        g: &mut Gate,
        key: RowKey,
        kind: Name,
        place: Place,
        row: &impl Serialize,
        basis: Id,
        ms: u64,
    ) {
        let draft = Draft::of(key.clone(), kind, place, row);
        let batch = Batch::new().expect(key, Expected::Absent).put(draft);
        let stamp = Stamp {
            who: g.first_person().unwrap().0,
            when: Moment(ms),
            basis,
            machine: g.machine,
        };
        g.writer
            .handle
            .apply(Change::from_batch(batch, &stamp))
            .unwrap();
    }

    #[test]
    fn card_frame_refuses_unknown_or_empty_parent() {
        let (mut g, owner, root) = rooted();
        let mut narrow = child(&root, owner, None, "narrow-parent");
        narrow.slice.powers = Some([core_decls::grant::powers::READ].into());
        let parent = Birth::propose(&mut g, narrow, 2100);
        parent.start(&mut g, 2120);
        let mut wide = child(&parent.frame, owner, None, "wide-grandchild");
        wide.slice.powers = Some(
            [
                core_decls::grant::powers::READ,
                core_decls::grant::powers::WORK,
            ]
            .into(),
        );
        let wide = Birth::propose(&mut g, wide, 2130);
        refused(
            raw(
                &mut g,
                2150,
                "project.start",
                vault_place(),
                wide.frame.args_raw.unwrap(),
            ),
            words::SLICE_WIDER.as_str(),
        );
        assert!(read_in_force(&g.store.snapshot(), wide.frame.project).is_none());
        assert_eq!(g.folded.scope.rooms.len(), 1);

        let other_world = Id::of(
            core_base::fingerprint::Purpose::new("test.world"),
            &[b"other"],
        );
        let foreign = ProjectId::of(&[b"foreign-world-parent"]);
        let place = place_of(foreign, other_world);
        let foreign_parent = core_project::InForce {
            project: foreign,
            state: core_project::ProjectState::Started,
            head: None,
            seats: Seats {
                lead: None,
                board: vec![owner],
                members: vec![owner],
                parents: vec![root.project],
            },
            goal: None,
            home_room: core_project::revision::home_room_of(foreign),
            place,
            slice: Slice::default(),
            fork: None,
            folded: core_project::revision::folded_digest(&BTreeSet::new()),
            quarantined: Vec::new(),
            held_aside: Vec::new(),
        };
        inject(
            &mut g,
            core_project::read::in_force_key(foreign),
            core_project::KIND_IN_FORCE,
            place,
            &foreign_parent,
            foreign.0,
            2200,
        );
        let self_id = CardId::of(&[b"self-parent"]);
        let unknown = ProjectId::of(&[b"no-such-parent"]);
        for (ms, card_id, name, parents, error) in [
            (
                2210,
                CardId::of(&[b"empty-parents"]),
                "orphan",
                vec![],
                words::NO_PARENT,
            ),
            (
                2230,
                CardId::of(&[b"unknown-parent"]),
                "ghost-child",
                vec![unknown],
                words::UNKNOWN_PROJECT,
            ),
            (
                2250,
                self_id,
                "self-loop",
                vec![project_of_card(self_id)],
                words::WRONG_PROJECT,
            ),
            (
                2270,
                CardId::of(&[b"foreign-parent-card"]),
                "cross-world-child",
                vec![foreign],
                words::PLACE_FIXED,
            ),
        ] {
            let mut proposed = child(&root, owner, None, name);
            proposed.parents = parents;
            let stored = core_project::moves::Card {
                card: card_id,
                shown_to: owner,
                proposer: owner,
                proposed,
                at: Moment(ms),
                state: CardState::Open,
            };
            let key = RowKey::by_id(core_project::TABLE_CARD, card_id.0);
            let place = place_of(project_of_card(card_id), root.place.world);
            inject(
                &mut g,
                key,
                core_project::KIND_CARD,
                place,
                &stored,
                card_id.0,
                ms,
            );
            assert_eq!(
                frame(&g, ms + 10, Card(card_id)).unwrap_err().word,
                error,
                "{name}"
            );
        }
    }
}
