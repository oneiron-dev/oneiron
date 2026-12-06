//! The open form of the vault archive: JSON lines, one file per kind, read by any tool
//! (step 2, 3.2: "open, one file per kind"; DESIGN.md 4.2: each kind's "open form for export").
//!
//! A row's body is stored as postcard bytes of its notion's own type, and postcard does not say
//! what its bytes are. So Replica cannot write any body in an open form by itself: the form of
//! each kind is handed down as [`OpenForms`], from the notions and packs that declared the kinds.
//! Every line also carries the stored bytes as hex, so that a machine with other packs carries a
//! row it cannot read and brings it back byte for byte.
// TRIAL[replica-copies-3]: Replica cannot render any body in an open form; the forms are handed in, and the bytes travel beside them as hex.

use core_base::fingerprint::Id;
use core_base::register::{Name, Refusal};
use core_rows::scope::Place;
use core_secret::{PublicKey, Signature};
use core_rows::store::{BlobHash, Stamp};
use serde::{Deserialize, Serialize};

/// The open forms of the kinds this machine can read, handed down like the other tables of
/// declarations. A pure reading: it starts nothing and writes nothing.
pub trait OpenForms {
    /// The body as JSON text in the kind's open form; `None` when this machine cannot read it.
    fn open_form(&self, kind: &Name, body: &[u8]) -> Option<String>;
}

/// No open form for any kind: every body goes out as hex with a note.
pub struct NoOpenForms;

impl OpenForms for NoOpenForms {
    fn open_form(&self, _kind: &Name, _body: &[u8]) -> Option<String> {
        None
    }
}

pub(crate) fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

pub(crate) fn unhex(text: &str) -> Option<Vec<u8>> {
    if text.len() % 2 != 0 {
        return None;
    }
    (0..text.len()).step_by(2).map(|i| u8::from_str_radix(text.get(i..i + 2)?, 16).ok()).collect()
}

pub(crate) fn id_hex(id: &Id) -> String {
    id.to_hex()
}

pub(crate) fn id_unhex(text: &str) -> Option<Id> {
    Id::from_stored(&unhex(text)?)
}

/// The note on a line whose body this machine could not read.
pub const NOTE_BODY_NOT_READ: &str = "the body is given as hex: this machine has no open form for this kind";

/// One row, one line of a kind's file.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(crate) struct RowLine {
    pub table: Name,
    /// The row's key inside its table, hex.
    pub key: String,
    pub kind: Name,
    pub place: Place,
    pub stamp: Stamp,
    /// The body in the kind's open form, when this machine could read it.
    pub body: Option<serde_json::Value>,
    /// The stored bytes of the body, hex: what a machine brings back.
    pub bytes: String,
    pub note: Option<String>,
    /// The row's readers (absent: not held). A line that names them is written only in an archive of
    /// [`crate::copies::archive::ARCHIVE_VERSION_NAMES_READERS`], which a build from before refuses by its version.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub readers: Option<core_rows::readers::Readers>,
}

/// One signed act, one line of the authority log's file, in the frame's fold order.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(crate) struct ActLine {
    pub id: String,
    pub kind: Name,
    /// The id of the signer's key.
    pub signer: String,
    pub seq: u64,
    pub parents: Vec<String>,
    pub at: u64,
    /// The whole signed act in the frame's bytes, hex: in the layout a signed act had before it could name
    /// an actor (card T23), unless `layout` says otherwise.
    pub act: String,
    /// Absent for an act that names no actor: its line is byte for byte what every archive held before an
    /// act could name one. [`ACT_LAYOUT_NAMES_ACTOR`] for an act that names one: `act` then holds the layout
    /// that carries the actor. A build from before reads `act` in the old layout and finds no act that verifies.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub layout: Option<u32>,
}

/// [`ActLine::layout`] of an act that names an actor.
pub(crate) const ACT_LAYOUT_NAMES_ACTOR: u32 = 2;

/// One of the owner's secrets in his own export (taken from the Gate as a value).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(crate) struct SecretLine {
    pub secret: String,
    pub label: String,
    pub value: String,
}

