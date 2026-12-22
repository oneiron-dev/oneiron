//! Owner-side framing and signing for starting a child project with a real Scope home room and
//! naming the root project's lead (row company-signed-seat-and-home).
//!
//! Nothing here writes to the store or bypasses the Gate: this module only reads the vault's
//! current snapshot, validates the requested frame, and signs Project's structured `Revision` with
//! this machine's local Owner signing key in Project's existing signature format. The caller still
//! submits the resulting `args_raw` to `project.start` or `project.revise` through `Gate::call`.

use crate::Gate;
use crate::core_body::part_a::project::{Revised, StartInput};
use core_base::register::Refusal;
use core_people::{PersonId, PersonKind, SignerSeen, whom_signer_proves};
use core_project::moves::{
    CardState, birth_of_with_home_room, card, draft_change, project_of_card, scope_home_room_of,
};
use core_project::read::{history, read_in_force, root_project};
use core_project::revision::place_of;
pub use core_project::{CardId, ProjectId};
use core_project::{RevisionKind, SignedRevision, normalized, words};
use core_rows::scope::{Axis, Moment, Place};
use core_secret::KeyHandle;

/// What the Owner host command `project-frame` asks for.
/// Closed by type: arbitrary bytes cannot be passed in for signing, and IDs cannot be swapped.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CompanyFrameRequest {
    /// Root project id and default vault place. No signing, no writes.
    Root,
    /// Child project id, projected child place, and signed `project.start` input for `card`.
    Card(CardId),
    /// Root project id, root place, and signed `project.revise` input naming `lead` on the root.
    Lead(PersonId),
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
    /// Reads the root frame (`Root`), or frames and signs a child birth (`Card`) or root lead
    /// revision (`Lead`) using this machine's local Owner signing key. Makes no writes.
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
                        "only the Owner the card was shown to frames its birth",
                    ));
                }
                if row.proposed.parents != vec![root] {
                    return Err(Refusal::new(
                        words::WRONG_PROJECT,
                        "the card's parent must be the vault's root project",
                    ));
                }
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
                let project = project_of_card(row.card);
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core_body::part_a::project::{CardProposal, Nothing, Started};
    use crate::core_body::part_a::scope::{LinkRoomProject, ScopeRoom};
    use crate::core_body::part_b::people::{InvitationArgs, InviteArgs, Invited};
    use crate::open::{OpenArgs, Start, StoreAt, vault_place};
    use crate::{CallAnswer, CallId, CallReq, Ports, Times};
    use core_base::fingerprint::{Id, Purpose};
    use core_base::register::Name;
    use core_pack_api::{ActInput, PlaceFrom};
    use core_people::Presented;
    use core_project::moves::{NewCard, birth_of};
    use core_project::{Revision, Seats, Slice};
    use core_rows::store::View;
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
    fn wrong_room_substitution_and_post_birth_mutation_are_refused() {
        let mut gate = open_rooted();
        let owner = gate.first_person().expect("owner");
        let root_frame = gate
            .company_frame(CompanyFrameRequest::Root, Moment(2_000))
            .expect("root");
        let agent = admit_agent(&mut gate, "lead", 2_100);
        let card_id = propose_child(
            &mut gate,
            root_frame.project,
            root_frame.place.world,
            owner,
            agent,
            "foundry",
            2_200,
        );
        let card_row = card(&gate.store.snapshot(), card_id).expect("card");
        let key = gate.signing_key.expect("key");

        // Substitute an unrelated room id and sign with the Owner's key.
        let bogus_room = Id::of(Purpose::new("test.company_frame.bogus"), &[b"wrong"]);
        let bogus_body = birth_of_with_home_room(&card_row, bogus_room);
        let bogus_signed =
            SignedRevision::sign(bogus_body, owner, &gate.keystore, &key).expect("sign");
        let bogus_args = postcard::to_allocvec(&StartInput {
            card: card_id,
            signed: Some(bogus_signed),
        })
        .unwrap();
        let ans = call_raw(
            &mut gate,
            "wrong-room-start",
            "project.start",
            bogus_args,
            vault_place(),
            at(2_300),
        );
        expect_refused(ans, "project.birth_not_card");
        assert!(gate.folded.scope.rooms.is_empty());

        // Start cleanly with the real Scope room, then attempt to mutate home_room or place via revise.
        let frame = gate
            .company_frame(CompanyFrameRequest::Card(card_id), Moment(2_310))
            .expect("frame");
        let started: Started = call_owner_raw(
            &mut gate,
            "start-foundry",
            "project.start",
            frame.args_raw.expect("args"),
            vault_place(),
            at(2_320),
        );
        let draft: Revision = call_owner(
            &mut gate,
            "draft-foundry",
            "project.draft_revision",
            &started.project,
            vault_place(),
            at(2_330),
        );
        let mut mutated_home = draft.clone();
        mutated_home.home_room = bogus_room;
        let signed_mut_home =
            SignedRevision::sign(mutated_home, owner, &gate.keystore, &key).expect("sign");
        let ans = call_raw(
            &mut gate,
            "mutate-home",
            "project.revise",
            postcard::to_allocvec(&Revised::Signed(signed_mut_home)).unwrap(),
            frame.place,
            at(2_340),
        );
        expect_refused(ans, "project.home_room_fixed");

        let mut mutated_place = draft;
        mutated_place.place = vault_place();
        let signed_mut_place =
            SignedRevision::sign(mutated_place, owner, &gate.keystore, &key).expect("sign");
        let ans = call_raw(
            &mut gate,
            "mutate-place",
            "project.revise",
            postcard::to_allocvec(&Revised::Signed(signed_mut_place)).unwrap(),
            vault_place(),
            at(2_350),
        );
        expect_refused(ans, "project.place_fixed");

        // Legacy substitution on repeated confirm is refused.
        let legacy_signed =
            SignedRevision::sign(birth_of(&card_row), owner, &gate.keystore, &key).expect("sign");
        let ans = call_raw(
            &mut gate,
            "repeat-with-legacy",
            "project.start",
            postcard::to_allocvec(&StartInput {
                card: card_id,
                signed: Some(legacy_signed),
            })
            .unwrap(),
            vault_place(),
            at(2_360),
        );
        expect_refused(ans, "project.home_room_fixed");
    }

    #[test]
    fn root_lead_revision_preserves_board_and_rejects_stale_head() {
        let mut gate = open_rooted();
        let owner = gate.first_person().expect("owner");
        let root_frame = gate
            .company_frame(CompanyFrameRequest::Root, Moment(2_000))
            .expect("root");
        let root_home_before = read_in_force(&gate.store.snapshot(), root_frame.project)
            .expect("root in force")
            .home_room;
        let agent1 = admit_agent(&mut gate, "agent-one", 2_100);
        let agent2 = admit_agent(&mut gate, "agent-two", 2_200);

        // Non-existent person refused before signing.
        let ghost = PersonId::of(&[b"ghost"]);
        let err = gate
            .company_frame(CompanyFrameRequest::Lead(ghost), Moment(2_250))
            .expect_err("ghost refused");
        assert_eq!(err.word, words::NOT_IN_VAULT);

        // Draft two frames against the same root head; neither mutates root lead yet.
        let frame1 = gate
            .company_frame(CompanyFrameRequest::Lead(agent1), Moment(2_300))
            .expect("frame1");
        let frame2_stale = gate
            .company_frame(CompanyFrameRequest::Lead(agent2), Moment(2_305))
            .expect("frame2");
        assert_eq!(frame1.project, root_frame.project);
        assert_eq!(frame1.place, root_frame.place);
        let lead_before: Option<PersonId> = call_owner(
            &mut gate,
            "read-lead-before",
            "project.read_root_lead",
            &Nothing,
            vault_place(),
            at(2_310),
        );
        assert_eq!(lead_before, None, "framing does not mutate the root lead");

        // Apply frame1: agent1 becomes root lead, Owner stays on board, no house room created.
        let _: core_project::RevisionId = call_owner_raw(
            &mut gate,
            "set-root-lead-1",
            "project.revise",
            frame1.args_raw.expect("args1"),
            frame1.place,
            at(2_320),
        );
        let lead_after_1: Option<PersonId> = call_owner(
            &mut gate,
            "read-lead-1",
            "project.read_root_lead",
            &Nothing,
            vault_place(),
            at(2_330),
        );
        assert_eq!(lead_after_1, Some(agent1));
        let root_seats: Seats = call_owner::<Option<Seats>>(
            &mut gate,
            "read-root-seats-1",
            "project.read_seats",
            &root_frame.project,
            vault_place(),
            at(2_340),
        )
        .expect("root seats");
        assert_eq!(root_seats.lead, Some(agent1));
        assert!(root_seats.board.contains(&owner));
        assert_eq!(
            read_in_force(&gate.store.snapshot(), root_frame.project)
                .expect("root in force")
                .home_room,
            root_home_before
        );
        assert!(
            gate.folded.scope.rooms.is_empty(),
            "root lead revision does not create a house room"
        );

        // Applying frame2_stale (follows old head) is refused with project.not_on_head;
        // already-named lead agent1 is respected.
        let stale_ans = call_raw(
            &mut gate,
            "set-root-lead-stale",
            "project.revise",
            frame2_stale.args_raw.expect("args2"),
            frame2_stale.place,
            at(2_350),
        );
        expect_refused(stale_ans, "project.not_on_head");
        let lead_still_1: Option<PersonId> = call_owner(
            &mut gate,
            "read-lead-still-1",
            "project.read_root_lead",
            &Nothing,
            vault_place(),
            at(2_360),
        );
        assert_eq!(lead_still_1, Some(agent1));

        // Framing fresh against the new head switches root lead to agent2.
        let frame2_fresh = gate
            .company_frame(CompanyFrameRequest::Lead(agent2), Moment(2_370))
            .expect("fresh frame2");
        let _: core_project::RevisionId = call_owner_raw(
            &mut gate,
            "set-root-lead-2",
            "project.revise",
            frame2_fresh.args_raw.expect("args2 fresh"),
            frame2_fresh.place,
            at(2_380),
        );
        let lead_after_2: Option<PersonId> = call_owner(
            &mut gate,
            "read-lead-2",
            "project.read_root_lead",
            &Nothing,
            vault_place(),
            at(2_390),
        );
        assert_eq!(lead_after_2, Some(agent2));
        let root_seats_2: Seats = call_owner::<Option<Seats>>(
            &mut gate,
            "read-root-seats-2",
            "project.read_seats",
            &root_frame.project,
            vault_place(),
            at(2_400),
        )
        .expect("root seats 2");
        assert_eq!(root_seats_2.lead, Some(agent2));
        assert!(root_seats_2.board.contains(&owner));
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
    fn ordinary_starts_without_supplied_room_keep_working() {
        // 1. Rooted legacy caller signing `birth_of(&card)` keeps legacy home_room_of and creates no Scope room.
        let mut rooted = open_rooted();
        let owner = rooted.first_person().expect("owner");
        let root_id = root_project(&rooted.store.snapshot()).expect("root");
        let agent = admit_agent(&mut rooted, "legacy-lead", 2_100);
        let card_id = propose_child(
            &mut rooted,
            root_id,
            vault_place().world,
            owner,
            agent,
            "legacy-co",
            2_200,
        );
        let row = card(&rooted.store.snapshot(), card_id).expect("card");
        let key = rooted.signing_key.expect("key");
        let birth =
            SignedRevision::sign(birth_of(&row), owner, &rooted.keystore, &key).expect("sign");
        let started: Started = call_owner(
            &mut rooted,
            "legacy-start",
            "project.start",
            &StartInput {
                card: card_id,
                signed: Some(birth),
            },
            vault_place(),
            at(2_300),
        );
        assert_eq!(
            started.home_room,
            core_project::revision::home_room_of(started.project)
        );
        assert!(rooted.folded.scope.rooms.is_empty());

        // 2. Unrooted vault calling `project.start` with `signed: None` keeps working and creates no Scope room.
        let mut unrooted = open_at(StoreAt::InMemory, Keystore::in_memory(), Start::NoRootYet);
        let owner_u = unrooted.first_person().expect("owner");
        let root_u = root_project(&unrooted.store.snapshot()).expect("root");
        let card_u = propose_child(
            &mut unrooted,
            root_u,
            vault_place().world,
            owner_u,
            owner_u,
            "bare-co",
            2_200,
        );
        let started_u: Started = call_owner(
            &mut unrooted,
            "unrooted-start",
            "project.start",
            &StartInput {
                card: card_u,
                signed: None,
            },
            vault_place(),
            at(2_300),
        );
        assert_eq!(
            started_u.home_room,
            core_project::revision::home_room_of(started_u.project)
        );
        assert!(
            unrooted
                .store
                .snapshot()
                .scan(&core_scope::TABLE_ROOM, b"")
                .is_empty()
        );
    }

    #[test]
    fn card_validation_and_actor_judgement_through_gate() {
        let mut gate = open_rooted();
        let owner = gate.first_person().expect("owner");
        let root_frame = gate
            .company_frame(CompanyFrameRequest::Root, Moment(2_000))
            .expect("root");
        let agent = admit_agent(&mut gate, "seat-agent", 2_100);

        // Missing card is refused.
        let missing = CardId::of(&[b"missing"]);
        assert_eq!(
            gate.company_frame(CompanyFrameRequest::Card(missing), Moment(2_150))
                .expect_err("missing card")
                .word,
            words::CARD_MISSING
        );

        // Card in another world (like `oneiron id`) is refused by company_frame.
        let other_world = Id::of(Purpose::new("test.company_frame.other_world"), &[b"w2"]);
        let bad_world_card = propose_child(
            &mut gate,
            root_frame.project,
            other_world,
            owner,
            agent,
            "off-world",
            2_200,
        );
        assert_eq!(
            gate.company_frame(CompanyFrameRequest::Card(bad_world_card), Moment(2_210))
                .expect_err("other world refused")
                .word,
            words::PLACE_FIXED
        );

        // Dismissed card is refused.
        let dismissed_card = propose_child(
            &mut gate,
            root_frame.project,
            root_frame.place.world,
            owner,
            agent,
            "dismissed",
            2_220,
        );
        let _: CardId = call_owner(
            &mut gate,
            "dismiss-card",
            "project.dismiss",
            &dismissed_card,
            vault_place(),
            at(2_230),
        );
        assert_eq!(
            gate.company_frame(CompanyFrameRequest::Card(dismissed_card), Moment(2_240))
                .expect_err("dismissed refused")
                .word,
            words::CARD_CLOSED
        );

        // Grandchild card (parent != root) is refused by company_frame.
        let first_card = propose_child(
            &mut gate,
            root_frame.project,
            root_frame.place.world,
            owner,
            agent,
            "first",
            2_250,
        );
        let first_frame = gate
            .company_frame(CompanyFrameRequest::Card(first_card), Moment(2_260))
            .expect("first frame");
        let first_started: Started = call_owner_raw(
            &mut gate,
            "start-first",
            "project.start",
            first_frame.args_raw.expect("args"),
            vault_place(),
            at(2_270),
        );
        let grandchild_card = propose_child(
            &mut gate,
            first_started.project,
            root_frame.place.world,
            owner,
            agent,
            "grandchild",
            2_280,
        );
        assert_eq!(
            gate.company_frame(CompanyFrameRequest::Card(grandchild_card), Moment(2_290))
                .expect_err("non-root parent refused")
                .word,
            words::WRONG_PROJECT
        );

        // Unrooted vault refuses signing frames while allowing Root read.
        let unrooted = open_at(StoreAt::InMemory, Keystore::in_memory(), Start::NoRootYet);
        let root_u = unrooted
            .company_frame(CompanyFrameRequest::Root, Moment(2_000))
            .expect("root read works unrooted");
        assert_eq!(root_u.args_raw, None);
        assert_eq!(
            unrooted
                .company_frame(
                    CompanyFrameRequest::Lead(unrooted.first_person().unwrap()),
                    Moment(2_010)
                )
                .expect_err("unrooted cannot sign")
                .word,
            crate::words::NO_KEY_HERE
        );
    }
}
