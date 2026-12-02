//! People's declared forms: the id and the kind of a person, the id of an invitation, and the input and output
//! forms of the verbs of People that a body calls nested (the packs' need ADEF-NEW-2).
//!
//! Owner: People (`core-people`). Data only. Who may invite and who may accept, the roster, an invitation's row and
//! every proof stay in `core-people`; the verbs' bodies stay with the Gate. Naming a form gives a pack NO power: a
//! nested call is judged by the Gate like any call, under the limits of the first caller and of every pack on the way,
//! and it is held where a call by hand would be held.

use serde::{Deserialize, Serialize};

core_base::typed_id!(
    /// The id of a person of the vault, human or agent.
    pub PersonId, "people.person"
);

core_base::typed_id!(
    /// The id of an invitation.
    pub InvitationId, "people.invitation"
);

/// One roster, one kind field (ARCH-0067 `#people`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum PersonKind {
    Human,
    Agent,
}

/// The input of `people.invite`: one verb for a human and for an agent (DESIGN.md "What a bare node can do", 2).
/// A body sends it as the arguments of an input frame (`core_pack_api::ActInput::args`, encoded with `postcard`) and
/// reads [`Invited`] from the answer.
/// It can NOT: let anyone in (the invitation still has to be accepted: [`InvitationArgs`]), give the invited
/// person a role or a Grant (that is `grant.give`: `crate::grant::Give`), name the machine an agent runs on, or
/// invite without the power `people.invite` in the Grants of everyone the call travels under.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct InviteArgs {
    pub kind: PersonKind,
    pub label: String,
    /// How long it waits, on the recording clock.
    // TRIAL[verbs-b-5]: People's `invite` is handed `lasts` "a Setting", and no key declares it; the caller names it.
    pub lasts: u64,
    /// True: an invitation by a link, which the invitee accepts on their own proof with `people.accept_invite`;
    /// the Gate makes the link's secret and hands it to the inviter once, beside the answer, never kept.
    /// False: the first pass's invitation, which a holder of `people.accept` accepts for them.
    /// NOT for a body: a nested call with `by_link` or `asks_account` set is refused (`gate.not_available_here`),
    /// so that no body is handed a link's secret.
    pub by_link: bool,
    /// True (card T23): the invitation asks for the invitee's ACCOUNT at the machine that admits it, and no key:
    /// an invitation by a link whose accept that machine signs for the invitee. Refused with no root
    /// (`people.no_root`) and for an invitation to be an Owner at the accept.
    pub asks_account: bool,
}

/// The output of `people.invite`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Invited {
    pub invitation: InvitationId,
    /// The id the person will have once in.
    pub person: PersonId,
}

/// The input of `people.accept`, `people.decline` and `people.withdraw_invitation`: the invitation. The output of
/// `people.accept` is the [`PersonId`] of the person who is now in.
/// It can NOT accept an invitation by a link (the invitee's own proof does that, `people.accept_invite`), and it
/// names no person: the invitation's own row says who comes in, with which kind.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct InvitationArgs {
    pub invitation: InvitationId,
}