/// What an archive lacks, said in its manifest ("a list of anything missing", DESIGN.md "What a
/// bare node can do", item 9).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Missing {
    /// Rows of a kind no declaration on this machine names: their bodies are hex only, and a
    /// machine that takes the archive in does not know what they do.
    KindNotDeclared { kind: Name, rows: u64 },
    /// Large bytes a row uses that this machine does not hold, or that an export handed no fact of
    /// whose a place is left out with the personal rows (it cannot tell whose row uses them).
    AttachedFileNotHere { hash: String },
    /// A secret of the owner that could not be opened here for the export.
    SecretNotOpened { secret: String },
    /// A signed act held aside here: its parents never arrived.
    ActHeldAside { act: String, waits_for: Vec<String> },
    /// The copy the archive was taken from was not proved full.
    NotProvedFull { why: String },
    /// Rows left out because they are personal to a member other than the person who took the
    /// archive out (`KindDecl::personal_export_setting`): a count per kind and person, no
    /// content. `person` is that member's id, hex, or none when the export was handed no fact of
    /// whose a place is. `setting` is the key whose value in force would have carried them.
    PersonalRowsWithheld { kind: Name, person: Option<String>, rows: u64, setting: Name },
}

/// One file of the archive, as the manifest lists it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct FileEntry {
    pub name: String,
    /// The plain BLAKE3 hash of the file (`core_base::fingerprint::file_hash`), hex: any tool repeats it.
    pub hash: String,
    pub bytes: u64,
}

/// One kind's file, as the manifest lists it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct KindEntry {
    pub kind: Name,
    pub file: String,
    pub rows: u64,
    /// True when a declaration on the machine that made the archive names the kind.
    pub declared: bool,
    /// How many of its rows carry the body in its open form.
    pub open: u64,
}

/// The point a copy that is not the home was full as of (card T26).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct FullAsOf {
    pub home: String,
    pub seq: u64,
    pub at: u64,
}

/// The manifest of an archive. It is signed by the key that made it; the signature is over the
/// manifest's JSON with `signature` empty.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(crate) struct Manifest {
    pub form: String,
    pub version: u32,
    /// The vault's id, hex; none for a vault with no root yet (step 2, 4.5 start C).
    pub vault: Option<String>,
    /// The storage id of the copy it was read from, hex.
    pub storage: String,
    /// The commit it was read at, on that copy.
    pub seq: u64,
    pub at: u64,
    /// The person who took it out, hex.
    pub by: String,
    pub made_by: PublicKey,
    pub full_copy: bool,
    /// A copy that is not the home is full as of its last compare with the home (card T26): the
    /// home's commit and moment of that compare, and the home, hex.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub full_as_of: Option<FullAsOf>,
    pub files: Vec<FileEntry>,
    pub kinds: Vec<KindEntry>,
    pub attached: Vec<String>,
    /// Each carried row that uses an attached file by a use that names the row. An archive made before this field
    /// reads with none.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub attached_to: Vec<FileUse>,
    pub missing: Vec<Missing>,
    pub signature: Option<Signature>,
}

/// One row's use of an attached file: the row's table, its key in hex, and the file's hash in hex.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct FileUse {
    pub table: Name,
    pub key: String,
    pub file: String,
}

pub(crate) fn file_hash_hex(bytes: &[u8]) -> String {
    hex(&core_base::fingerprint::file_hash(bytes))
}

pub(crate) fn blob_file_name(hash: &BlobHash) -> String {
    format!("files/{}", hash.to_hex())
}

pub(crate) fn kind_file_name(kind: &Name) -> String {
    format!("kinds/{}.jsonl", kind.as_str())
}

/// JSON lines: one value per line, each line ending in a newline.
pub(crate) fn to_lines<T: Serialize>(items: &[T]) -> Vec<u8> {
    let mut out = Vec::new();
    for item in items {
        out.extend(serde_json::to_vec(item).expect("an archive line encodes"));
        out.push(b'\n');
    }
    out
}

pub(crate) fn from_lines<T: for<'a> Deserialize<'a>>(bytes: &[u8], file: &str, unreadable: Name) -> Result<Vec<T>, Refusal> {
    bytes
        .split(|b| *b == b'\n')
        .filter(|l| !l.is_empty())
        .map(|l| serde_json::from_slice(l).map_err(|_| Refusal::new(unreadable.clone(), format!("a line of {file} does not read"))))
        .collect()
}
