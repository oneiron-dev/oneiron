//! People's declared forms: the id and the kind of a person, the id of an invitation, and the input and output
//! forms of the verbs of People that a body calls nested (the packs' need ADEF-NEW-2).
//!
//! Owner: People (`core-people`). Data only. Who may invite and who may accept, the roster, an invitation's row and
//! every proof stay in `core-people`; the verbs' bodies stay with the Gate. Naming a form gives a pack NO power: a
//! nested call is judged by the Gate like any call, under the limits of the first caller and of every pack on the way,
//! and it is held where a call by hand would be held.

use core_base::fingerprint::Id;
use core_rows::scope::Place;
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

/// A person's face, as kept on a person or theme avatar row and handed to `people.set_own_face` or
/// `themes.avatar.add`: either a number of the host's own set or one version of an uploaded picture
/// file. One form for a face everywhere; a bare number is never read as anything but the number
/// face.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Face {
    Number(u32),
    File { file: Id, version: u64 },
}

const FACE_SAYS: &str = "any of two values: a face number (non-negative whole number) \
    or a picture file {\"file\": <file id>, \"version\": <version>}";

#[derive(Serialize, Deserialize)]
#[serde(remote = "Face")]
enum FaceBytes {
    Number(u32),
    File { file: Id, version: u64 },
}

#[derive(Serialize)]
struct FaceFileOut {
    file: Id,
    version: u64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct FaceFileIn {
    version: u64,
    file: Id,
}

// The public text form is a number or a strict map. Binary formats keep their enum tags.
struct FaceVisitor<T, FaceMap> {
    description: &'static str,
    number: fn(u32) -> T,
    file: fn(FaceMap) -> T,
}

impl<'de, T, FaceMap: Deserialize<'de>> serde::de::Visitor<'de> for FaceVisitor<T, FaceMap> {
    type Value = T;

    fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.description)
    }

    fn visit_u64<E: serde::de::Error>(self, n: u64) -> Result<T, E> {
        u32::try_from(n)
            .map(self.number)
            .map_err(|_| E::invalid_value(serde::de::Unexpected::Unsigned(n), &self))
    }

    fn visit_i64<E: serde::de::Error>(self, n: i64) -> Result<T, E> {
        u32::try_from(n)
            .map(self.number)
            .map_err(|_| E::invalid_value(serde::de::Unexpected::Signed(n), &self))
    }

    fn visit_map<A: serde::de::MapAccess<'de>>(self, map: A) -> Result<T, A::Error> {
        FaceMap::deserialize(serde::de::value::MapAccessDeserializer::new(map)).map(self.file)
    }
}

impl Serialize for Face {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        if !serializer.is_human_readable() {
            return FaceBytes::serialize(self, serializer);
        }
        match *self {
            Face::Number(n) => serializer.serialize_u32(n),
            Face::File { file, version } => FaceFileOut { file, version }.serialize(serializer),
        }
    }
}

impl<'de> Deserialize<'de> for Face {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        if !deserializer.is_human_readable() {
            return FaceBytes::deserialize(deserializer);
        }
        deserializer.deserialize_any(FaceVisitor {
            description: FACE_SAYS,
            number: Face::Number,
            file: |f: FaceFileIn| Face::File { file: f.file, version: f.version },
        })
    }
}

impl Face {
    /// Stored text form on a `people.person` entity field.
    pub fn to_field(self) -> String {
        match self {
            Face::Number(n) => n.to_string(),
            Face::File { file, version } => format!("file:{}:{version}", file.to_hex()),
        }
    }

    /// Reads back the text form written by [`Face::to_field`].
    pub fn from_field(value: &str) -> Option<Face> {
        if let Some(rest) = value.strip_prefix("file:") {
            let (hex, ver) = rest.split_once(':')?;
            let stored = core_base::hex::decode::<33>(hex)?;
            let file = Id::from_stored(&stored)?;
            let version = ver
                .parse::<u64>()
                .ok()
                .filter(|&v| v >= 1 && v.to_string() == ver)?;
            return Some(Face::File { file, version });
        }
        value.parse::<u32>().ok().map(Face::Number)
    }
}

/// A face as handed to a reader (`people.read`, `themes.read`, `themes.worn`): either a number
/// from the host's own set or one version of an uploaded picture file with the place where that
/// file stands, so any reader shown the face can pass that place to `artifacts.read`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FaceSeen {
    Number(u32),
    File {
        file: Id,
        version: u64,
        place: Place,
    },
}

const FACE_SEEN_SAYS: &str = "any of two values: a face number (non-negative whole number) \
    or a picture file {\"file\": <file id>, \"version\": <version>, \"place\": <place>}";

#[derive(Serialize, Deserialize)]
#[serde(remote = "FaceSeen")]
enum FaceSeenBytes {
    Number(u32),
    File {
        file: Id,
        version: u64,
        place: Place,
    },
}

#[derive(Serialize)]
struct FaceFileSeenOut {
    file: Id,
    version: u64,
    place: Place,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct FaceFileSeenIn {
    version: u64,
    file: Id,
    place: Place,
}

impl Serialize for FaceSeen {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        if !serializer.is_human_readable() {
            return FaceSeenBytes::serialize(self, serializer);
        }
        match *self {
            FaceSeen::Number(n) => serializer.serialize_u32(n),
            FaceSeen::File { file, version, place } => {
                FaceFileSeenOut { file, version, place }.serialize(serializer)
            }
        }
    }
}

impl<'de> Deserialize<'de> for FaceSeen {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        if !deserializer.is_human_readable() {
            return FaceSeenBytes::deserialize(deserializer);
        }
        deserializer.deserialize_any(FaceVisitor {
            description: FACE_SEEN_SAYS,
            number: FaceSeen::Number,
            file: |f: FaceFileSeenIn| FaceSeen::File {
                file: f.file,
                version: f.version,
                place: f.place,
            },
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use core_base::Purpose;
    use core_rows::form;

    #[test]
    fn face_fields_and_stored_forms_identify_the_same_face() {
        for n in 0..2_500u32 {
            let file = Id::of(Purpose::new("test.face"), &[&n.to_le_bytes()]);
            let number = if n % 2 == 0 { n } else { u32::MAX - n / 2 };
            let version = if n % 2 == 0 { u64::MAX - u64::from(n) } else { u64::from(n) };
            for face in [Face::Number(number), Face::File { file, version }] {
                let field = face.to_field();
                let from_field = Face::from_field(&field).unwrap();
                assert_eq!(from_field, face);
                assert_eq!(from_field.to_field(), field);
                let bytes = form::encode(&face).unwrap();
                assert_eq!(form::decode::<Face>(&bytes), Ok(from_field));
            }
        }
        assert_eq!(Face::from_field("4294967296"), None);
        let file = Id::of(Purpose::new("test.face"), &[]).to_hex();
        for version in ["0", "01", "18446744073709551616"] {
            assert_eq!(Face::from_field(&format!("file:{file}:{version}")), None);
        }
    }
}
