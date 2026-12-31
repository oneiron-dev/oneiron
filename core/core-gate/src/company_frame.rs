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
    use crate::{CallAnswer, CallId, CallReq, Ports, Times};
    use core_base::register::Name;
    use core_pack_api::{ActInput, PlaceFrom};
    use core_people::Presented;
    use core_project::Slice;
    use core_project::moves::NewCard;
    use core_scope::room::RoomRoster;
    use core_secret::Keystore;
    use serde::Serialize;
    use serde::de::DeserializeOwned;

    fn at(ms: u64) -> Times {
        Times {
            recording: Moment(ms),
            authority: Moment(ms),
        }
    }

    fn open_at(data: StoreAt, keystore: Keystore, start: Start) -> Gate {
        Gate::open(OpenArgs {
            store: data,
            keystore,
            compiled: Vec::new(),
            bodies: Vec::new(),
            ports: Ports::default(),
            start,
            first_person: "Ann".to_string(),
            times: at(1_000),
        })
        .expect("vault opens")
    }

    fn open_rooted() -> Gate {
        open_at(StoreAt::InMemory, Keystore::in_memory(), Start::OwnersKey)
    }

    fn frame_input(gate: &Gate, verb: &str, args: Vec<u8>, place: Place) -> Vec<u8> {
        let name = Name::parse(verb).expect("verb name");
        let place_from_input = gate
            .verbs
            .get(&name)
            .is_some_and(|e| e.entry.decl.place == PlaceFrom::Input);
        ActInput {
            place: place_from_input.then_some(place),
            args,
            ..ActInput::default()
        }
        .encode()
    }

    fn call_raw(
        gate: &mut Gate,
        call_name: &str,
        verb: &str,
        args: Vec<u8>,
        place: Place,
        t: Times,
    ) -> CallAnswer {
        let call = CallId::of(&[call_name.as_bytes()]);
        let presented = if gate.folded.rooted {
            gate.present_signing_key(call, t)
                .expect("owner signing key")
        } else {
            Presented::OneMachine
        };
        let input = frame_input(gate, verb, args, place);
        gate.call(
            CallReq {
                call,
                verb: Name::parse(verb).expect("verb"),
                input,
                presented,
                for_whom: None,
                place,
            },
            t,
        )
    }

    fn call_owner<T: DeserializeOwned>(
        gate: &mut Gate,
        call_name: &str,
        verb: &str,
        args: &impl Serialize,
        place: Place,
        t: Times,
    ) -> T {
        let bytes = postcard::to_allocvec(args).expect("args encode");
        match call_raw(gate, call_name, verb, bytes, place, t) {
            CallAnswer::Done { output, .. } => {
                postcard::from_bytes(&output).expect("output decodes")
            }
            other => panic!("{verb} ({call_name}) expected Done, got {other:?}"),
        }
    }

    fn call_owner_raw<T: DeserializeOwned>(
        gate: &mut Gate,
        call_name: &str,
        verb: &str,
        args_raw: Vec<u8>,
        place: Place,
        t: Times,
    ) -> T {
        match call_raw(gate, call_name, verb, args_raw, place, t) {
            CallAnswer::Done { output, .. } => {
                postcard::from_bytes(&output).expect("output decodes")
            }
            other => panic!("{verb} ({call_name}) expected Done, got {other:?}"),
        }
    }

    fn expect_refused(answer: CallAnswer, word: &str) {
        match answer {
            CallAnswer::Refused { refusal, .. } => {
                assert_eq!(refusal.word.as_str(), word, "unexpected refusal: {refusal}");
            }
            other => panic!("expected Refused({word}), got {other:?}"),
        }
    }

    fn admit_agent(gate: &mut Gate, label: &str, ms: u64) -> PersonId {
        let invite = InviteArgs {
            kind: PersonKind::Agent,
            label: label.to_string(),
            lasts: 86_400_000,
            by_link: false,
            asks_account: false,
        };
        let invited: Invited = call_owner(
            gate,
            &format!("invite-{label}"),
            "people.invite",
            &invite,
            vault_place(),
            at(ms),
        );
        let accept = InvitationArgs {
            invitation: invited.invitation,
        };
        let _: PersonId = call_owner(
            gate,
            &format!("accept-{label}"),
            "people.accept",
            &accept,
            vault_place(),
            at(ms + 10),
        );
        invited.person
    }

    fn propose_child(
        gate: &mut Gate,
        root: ProjectId,
        world: Id,
        owner: PersonId,
        lead: PersonId,
        name: &str,
        ms: u64,
    ) -> CardId {
        let proposal = CardProposal {
            card: NewCard {
                name: name.to_string(),
                goal: None,
                lead: Some(lead),
                board: vec![owner],
                members: vec![owner, lead],
                parents: vec![root],
                world,
                slice: Slice::default(),
            },
            shown_to: owner,
        };
        call_owner(
            gate,
            &format!("propose-{name}"),
            "project.propose",
            &proposal,
            vault_place(),
            at(ms),
        )
    }

    #[test]
    fn child_start_creates_real_scope_home_and_repeated_confirm_keeps_one_room() {
        let mut gate = open_rooted();
        let owner = gate.first_person().expect("owner");
        let seq_before = gate.seq();
        let root_frame = gate
            .company_frame(CompanyFrameRequest::Root, Moment(2_000))
            .expect("root frame");
        assert_eq!(root_frame.place, vault_place());
        assert_eq!(root_frame.args_raw, None);
        assert_eq!(gate.seq(), seq_before, "root frame makes no writes");

        let agent = admit_agent(&mut gate, "child-lead", 2_100);
        let card_id = propose_child(
            &mut gate,
            root_frame.project,
            root_frame.place.world,
            owner,
            agent,
            "atelier",
            2_200,
        );

        let seq_before_card = gate.seq();
        let frame = gate
            .company_frame(CompanyFrameRequest::Card(card_id), Moment(2_250))
            .expect("card frame");
        assert_eq!(gate.seq(), seq_before_card, "card frame makes no writes");
        assert_eq!(
            frame.place,
            Place {
                project: Axis::One(frame.project.0),
                ..root_frame.place
            }
        );
        let args_raw = frame.args_raw.expect("signed start args");

        // No client can make a room at the unstarted child project place yet.
        let before_start = call_raw(
            &mut gate,
            "make-room-before-start",
            "scope.make_room",
            Vec::new(),
            frame.place,
            at(2_260),
        );
        expect_refused(before_start, "project.unknown_project");

        // Start child project with the signed real Scope home binding.
        let started: Started = call_owner_raw(
            &mut gate,
            "start-child",
            "project.start",
            args_raw.clone(),
            vault_place(),
            at(2_300),
        );
        assert_eq!(started.project, frame.project);
        let card_row = card(&gate.store.snapshot(), card_id).expect("card");
        let expected_room = scope_home_room_of(&card_row, owner);
        assert_eq!(started.home_room, expected_room);
        assert_ne!(
            started.home_room,
            core_project::revision::home_room_of(started.project)
        );

        // Seats and default Owner scope.read_rooms see the child and its real room.
        let seats: Option<Seats> = call_owner(
            &mut gate,
            "read-child-seats",
            "project.read_seats",
            &started.project,
            vault_place(),
            at(2_310),
        );
        let seats = seats.expect("child seats");
        assert_eq!(seats.lead, Some(agent));
        assert_eq!(seats.parents, vec![root_frame.project]);

        let rooms: Vec<ScopeRoom> = call_owner(
            &mut gate,
            "read-rooms-default",
            "scope.read_rooms",
            &Nothing,
            vault_place(),
            at(2_320),
        );
        assert_eq!(rooms.len(), 1);
        assert_eq!(rooms[0].room, started.home_room);
        assert_eq!(rooms[0].place, frame.place);

        // Linking the real home room to the child project succeeds.
        let pair = LinkRoomProject {
            room: started.home_room,
            project: started.project.0,
        };
        let linked: LinkRoomProject = call_owner(
            &mut gate,
            "link-room",
            "scope.link_room_project",
            &pair,
            frame.place,
            at(2_330),
        );
        assert_eq!(linked, pair);

        // Making a second room at the child place is refused (one room per place).
        let second_room = call_raw(
            &mut gate,
            "make-room-after-start",
            "scope.make_room",
            Vec::new(),
            frame.place,
            at(2_340),
        );
        expect_refused(second_room, "scope.place_has_a_room");

        // Repeated confirmation (fresh call id) reports the exact same home and makes no second room.
        let repeated: Started = call_owner_raw(
            &mut gate,
            "start-child-again",
            "project.start",
            args_raw,
            vault_place(),
            at(2_350),
        );
        assert_eq!(repeated, started);
        let refra = gate
            .company_frame(CompanyFrameRequest::Card(card_id), Moment(2_360))
            .expect("re-frame confirmed card");
        let repeated2: Started = call_owner_raw(
            &mut gate,
            "start-child-again-2",
            "project.start",
            refra.args_raw.expect("args"),
            vault_place(),
            at(2_370),
        );
        assert_eq!(repeated2, started);
        assert_eq!(gate.folded.scope.rooms.len(), 1);
        assert_eq!(
            gate.store
                .snapshot()
                .scan(&core_scope::TABLE_ROOM, b"")
                .len(),
            1
        );
    }

    #[test]
    fn reopening_preserves_real_room_child_seats_and_root_lead() {
        let data_dir = tempfile::tempdir().expect("data dir");
        let keys_dir = tempfile::tempdir().expect("keys dir");
        let vault_path = data_dir.path().join("vault");

        let (root_id, child_id, child_place, home_room, child_lead, root_lead) = {
            let ks = Keystore::open(keys_dir.path()).expect("ks");
            let mut gate = open_at(StoreAt::Folder(vault_path.clone()), ks, Start::OwnersKey);
            let owner = gate.first_person().expect("owner");
            let root_frame = gate
                .company_frame(CompanyFrameRequest::Root, Moment(2_000))
                .expect("root");
            let child_lead = admit_agent(&mut gate, "child-lead", 2_100);
            let root_lead = admit_agent(&mut gate, "root-lead", 2_200);
            let card_id = propose_child(
                &mut gate,
                root_frame.project,
                root_frame.place.world,
                owner,
                child_lead,
                "studio",
                2_300,
            );
            let frame = gate
                .company_frame(CompanyFrameRequest::Card(card_id), Moment(2_350))
                .expect("card frame");
            let started: Started = call_owner_raw(
                &mut gate,
                "start-studio",
                "project.start",
                frame.args_raw.expect("args"),
                vault_place(),
                at(2_400),
            );
            let pair = LinkRoomProject {
                room: started.home_room,
                project: started.project.0,
            };
            let _: LinkRoomProject = call_owner(
                &mut gate,
                "link-studio",
                "scope.link_room_project",
                &pair,
                frame.place,
                at(2_410),
            );
            let lead_frame = gate
                .company_frame(CompanyFrameRequest::Lead(root_lead), Moment(2_420))
                .expect("lead frame");
            let _: core_project::RevisionId = call_owner_raw(
                &mut gate,
                "revise-root",
                "project.revise",
                lead_frame.args_raw.expect("lead args"),
                lead_frame.place,
                at(2_430),
            );
            (
                root_frame.project,
                started.project,
                frame.place,
                started.home_room,
                child_lead,
                root_lead,
            )
        };

        // Reopen the vault from disk: replay must preserve exactly one room, link, seats, and root lead.
        let ks = Keystore::open(keys_dir.path()).expect("ks reopen");
        let mut reopened = open_at(StoreAt::Folder(vault_path), ks, Start::NoRootYet);
        let owner = reopened.first_person().expect("owner");
        assert!(reopened.folded.rooted);
        assert_eq!(reopened.folded.scope.rooms.len(), 1);
        let stored_room = reopened
            .store
            .snapshot()
            .get(&core_rows::store::RowKey::by_id(
                core_scope::TABLE_ROOM,
                home_room,
            ))
            .expect("room row after reopen");
        let parsed = RoomRoster::from_bytes(&stored_room.body).expect("room decodes");
        assert_eq!(parsed.room(), home_room);
        assert_eq!(*parsed.place(), child_place);
        assert_eq!(
            core_scope::room::linked_project(&reopened.store.snapshot(), home_room),
            Some(child_id.0)
        );

        let rooms: Vec<ScopeRoom> = call_owner(
            &mut reopened,
            "rooms-after-reopen",
            "scope.read_rooms",
            &Nothing,
            vault_place(),
            at(3_000),
        );
        assert_eq!(rooms.len(), 1);
        assert_eq!(rooms[0].room, home_room);

        let seats: Seats = call_owner::<Option<Seats>>(
            &mut reopened,
            "child-seats-reopen",
            "project.read_seats",
            &child_id,
            vault_place(),
            at(3_010),
        )
        .expect("child seats");
        assert_eq!(seats.lead, Some(child_lead));
        assert_eq!(seats.parents, vec![root_id]);

        let got_root_lead: Option<PersonId> = call_owner(
            &mut reopened,
            "root-lead-reopen",
            "project.read_root_lead",
            &Nothing,
            vault_place(),
            at(3_020),
        );
        assert_eq!(got_root_lead, Some(root_lead));
        let root_seats: Seats = call_owner::<Option<Seats>>(
            &mut reopened,
            "root-seats-reopen",
            "project.read_seats",
            &root_id,
            vault_place(),
            at(3_030),
        )
        .expect("root seats");
        assert_eq!(root_seats.lead, Some(root_lead));
        assert!(root_seats.board.contains(&owner));
    }

    #[test]
    fn seats_frame_requires_rooted_owner_signer_and_preserves_other_fields() {
        let mut unrooted = open_at(StoreAt::InMemory, Keystore::in_memory(), Start::NoRootYet);
        let unrooted_root = unrooted
            .company_frame(CompanyFrameRequest::Root, Moment(2_000))
            .expect("root frame");
        let unrooted_agent = admit_agent(&mut unrooted, "unrooted-member", 2_100);
        let unrooted_change = SeatChange::new(unrooted_root.project, [unrooted_agent], [], None)
            .expect("valid seat change");
        let err = unrooted
            .company_frame(CompanyFrameRequest::Seats(unrooted_change), Moment(2_200))
            .unwrap_err();
        assert_eq!(err.word, crate::words::NO_KEY_HERE);

        let mut gate = open_rooted();
        let owner = gate.first_person().expect("owner");
        let root_frame = gate
            .company_frame(CompanyFrameRequest::Root, Moment(2_000))
            .expect("root frame");
        let lead = admit_agent(&mut gate, "child-lead", 2_100);
        let board_mate = admit_agent(&mut gate, "board-mate", 2_150);
        let newcomer = admit_agent(&mut gate, "newcomer", 2_200);
        let goal = Some(core_project::GoalRecord {
            goal: "tend the orchard".into(),
            why: Some("keep the trees healthy".into()),
        });
        let proposal = CardProposal {
            card: NewCard {
                name: "orchard".into(),
                goal: goal.clone(),
                lead: Some(lead),
                board: vec![owner, board_mate],
                members: vec![owner, lead],
                parents: vec![root_frame.project],
                world: root_frame.place.world,
                slice: Slice::default(),
            },
            shown_to: owner,
        };
        let card_id: CardId = call_owner(
            &mut gate,
            "propose-orchard",
            "project.propose",
            &proposal,
            vault_place(),
            at(2_250),
        );
        let birth_frame = gate
            .company_frame(CompanyFrameRequest::Card(card_id), Moment(2_300))
            .expect("card frame");
        let started: Started = call_owner_raw(
            &mut gate,
            "start-orchard",
            "project.start",
            birth_frame.args_raw.expect("birth args"),
            vault_place(),
            at(2_350),
        );

        let change =
            SeatChange::new(started.project, [newcomer], [], None).expect("valid seat change");

        let saved_key = gate.signing_key;
        gate.signing_key = None;
        let err = gate
            .company_frame(CompanyFrameRequest::Seats(change.clone()), Moment(2_400))
            .unwrap_err();
        assert_eq!(err.word, crate::words::NO_KEY_HERE);

        let foreign_key = gate.keystore.generate();
        gate.signing_key = Some(foreign_key);
        let err = gate
            .company_frame(CompanyFrameRequest::Seats(change.clone()), Moment(2_410))
            .unwrap_err();
        assert_eq!(err.word, words::KEY_NOT_SIGNERS);

        gate.signing_key = saved_key;
        let seq_before = gate.seq();
        let framed = gate
            .company_frame(CompanyFrameRequest::Seats(change), Moment(2_420))
            .expect("owner frames seat change");
        assert_eq!(gate.seq(), seq_before, "seats frame makes no writes");
        assert_eq!(framed.project, started.project);
        assert_eq!(framed.place, birth_frame.place);
        let Revised::Signed(signed) =
            postcard::from_bytes::<Revised>(&framed.args_raw.expect("args_raw"))
                .expect("decodes Revised")
        else {
            panic!("expected signed revision");
        };
        assert_eq!(signed.signer, owner);
        assert_eq!(signed.body.project, started.project);
        assert_eq!(signed.body.goal, goal);
        assert_eq!(signed.body.home_room, started.home_room);
        assert_eq!(signed.body.place, birth_frame.place);
        assert_eq!(signed.body.slice, Slice::default());
        assert_eq!(signed.body.seats.lead, Some(lead));
        assert_eq!(signed.body.seats.parents, vec![root_frame.project]);
        let mut expected_board = vec![owner, board_mate];
        expected_board.sort();
        assert_eq!(signed.body.seats.board, expected_board);
        let mut expected_members = vec![owner, lead, newcomer];
        expected_members.sort();
        assert_eq!(signed.body.seats.members, expected_members);
    }

    fn put_raw_card(
        gate: &mut Gate,
        card_id: CardId,
        owner: PersonId,
        world: Id,
        parents: Vec<ProjectId>,
        name: &str,
        ms: u64,
    ) {
        let place = place_of(project_of_card(card_id), world);
        let row = core_project::moves::Card {
            card: card_id,
            shown_to: owner,
            proposer: owner,
            proposed: NewCard {
                name: name.to_string(),
                goal: None,
                lead: None,
                board: vec![owner],
                members: vec![owner],
                parents,
                world,
                slice: Slice::default(),
            },
            at: Moment(ms),
            state: CardState::Open,
        };
        let key = core_rows::store::RowKey::by_id(core_project::TABLE_CARD, card_id.0);
        let batch = core_rows::store::Batch::new()
            .expect(key.clone(), core_rows::store::Expected::Absent)
            .put(core_rows::store::Draft::of(
                key,
                core_project::KIND_CARD,
                place,
                &row,
            ));
        let stamp = core_rows::store::Stamp {
            who: owner.0,
            when: Moment(ms),
            basis: card_id.0,
            machine: gate.machine,
        };
        gate.writer
            .handle
            .apply(core_rows::store::Change::from_batch(batch, &stamp))
            .expect("raw card row applies");
    }

    #[test]
    fn nested_subproject_card_frames_and_starts_with_parent_chain_and_real_room() {
        let mut gate = open_rooted();
        let owner = gate.first_person().expect("owner");
        let root_frame = gate
            .company_frame(CompanyFrameRequest::Root, Moment(2_000))
            .expect("root frame");

        let parent_lead = admit_agent(&mut gate, "parent-lead", 2_100);
        let sub_lead = admit_agent(&mut gate, "sub-lead", 2_150);

        // Start a top-level child `parent_project` under `root`.
        let parent_card = propose_child(
            &mut gate,
            root_frame.project,
            root_frame.place.world,
            owner,
            parent_lead,
            "division",
            2_200,
        );
        let parent_frame = gate
            .company_frame(CompanyFrameRequest::Card(parent_card), Moment(2_250))
            .expect("parent card frame");
        let parent_started: Started = call_owner_raw(
            &mut gate,
            "start-parent",
            "project.start",
            parent_frame.args_raw.expect("parent start args"),
            vault_place(),
            at(2_300),
        );
        assert_eq!(parent_started.project, parent_frame.project);

        // Propose and frame a grandchild `sub_project` with `parents: vec![parent_project]`.
        let sub_card = propose_child(
            &mut gate,
            parent_started.project,
            root_frame.place.world,
            owner,
            sub_lead,
            "squad",
            2_400,
        );
        let seq_before = gate.seq();
        let sub_frame = gate
            .company_frame(CompanyFrameRequest::Card(sub_card), Moment(2_450))
            .expect("nested subproject card frame");
        assert_eq!(gate.seq(), seq_before, "card frame makes no writes");
        assert_eq!(
            sub_frame.place,
            Place {
                project: Axis::One(sub_frame.project.0),
                ..root_frame.place
            }
        );
        let sub_args_raw = sub_frame.args_raw.expect("signed nested start args");

        // Start the grandchild project and check its real Scope home room and seats.
        let sub_started: Started = call_owner_raw(
            &mut gate,
            "start-sub",
            "project.start",
            sub_args_raw.clone(),
            vault_place(),
            at(2_500),
        );
        assert_eq!(sub_started.project, sub_frame.project);
        let sub_card_row = card(&gate.store.snapshot(), sub_card).expect("sub card");
        let expected_sub_room = scope_home_room_of(&sub_card_row, owner);
        assert_eq!(sub_started.home_room, expected_sub_room);
        assert_ne!(
            sub_started.home_room,
            core_project::revision::home_room_of(sub_started.project)
        );

        let sub_seats: Seats = call_owner::<Option<Seats>>(
            &mut gate,
            "read-sub-seats",
            "project.read_seats",
            &sub_started.project,
            vault_place(),
            at(2_510),
        )
        .expect("sub seats");
        assert_eq!(sub_seats.lead, Some(sub_lead));
        assert_eq!(sub_seats.parents, vec![parent_started.project]);

        let rooms: Vec<ScopeRoom> = call_owner(
            &mut gate,
            "read-rooms",
            "scope.read_rooms",
            &Nothing,
            vault_place(),
            at(2_520),
        );
        assert_eq!(rooms.len(), 2);
        assert!(
            rooms
                .iter()
                .any(|r| r.room == sub_started.home_room && r.place == sub_frame.place)
        );

        // Link the real Scope home room to `sub_project`.
        let pair = LinkRoomProject {
            room: sub_started.home_room,
            project: sub_started.project.0,
        };
        let linked: LinkRoomProject = call_owner(
            &mut gate,
            "link-sub-room",
            "scope.link_room_project",
            &pair,
            sub_frame.place,
            at(2_530),
        );
        assert_eq!(linked, pair);

        // `project.read_parent_chain` of `sub_project` includes `parent_project` and `root`.
        let chain: core_scope::ParentChain = call_owner(
            &mut gate,
            "read-sub-chain",
            "project.read_parent_chain",
            &sub_started.project,
            sub_frame.place,
            at(2_540),
        );
        assert_eq!(
            chain.ancestors,
            vec![
                (0, sub_frame.place),
                (1, parent_frame.place),
                (2, root_frame.place),
            ]
        );

        // `project.read_children` of `parent_project` includes `sub_project`.
        let children: Vec<core_project::ProjectSeen> = call_owner(
            &mut gate,
            "read-parent-children",
            "project.read_children",
            &parent_started.project,
            parent_frame.place,
            at(2_550),
        );
        assert_eq!(children.len(), 1);
        assert_eq!(children[0].project, sub_started.project);
        assert_eq!(children[0].name.as_deref(), Some("squad"));
        assert_eq!(children[0].lead, Some(sub_lead));
        assert_eq!(children[0].home_room, sub_started.home_room);

        // Re-framing and re-running `project.start` on the confirmed grandchild card is idempotent.
        let repeated: Started = call_owner_raw(
            &mut gate,
            "start-sub-again",
            "project.start",
            sub_args_raw,
            vault_place(),
            at(2_560),
        );
        assert_eq!(repeated, sub_started);
        let reframed = gate
            .company_frame(CompanyFrameRequest::Card(sub_card), Moment(2_570))
            .expect("re-frame confirmed nested card");
        assert_eq!(reframed.project, sub_frame.project);
        assert_eq!(reframed.place, sub_frame.place);
        let repeated2: Started = call_owner_raw(
            &mut gate,
            "start-sub-again-2",
            "project.start",
            reframed.args_raw.expect("reframed args"),
            vault_place(),
            at(2_580),
        );
        assert_eq!(repeated2, sub_started);
        assert_eq!(gate.folded.scope.rooms.len(), 2);
        assert_eq!(
            gate.store
                .snapshot()
                .scan(&core_scope::TABLE_ROOM, b"")
                .len(),
            2
        );
    }

    #[test]
    fn card_frame_refuses_unknown_or_empty_parent() {
        let mut gate = open_rooted();
        let owner = gate.first_person().expect("owner");
        let root_frame = gate
            .company_frame(CompanyFrameRequest::Root, Moment(2_000))
            .expect("root frame");

        // 1. PJ-3: `project.start` still refuses a grandchild card whose `slice` is wider than its
        //    parent's effective slice.
        let narrow_parent_proposal = CardProposal {
            card: NewCard {
                name: "narrow-parent".into(),
                goal: None,
                lead: None,
                board: vec![owner],
                members: vec![owner],
                parents: vec![root_frame.project],
                world: root_frame.place.world,
                slice: Slice {
                    places: None,
                    powers: Some(BTreeSet::from([core_decls::grant::powers::READ])),
                },
            },
            shown_to: owner,
        };
        let narrow_parent_card: CardId = call_owner(
            &mut gate,
            "propose-narrow-parent",
            "project.propose",
            &narrow_parent_proposal,
            vault_place(),
            at(2_100),
        );
        let narrow_parent_frame = gate
            .company_frame(CompanyFrameRequest::Card(narrow_parent_card), Moment(2_110))
            .expect("narrow parent card frames");
        let narrow_parent_started: Started = call_owner_raw(
            &mut gate,
            "start-narrow-parent",
            "project.start",
            narrow_parent_frame.args_raw.expect("narrow parent args"),
            vault_place(),
            at(2_120),
        );

        let wide_sub_proposal = CardProposal {
            card: NewCard {
                name: "wide-grandchild".into(),
                goal: None,
                lead: None,
                board: vec![owner],
                members: vec![owner],
                parents: vec![narrow_parent_started.project],
                world: root_frame.place.world,
                slice: Slice {
                    places: None,
                    powers: Some(BTreeSet::from([
                        core_decls::grant::powers::READ,
                        core_decls::grant::powers::WORK,
                    ])),
                },
            },
            shown_to: owner,
        };
        let wide_sub_card: CardId = call_owner(
            &mut gate,
            "propose-wide-grandchild",
            "project.propose",
            &wide_sub_proposal,
            vault_place(),
            at(2_130),
        );
        let wide_sub_frame = gate
            .company_frame(CompanyFrameRequest::Card(wide_sub_card), Moment(2_140))
            .expect("grandchild card frames against standing parent");
        let start_wide = call_raw(
            &mut gate,
            "start-wide-grandchild",
            "project.start",
            wide_sub_frame.args_raw.expect("wide args"),
            vault_place(),
            at(2_150),
        );
        expect_refused(start_wide, words::SLICE_WIDER.as_str());
        assert!(read_in_force(&gate.store.snapshot(), wide_sub_frame.project).is_none());
        assert_eq!(gate.folded.scope.rooms.len(), 1);

        // 2. Empty `parents` fails closed without signing.
        let empty_card = CardId::of(&[b"empty-parents"]);
        put_raw_card(
            &mut gate,
            empty_card,
            owner,
            root_frame.place.world,
            Vec::new(),
            "orphan",
            2_200,
        );
        let seq_before = gate.seq();
        let err = gate
            .company_frame(CompanyFrameRequest::Card(empty_card), Moment(2_210))
            .unwrap_err();
        assert_eq!(err.word, words::NO_PARENT);
        assert_eq!(gate.seq(), seq_before);

        // 3. Unknown parent `ProjectId` fails closed without signing.
        let unknown_parent = ProjectId::of(&[b"no-such-parent"]);
        let unknown_card = CardId::of(&[b"unknown-parent"]);
        put_raw_card(
            &mut gate,
            unknown_card,
            owner,
            root_frame.place.world,
            vec![unknown_parent],
            "ghost-child",
            2_220,
        );
        let seq_before = gate.seq();
        let err = gate
            .company_frame(CompanyFrameRequest::Card(unknown_card), Moment(2_230))
            .unwrap_err();
        assert_eq!(err.word, words::UNKNOWN_PROJECT);
        assert_eq!(gate.seq(), seq_before);

        // 4. Self-parent fails closed without signing.
        let self_card = CardId::of(&[b"self-parent"]);
        put_raw_card(
            &mut gate,
            self_card,
            owner,
            root_frame.place.world,
            vec![project_of_card(self_card)],
            "self-loop",
            2_240,
        );
        let seq_before = gate.seq();
        let err = gate
            .company_frame(CompanyFrameRequest::Card(self_card), Moment(2_250))
            .unwrap_err();
        assert_eq!(err.word, words::WRONG_PROJECT);
        assert_eq!(gate.seq(), seq_before);

        // 5. Cross-world standing parent fails closed without signing.
        let other_world = Id::of(
            core_base::fingerprint::Purpose::new("test.world"),
            &[b"other"],
        );
        let foreign_parent = ProjectId::of(&[b"foreign-world-parent"]);
        let foreign_place = place_of(foreign_parent, other_world);
        let foreign_in_force = core_project::InForce {
            project: foreign_parent,
            state: core_project::ProjectState::Started,
            head: None,
            seats: Seats {
                lead: None,
                board: vec![owner],
                members: vec![owner],
                parents: vec![root_frame.project],
            },
            goal: None,
            home_room: core_project::revision::home_room_of(foreign_parent),
            place: foreign_place,
            slice: Slice::default(),
            fork: None,
            folded: core_project::revision::folded_digest(&BTreeSet::new()),
            quarantined: Vec::new(),
            held_aside: Vec::new(),
        };
        let foreign_key = core_project::read::in_force_key(foreign_parent);
        let foreign_batch = core_rows::store::Batch::new()
            .expect(foreign_key.clone(), core_rows::store::Expected::Absent)
            .put(core_rows::store::Draft::of(
                foreign_key,
                core_project::KIND_IN_FORCE,
                foreign_place,
                &foreign_in_force,
            ));
        let foreign_stamp = core_rows::store::Stamp {
            who: owner.0,
            when: Moment(2_260),
            basis: foreign_parent.0,
            machine: gate.machine,
        };
        gate.writer
            .handle
            .apply(core_rows::store::Change::from_batch(
                foreign_batch,
                &foreign_stamp,
            ))
            .expect("foreign parent row applies");
        let foreign_parent_card = CardId::of(&[b"foreign-parent-card"]);
        put_raw_card(
            &mut gate,
            foreign_parent_card,
            owner,
            root_frame.place.world,
            vec![foreign_parent],
            "cross-world-child",
            2_270,
        );
        let seq_before = gate.seq();
        let err = gate
            .company_frame(
                CompanyFrameRequest::Card(foreign_parent_card),
                Moment(2_280),
            )
            .unwrap_err();
        assert_eq!(err.word, words::PLACE_FIXED);
        assert_eq!(gate.seq(), seq_before);
    }
}
