//! The vault archive: taken out from a view in an open form, and brought back in as one act of
//! the owner, in the fixed order of step 2, 3.2 item 4.

use super::open_form::{
    ACT_LAYOUT_NAMES_ACTOR, ActLine, FileEntry, FileUse, FullAsOf, KindEntry, Manifest,
    NOTE_BODY_NOT_READ, RowLine, SecretLine, blob_file_name, file_hash_hex, from_lines, hex,
    id_hex, id_unhex, kind_file_name, to_lines, unhex,
};
use super::pending::Pending;
use super::rows::{
    ArchiveTaken, BroughtBack, CopyStateRow, RetainedRow, RetainedState, TABLE_RETAINED,
    WhyRetained, archive_taken_draft, brought_back, brought_back_draft, brought_back_key,
    copy_state_draft, copy_state_expectation, retained_draft, retained_rows,
};
use super::{
    ARCHIVE_OUT_LIFE, ArchiveOutMove, ArchiveOutState, COPY_BACK_LIFE, CopyBackMove, CopyBackState,
    KindOfCopy, Missing, OpenForms, WORK_INDEX_OWED, WholeView, declaration, is_empty_place,
    is_made_again, words,
};
use crate::behind::Level;
use crate::holding::Carriage;
use crate::merge::{AnyMark, MergeRule, Merged, merge_rows};
use crate::reach::{KeptOut, MarkChain, is_mark_table, kept_out_by, kept_out_here};
use core_base::fingerprint::{Id, Purpose};
use core_base::register::{Name, Refusal};
use core_machine::{MachineId, MachinePart};
use core_memory::WayIn;
use core_rows::scope::{Moment, Place};
use core_rows::store::{
    Batch, BlobHash, Change, Draft, Expected, FromOwnArchive, KindDecl, Op, Row, RowKey, Stamp,
    View,
};
use core_secret::custody::CustodyRecord;
use core_secret::{KeyHandle, Keystore, PublicKey};
use core_vault::log::{Arrival, KIND_SIGNED_ACT, TABLE_ACT};
use core_vault::{ActId, SignedAct, VaultId, vault_id_of};
use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

pub const PURPOSE_ARCHIVE_MANIFEST: Purpose = Purpose::new("replica.archive_manifest");
pub const PURPOSE_ARCHIVE_ID: Purpose = Purpose::new("replica.archive_id");
pub const PURPOSE_BROUGHT_BACK: Purpose = Purpose::new("replica.brought_back");
pub const PURPOSE_PENDING_STAMP: Purpose = Purpose::new("replica.pending_stamp");

/// The form and version written in every manifest.
pub const ARCHIVE_FORM: &str = "oneiron.vault_archive";
pub const ARCHIVE_VERSION: u32 = 1;
/// The version of an archive at least one of whose rows names readers (the served floor). An archive whose rows
/// name none is written as [`ARCHIVE_VERSION`], byte for byte what a build from before writes and reads.
pub const ARCHIVE_VERSION_NAMES_READERS: u32 = 2;
pub const FILE_MANIFEST: &str = "manifest.json";
/// Every declaration of a kind the machine holds, those it keeps for removed packs included.
pub const FILE_CATALOGUE: &str = "catalogue.jsonl";
pub const FILE_LOG: &str = "authority-log.jsonl";
pub const FILE_SECRETS: &str = "secrets.jsonl";

/// The vault archive: files by name. The caller writes them to a folder and reads them back.
#[derive(Clone, PartialEq, Eq)]
pub struct VaultArchive {
    files: BTreeMap<String, Vec<u8>>,
}

impl VaultArchive {
    pub fn from_files(files: BTreeMap<String, Vec<u8>>) -> VaultArchive {
        VaultArchive { files }
    }
    pub fn files(&self) -> &BTreeMap<String, Vec<u8>> {
        &self.files
    }
    pub fn into_files(self) -> BTreeMap<String, Vec<u8>> {
        self.files
    }
    /// The archive's own id, the fingerprint of its manifest's bytes (Replica's record of the take-out names it);
    /// none for files with no manifest. What goes beside an archive is bound to it by this id.
    pub fn id(&self) -> Option<Id> {
        self.files
            .get(FILE_MANIFEST)
            .map(|manifest| Id::of(PURPOSE_ARCHIVE_ID, &[manifest]))
    }
}

impl fmt::Debug for VaultArchive {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_map()
            .entries(self.files.iter().map(|(n, b)| (n, b.len())))
            .finish()
    }
}

/// One of the owner's secrets, opened by the Gate through Secret's door for his own export. This
/// part never reaches into custody. The value is never shown by `Debug`.
#[derive(Clone, PartialEq, Eq)]
pub struct CarriedSecret {
    pub secret: Id,
    pub label: String,
    value: Vec<u8>,
}

impl CarriedSecret {
    pub fn new(secret: Id, label: impl Into<String>, value: Vec<u8>) -> CarriedSecret {
        CarriedSecret {
            secret,
            label: label.into(),
            value,
        }
    }
    pub fn expose(&self) -> &[u8] {
        &self.value
    }
}

impl fmt::Debug for CarriedSecret {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "CarriedSecret({}, {:?}, {} bytes)",
            self.secret.short(),
            self.label,
            self.value.len()
        )
    }
}

/// Large bytes a row uses, as the Gate found them in the Store: the bytes, or none when this
/// machine does not hold them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Attached {
    pub hash: BlobHash,
    pub bytes: Option<Vec<u8>>,
    /// The rows that use these bytes by a use that names the row (the Store's `blobs_of_row`): the manifest names
    /// each, so that the file comes back bound to its row and the row's reader reads it again.
    pub rows: Vec<RowKey>,
}

/// The attached files an export carries, from the bytes the Gate read from the Store's blob store
/// by hash (a map from hash to bytes, handed in: Replica holds no handle on the blob store). A
/// pair whose bytes are not the file of its hash is not carried: it is listed as missing, and the
/// archive still verifies. Which hashes to read is the Gate's: no row says which blob it uses.
// TRIAL[replica-28]: no row names the blob it uses (store-10), so the files an export carries are the ones handed in, each carried once, and each comes back with one use: a file two rows used comes back with one.
pub fn attached_files(files: &BTreeMap<BlobHash, Vec<u8>>) -> Vec<Attached> {
    files
        .iter()
        .map(|(hash, bytes)| Attached {
            hash: *hash,
            bytes: (BlobHash::of(bytes) == *hash).then(|| bytes.clone()),
            rows: Vec::new(),
        })
        .collect()
}

/// Whether the copy the archive is read from was proved full: the home now, or another copy as of
/// its last compare with the home (card T26, `home::judge_compare`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Fullness {
    ProvedFull,
    /// Full as of the home's point named in the record of the compare, signed by both.
    FullAsOf(super::Compared),
    NotProved(String),
}

/// May this copy give a whole archive? Judged from the values Replica has, so that the Gate does
/// not guess (gate-j1-7):
/// - a copy that has not joined: no (its rows are an image's or an archive's, bounds and nothing
///   more until it joins, RP-12, RP-16);
/// - the home machine: yes ("Only the home machine keeps everything", CROSS-ARCH-0024
///   `#path-e-residence`); so is the one machine of a vault no other machine is in;
/// - any other machine: full AS OF its last compare with the home (card T26) when its level is the
///   full copy (the one level that may become the home, [`crate::RESIDENCE_LEVELS`]), its Grant
///   reaches the whole vault unnarrowed, and it keeps a record of the compare with the home signed
///   by both (RP-11); else no, with the first reason that fails.
///
/// `level` is this machine's level in force (the Setting `machine.residence`, capped by its Grant,
/// as the Gate reads it for a peer) and `carries` its carriage now.
pub fn export_fullness(
    view: &dyn WholeView,
    machines: &MachinePart,
    me: MachineId,
    level: Level,
    carries: &Carriage,
) -> Fullness {
    let no = |why: String| Fullness::NotProved(why);
    if !super::copy_state(view).joined {
        return no(
            "this copy has not joined: what it holds came with an image or an archive".into(),
        );
    }
    let home = match machines.home() {
        Some(h) if h == me => return Fullness::ProvedFull,
        Some(h) => h,
        None if machines.everyone_in().iter().all(|m| *m == me) => return Fullness::ProvedFull,
        None => return no("no home machine is named, and other machines are in the vault".into()),
    };
    let row = crate::level_row(level);
    if !row.may_become_home {
        return no(format!(
            "this machine is set to hold \"{}\", which is not everything",
            row.name
        ));
    }
    if !carries.is_whole_vault() {
        return no("this machine's Grant does not reach the whole vault unnarrowed".into());
    }
    match super::last_compare(view, me, home) {
        Some(r) if super::judge_compare(view, machines, &r).is_ok() => {
            Fullness::FullAsOf(r.compared)
        }
        _ => no(
            "this copy keeps no record of a compare with the home machine signed by both (RP-11)"
                .into(),
        ),
    }
}

/// What the Gate hands to an export besides the view.
pub struct TakeOut<'a> {
    /// The table of declarations: every kind this machine knows, and the declarations it keeps for
    /// packs that were removed.
    pub kinds: &'a [KindDecl],
    pub open_forms: &'a dyn OpenForms,
    /// The owner's own secrets, opened by the Gate for his own export.
    pub secrets: &'a [CarriedSecret],
    pub secrets_not_opened: &'a [Id],
    pub attached: &'a [Attached],
    pub fullness: Fullness,
    pub at: Moment,
    /// The person who takes it out.
    pub by: Id,
}

/// What the Gate hands to an export for the kinds that declare their rows personal
/// (`KindDecl::personal_export_setting`): what the Gate read. This part reads no Setting and no
/// roster, and asks which large bytes a row uses only through `large_bytes_of`, a look-up the
/// Gate binds (handed on to `core_memory::erased_with`, which takes the same).
pub struct PersonalRows<'a> {
    /// The person a place names, or none for a place that is no one person's (its rows are carried).
    pub person_of: &'a dyn Fn(&Place) -> Option<Id>,
    /// The Setting keys whose value in force says an Owner's export carries members' rows. The
    /// Gate hands none for an exporter who is not an Owner: this part does not know who is one.
    pub settings_on: &'a BTreeSet<Name>,
    /// The staged large bytes a row uses (the Store's `blobs_of_row`).
    pub large_bytes_of: &'a dyn Fn(&RowKey) -> Vec<BlobHash>,
}

/// Rows of one member that an export carried only because the Setting their kind names is on: a
/// count, no content.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct MembersRowsCarried {
    pub setting: Name,
    pub kind: Name,
    pub person: Id,
    pub rows: u64,
}

/// An export taken: the files, Replica's record, and what the Gate owes for members' rows.
#[derive(Debug)]
pub struct TakenOut {
    pub archive: VaultArchive,
    /// The batch of Replica's record that an archive was taken.
    pub record: Batch,
    /// For the row the co-Owners read: every member's rows the export carried only because a
    /// Setting is on, per Setting, kind and person, sorted.
    pub carried_by_setting: Vec<MembersRowsCarried>,
    /// For the notice: each person named in `carried_by_setting`, once, sorted.
    pub members_to_tell: Vec<Id>,
}

/// The rows an export leaves out and the members' rows it carries under a Setting.
#[derive(Default)]
struct Judged {
    /// Each row left out: the member and the Setting of the personal row it goes with, and whether
    /// it is counted (a side row of Memory's is not).
    withheld: BTreeMap<RowKey, (Option<Id>, Name, bool)>,
    /// Each row of another member that its kind's Setting carries: the Setting and the member.
    carried: BTreeMap<RowKey, (Name, Id)>,
    /// The large bytes the rows left out use.
    large_bytes: BTreeSet<BlobHash>,
}

/// The kind and place a row is judged by: its own, or, for a row held retained (a row a bring-in
/// held back whole, with its kind, place and bytes), those of the row it holds.
fn judged_as(key: &RowKey, row: &Row) -> (Name, Place) {
    let held = (key.table == TABLE_RETAINED)
        .then(|| row.read_in_form::<RetainedRow>().ok())
        .flatten();
    held.map_or_else(|| (row.kind.clone(), row.place), |h| (h.kind, h.place))
}

/// Judges every row of a kind that declares its rows personal. A row whose place names the person
/// who takes the archive out, or no one person, is carried (W13). A row of another member is
/// carried when its kind's Setting is on, and counted for the log and the notice; otherwise it is
/// left out with what an erase of it would take (`core_memory::erased_with`: its parts, the rows
/// of the kinds its kind declares, what was derived from them, their lineage rows and archive
/// marks, the large bytes they use). A row among those whose place names the person who takes the
/// archive out is carried all the same, with its side rows and the large bytes it uses: the
/// exporter's own row goes out, never the member's row it hangs on (W13: the whole export is
/// never held back from its Owner). With no facts handed in, nobody is known to be the exporter:
/// every row of a personal kind is left out, and with them every attached file.
fn judge_personal(
    view: &dyn WholeView,
    rows: &[(RowKey, Row)],
    out: &TakeOut<'_>,
    facts: Option<&PersonalRows<'_>>,
) -> Judged {
    let mut j = Judged::default();
    let personal: BTreeMap<&Name, &Name> = out
        .kinds
        .iter()
        .filter_map(|k| Some((&k.name, k.personal_export_setting.as_ref()?)))
        .collect();
    if personal.is_empty() {
        return j;
    }
    let mut register = core_base::register::RegisterBuilder::new("kind");
    for k in out.kinds {
        let _ = register.declare(&k.name, k.name.clone(), k.clone());
    }
    let register = register.close();
    let no_bytes = |_: &RowKey| Vec::new();
    let large_bytes_of = facts.map_or(&no_bytes as &dyn Fn(&RowKey) -> Vec<BlobHash>, |f| {
        f.large_bytes_of
    });
    // W13: a row whose place names the person who takes the archive out is that person's own.
    let by_key: BTreeMap<&RowKey, &Row> = rows.iter().map(|(k, r)| (k, r)).collect();
    let exporters_own = |k: &RowKey| {
        facts
            .zip(by_key.get(k))
            .is_some_and(|(f, r)| (f.person_of)(&judged_as(k, r).1) == Some(out.by))
    };
    for (key, row) in rows {
        let (kind, place) = judged_as(key, row);
        let Some(setting) = personal.get(&kind).copied() else {
            continue;
        };
        let person = match facts.map(|f| ((f.person_of)(&place), f.settings_on.contains(setting))) {
            None => None,
            Some((None, _)) => continue,
            Some((Some(p), _)) if p == out.by => continue,
            Some((Some(p), true)) => {
                j.carried.insert(key.clone(), (setting.clone(), p));
                continue;
            }
            Some((Some(p), false)) => Some(p),
        };
        let with = core_memory::erased_with(
            view,
            &register,
            large_bytes_of,
            key,
            core_memory::Walk::Erase(core_memory::lineage::DERIVED_ON_ERASE),
        );
        j.large_bytes
            .extend(with.large_bytes.into_iter().chain(large_bytes_of(key)));
        // The row itself is left out whatever the statement holds: a row an erase already reached is not in it.
        for k in with
            .statement
            .keys()
            .into_iter()
            .filter(|k| !exporters_own(k))
            .chain([key.clone()])
        {
            for (side, counted) in [
                (core_memory::lineage_key(&k), false),
                (core_memory::archive_key_of(&k), false),
                (k, true),
            ] {
                let at = j
                    .withheld
                    .entry(side)
                    .or_insert_with(|| (person, setting.clone(), counted));
                at.2 |= counted;
            }
        }
    }
    // Large bytes a carried row also uses are carried: the exporter's own data is never held back.
    if !j.large_bytes.is_empty() {
        for (key, _) in rows.iter().filter(|(k, _)| !j.withheld.contains_key(k)) {
            for hash in large_bytes_of(key) {
                j.large_bytes.remove(&hash);
            }
        }
    }
    j
}

fn refuse(word: Name, why: impl Into<String>) -> Refusal {
    Refusal::new(word, why)
}

fn act_line(act: &SignedAct) -> ActLine {
    // An act that names no actor is written as every archive held it; one that names an actor says its layout.
    let (bytes, layout) = match act.to_layout_before_actor() {
        Some(bytes) => (bytes, None),
        None => (
            postcard::to_allocvec(act).expect("a signed act encodes"),
            Some(ACT_LAYOUT_NAMES_ACTOR),
        ),
    };
    ActLine {
        id: id_hex(&act.id().0),
        kind: act.body.kind.clone(),
        signer: id_hex(&act.body.signer.id()),
        seq: act.body.seq,
        parents: act.body.parents.iter().map(|p| id_hex(&p.0)).collect(),
        at: act.body.at.0,
        act: hex(&bytes),
        layout,
    }
}

/// Takes the whole vault out (step 3, 1.13, "The vault archive taken out"). Every row of every
/// kind goes out, also of packs that are not installed and of kinds this machine does not know;
/// nothing here holds the owner's export back: what is lacking is listed as missing, and the
/// export still goes out. The caller proves the caller; an export by anyone else follows that
/// person's Grant at the Gate (DESIGN.md part 5, "Not limits").
///
/// Gives the files and the batch of Replica's record that an archive was taken.
// TRIAL[cw2-x1-export-1]: the Gate's callers still call this, which hands no fact of whose a place is, so every row of a kind that declares its rows personal is left out and named in the manifest (the exporter's own too) until they move to [`take_out_judged`].
pub fn take_out(
    view: &dyn WholeView,
    out: &TakeOut<'_>,
    keystore: &Keystore,
    signer: &KeyHandle,
) -> Result<(VaultArchive, Batch), Refusal> {
    take_out_judged(view, out, None, keystore, signer).map(|t| (t.archive, t.record))
}

/// [`take_out`] with the facts for the kinds that declare their rows personal
/// (`KindDecl::personal_export_setting`; the design's chapter 6, "The releases: a closed list",
/// the Owner's whole export). A row of such a kind whose place names a member other than
/// `out.by` is carried only when the Setting its kind names is in `facts.settings_on`; otherwise
/// it is left out with what is erased with it (but for a row of the exporter's own among those,
/// which is carried), and the manifest names the count per kind and person and the Setting that
/// would carry it. The exporter's own rows, rows at a place that is
/// no one person's, and every row of a kind that declares nothing are carried as before. Rows
/// carried only because a Setting is on are answered for the log row and the notice, which the
/// Gate writes: nothing is written here. It reaches no row the view does not give, and no body
/// of a pack runs.
pub fn take_out_judged(
    view: &dyn WholeView,
    out: &TakeOut<'_>,
    facts: Option<&PersonalRows<'_>>,
    keystore: &Keystore,
    signer: &KeyHandle,
) -> Result<TakenOut, Refusal> {
    ARCHIVE_OUT_LIFE.go(
        ArchiveOutState::Vault,
        ArchiveOutMove::Export,
        ArchiveOutState::Vault,
    )?;
    let made_by = keystore.public(signer).ok_or_else(|| {
        refuse(
            words::SIGNER_KEY_NOT_HERE,
            "the key that signs the manifest is not here",
        )
    })?;
    let storage = core_rows::store::read_storage_id(view)
        .ok_or_else(|| refuse(words::NO_STORAGE_ID, "the store has had no first commit"))?;
    let vault = core_vault::log::identity(view).map(|i| i.vault);
    let mut files: BTreeMap<String, Vec<u8>> = BTreeMap::new();
    let mut missing = Vec::new();

    let acts = core_vault::log::acts(view);
    let order = core_vault::fold_order(&acts, &BTreeSet::new());
    let by_id: BTreeMap<ActId, &SignedAct> = acts.iter().map(|a| (a.id(), a)).collect();
    let lines: Vec<ActLine> = order
        .acts
        .iter()
        .chain(&order.unresolved)
        .filter_map(|id| by_id.get(id))
        .map(|a| act_line(a))
        .collect();
    files.insert(FILE_LOG.to_string(), to_lines(&lines));
    for (id, held) in core_vault::log::held_all(view) {
        let waits_for = held
            .reasons
            .iter()
            .flat_map(|r| match r {
                core_vault::HeldReason::MissingParents(ps) => {
                    ps.iter().map(|p| id_hex(&p.0)).collect()
                }
                _ => Vec::new(),
            })
            .collect();
        missing.push(Missing::ActHeldAside {
            act: id_hex(&id.0),
            waits_for,
        });
    }

    files.insert(FILE_CATALOGUE.to_string(), to_lines(out.kinds));

    let mut by_kind: BTreeMap<Name, (Vec<RowLine>, u64)> = BTreeMap::new();
    let mut carried_keys: BTreeSet<RowKey> = BTreeSet::new();
    let mut rows = 0u64;
    let mut names_readers = false;
    let every_row = view.every_row();
    let judged = judge_personal(view, &every_row, out, facts);
    let mut left_out: BTreeMap<(Name, Option<Id>, Name), u64> = BTreeMap::new();
    let mut carried: BTreeMap<(Name, Name, Id), u64> = BTreeMap::new();
    for (key, row) in every_row {
        if key.table == TABLE_ACT {
            continue;
        }
        if let Some((person, setting, counted)) = judged.withheld.get(&key) {
            if *counted {
                *left_out
                    .entry((judged_as(&key, &row).0, *person, setting.clone()))
                    .or_default() += 1;
            }
            continue;
        }
        // An index entry of a row left out holds its words: it is left out with it.
        if !judged.withheld.is_empty()
            && core_memory::index::entry_of(&key, &row)
                .is_some_and(|e| judged.withheld.contains_key(&e.row))
        {
            continue;
        }
        // Counted here, so that a row another member's row took out with it is not said to be carried.
        if let Some((setting, person)) = judged.carried.get(&key) {
            *carried
                .entry((setting.clone(), judged_as(&key, &row).0, *person))
                .or_default() += 1;
        }
        let body = out
            .open_forms
            .open_form(&row.kind, &row.body)
            .and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok());
        carried_keys.insert(key.clone());
        let entry = by_kind.entry(row.kind.clone()).or_default();
        entry.1 += u64::from(body.is_some());
        entry.0.push(RowLine {
            table: key.table.clone(),
            key: hex(&key.key),
            kind: row.kind.clone(),
            place: row.place,
            stamp: row.stamp,
            note: body.is_none().then(|| NOTE_BODY_NOT_READ.to_string()),
            body,
            bytes: hex(&row.body),
            readers: row.readers.clone(),
        });
        names_readers |= row.readers.is_some();
        rows += 1;
    }
    let mut kinds = Vec::new();
    for (kind, (lines, open)) in by_kind {
        let declared = out.kinds.iter().any(|k| k.name == kind);
        if !declared {
            missing.push(Missing::KindNotDeclared {
                kind: kind.clone(),
                rows: lines.len() as u64,
            });
        }
        let file = kind_file_name(&kind);
        kinds.push(KindEntry {
            kind,
            file: file.clone(),
            rows: lines.len() as u64,
            declared,
            open,
        });
        files.insert(file, to_lines(&lines));
    }

    if !out.secrets.is_empty() {
        let lines: Vec<SecretLine> = out
            .secrets
            .iter()
            .map(|s| SecretLine {
                secret: id_hex(&s.secret),
                label: s.label.clone(),
                value: hex(s.expose()),
            })
            .collect();
        files.insert(FILE_SECRETS.to_string(), to_lines(&lines));
    }
    for s in out.secrets_not_opened {
        missing.push(Missing::SecretNotOpened { secret: id_hex(s) });
    }
    for ((kind, person, setting), count) in left_out {
        missing.push(Missing::PersonalRowsWithheld {
            kind,
            person: person.map(|p| id_hex(&p)),
            rows: count,
            setting,
        });
    }
    let mut attached = Vec::new();
    let mut attached_to = Vec::new();
    // With no facts nothing says which file a row left out uses: then no file goes out, and each is listed.
    let no_file = facts.is_none() && !judged.withheld.is_empty();
    for a in out
        .attached
        .iter()
        .filter(|a| !judged.large_bytes.contains(&a.hash))
    {
        // Bytes that are not the file of their hash would make an archive that fails its own
        // verify: they are listed as missing instead (third pass).
        match a
            .bytes
            .as_ref()
            .filter(|b| !no_file && BlobHash::of(b) == a.hash)
        {
            Some(bytes) => {
                files.insert(blob_file_name(&a.hash), bytes.clone());
                attached.push(a.hash.to_hex());
                // Each carried row that uses the file, so that it comes back bound to that row.
                attached_to.extend(
                    a.rows
                        .iter()
                        .filter(|k| carried_keys.contains(*k))
                        .map(|k| FileUse {
                            table: k.table.clone(),
                            key: hex(&k.key),
                            file: a.hash.to_hex(),
                        }),
                );
            }
            None => missing.push(Missing::AttachedFileNotHere {
                hash: a.hash.to_hex(),
            }),
        }
    }
    // The export is never held back for a copy that is not proved full; the manifest says so.
    if let super::Fullness::NotProved(why) = &out.fullness {
        missing.push(Missing::NotProvedFull { why: why.clone() });
    }

    let entries = files
        .iter()
        .map(|(name, b)| FileEntry {
            name: name.clone(),
            hash: file_hash_hex(b),
            bytes: b.len() as u64,
        })
        .collect();
    let mut manifest = Manifest {
        form: ARCHIVE_FORM.to_string(),
        version: if names_readers {
            ARCHIVE_VERSION_NAMES_READERS
        } else {
            ARCHIVE_VERSION
        },
        vault: vault.map(|v| id_hex(&v.0)),
        storage: id_hex(&storage),
        seq: view.seq(),
        at: out.at.0,
        by: id_hex(&out.by),
        made_by,
        full_copy: !matches!(out.fullness, super::Fullness::NotProved(_)),
        full_as_of: match &out.fullness {
            super::Fullness::FullAsOf(c) => Some(FullAsOf {
                home: id_hex(&c.home.0),
                seq: c.seq,
                at: c.at.0,
            }),
            _ => None,
        },
        files: entries,
        kinds,
        attached,
        attached_to,
        missing,
        signature: None,
    };
    let unsigned = serde_json::to_vec(&manifest).expect("a manifest encodes");
    manifest.signature = Some(
        keystore
            .sign(signer, PURPOSE_ARCHIVE_MANIFEST, &unsigned)
            .ok_or_else(|| {
                refuse(
                    words::SIGNER_KEY_NOT_HERE,
                    "the key that signs the manifest is not here",
                )
            })?,
    );
    let manifest_bytes = serde_json::to_vec_pretty(&manifest).expect("a manifest encodes");
    let record = ArchiveTaken {
        manifest: Id::of(PURPOSE_ARCHIVE_ID, &[&manifest_bytes]),
        at: out.at,
        by: out.by,
        files: files.len() as u64 + 1,
        rows,
        missing: manifest.missing.len() as u64,
    };
    files.insert(FILE_MANIFEST.to_string(), manifest_bytes);
    let draft = archive_taken_draft(&record);
    let record = Batch::new()
        .expect(draft.key.clone(), Expected::Absent)
        .put(draft);
    let carried_by_setting: Vec<MembersRowsCarried> = carried
        .into_iter()
        .map(|((setting, kind, person), rows)| MembersRowsCarried {
            setting,
            kind,
            person,
            rows,
        })
        .collect();
    let members_to_tell: BTreeSet<Id> = carried_by_setting.iter().map(|c| c.person).collect();
    Ok(TakenOut {
        archive: VaultArchive { files },
        record,
        carried_by_setting,
        members_to_tell: members_to_tell.into_iter().collect(),
    })
}

/// An archive whose every file matched its manifest, whose manifest its maker signed, and whose
/// log roots the vault it names.
pub(crate) struct Verified {
    manifest: Manifest,
    id: Id,
    vault: Option<VaultId>,
    storage: Id,
    catalogue: Vec<KindDecl>,
    acts: Vec<SignedAct>,
    rows: Vec<(RowKey, Row)>,
    secrets: Vec<CarriedSecret>,
    attached: Vec<(BlobHash, Vec<u8>)>,
    attached_to: Vec<(RowKey, BlobHash)>,
}

fn unreadable(why: impl Into<String>) -> Refusal {
    refuse(words::ARCHIVE_UNREADABLE, why)
}

/// Verifies the whole archive before anything lands (step 2, 3.2 item 4): the manifest is signed
/// by the key it names; every file it lists is there with its fingerprint and nothing else is;
/// every line reads; every act of the log verifies; the log's first act fingerprints to the vault
/// the manifest names. Who made it is said by the key that signed (see [`bring_in`]).
pub fn verify_archive(archive: &VaultArchive) -> Result<PublicKey, Refusal> {
    verify(archive).map(|v| v.manifest.made_by)
}

pub(crate) fn verify(archive: &VaultArchive) -> Result<Verified, Refusal> {
    let files = &archive.files;
    let manifest_bytes = files
        .get(FILE_MANIFEST)
        .ok_or_else(|| unreadable("the archive has no manifest"))?;
    let manifest: Manifest = serde_json::from_slice(manifest_bytes)
        .map_err(|_| unreadable("the manifest does not read"))?;
    if manifest.form != ARCHIVE_FORM
        || ![ARCHIVE_VERSION, ARCHIVE_VERSION_NAMES_READERS].contains(&manifest.version)
    {
        return Err(unreadable("the manifest is of another form or version"));
    }
    let signature = manifest.signature.clone().ok_or_else(|| {
        refuse(
            words::ARCHIVE_NOT_SIGNED,
            "the manifest carries no signature",
        )
    })?;
    let mut unsigned = manifest.clone();
    unsigned.signature = None;
    let unsigned = serde_json::to_vec(&unsigned).expect("a manifest encodes");
    if !core_secret::verify(
        &manifest.made_by,
        PURPOSE_ARCHIVE_MANIFEST,
        &unsigned,
        &signature,
    ) {
        return Err(refuse(
            words::ARCHIVE_NOT_SIGNED,
            "the manifest's signature is not its maker's",
        ));
    }
    let listed: BTreeSet<&str> = manifest.files.iter().map(|f| f.name.as_str()).collect();
    for f in &manifest.files {
        let bytes = files
            .get(&f.name)
            .ok_or_else(|| unreadable(format!("the file {} is missing", f.name)))?;
        if bytes.len() as u64 != f.bytes || file_hash_hex(bytes) != f.hash {
            return Err(refuse(
                words::ARCHIVE_CHANGED,
                format!("the file {} does not match the manifest", f.name),
            ));
        }
    }
    if let Some(extra) = files
        .keys()
        .find(|n| n.as_str() != FILE_MANIFEST && !listed.contains(n.as_str()))
    {
        return Err(unreadable(format!(
            "the file {extra} is not in the manifest"
        )));
    }
    let file = |name: &str| {
        files
            .get(name)
            .ok_or_else(|| unreadable(format!("the file {name} is missing")))
    };

    let catalogue: Vec<KindDecl> = from_lines(
        file(FILE_CATALOGUE)?,
        FILE_CATALOGUE,
        words::ARCHIVE_UNREADABLE,
    )?;
    let mut acts = Vec::new();
    for line in from_lines::<ActLine>(file(FILE_LOG)?, FILE_LOG, words::ARCHIVE_UNREADABLE)? {
        // One layout for each act: the old one names no actor, the other is read only for an act that names one.
        let act: SignedAct = unhex(&line.act)
            .and_then(|b| match line.layout {
                None => SignedAct::from_layout_before_actor(&b),
                Some(ACT_LAYOUT_NAMES_ACTOR) => postcard::from_bytes(&b)
                    .ok()
                    .filter(|a: &SignedAct| a.body.actor.is_some()),
                Some(_) => None,
            })
            .ok_or_else(|| unreadable("an act of the log does not read"))?;
        if id_hex(&act.id().0) != line.id {
            return Err(refuse(
                words::ARCHIVE_NOT_SIGNED,
                "an act of the log does not verify",
            ));
        }
        acts.push(act);
    }
    // Each act counts as the vault's frame counts it, in the fold's order: a format-2 act by the pins an act before it
    // proved for its signer (the first act's, a root's pin act's, a hand-over's for the incoming root).
    if !core_vault::count_in_order(&order_acts(&acts)) {
        return Err(refuse(
            words::ARCHIVE_NOT_SIGNED,
            "an act of the log does not verify",
        ));
    }
    let vault = match &manifest.vault {
        Some(h) => {
            Some(VaultId(id_unhex(h).ok_or_else(|| {
                unreadable("the manifest's vault id does not read")
            })?))
        }
        None => None,
    };
    let first = acts.iter().find(|a| a.body.vault.is_none());
    if first.map(vault_id_of) != vault {
        return Err(refuse(
            words::ARCHIVE_WRONG_VAULT,
            "the log's first act does not root the vault the manifest names",
        ));
    }
    let storage = id_unhex(&manifest.storage)
        .ok_or_else(|| unreadable("the manifest's storage id does not read"))?;

    let mut rows = Vec::new();
    for entry in &manifest.kinds {
        let lines: Vec<RowLine> =
            from_lines(file(&entry.file)?, &entry.file, words::ARCHIVE_UNREADABLE)?;
        if lines.len() as u64 != entry.rows {
            return Err(unreadable(format!(
                "{} holds another count of rows than the manifest says",
                entry.file
            )));
        }
        for l in lines {
            if l.kind != entry.kind {
                return Err(unreadable(format!(
                    "{} holds a row of another kind",
                    entry.file
                )));
            }
            let key = unhex(&l.key).ok_or_else(|| unreadable("a row's key does not read"))?;
            let body = unhex(&l.bytes).ok_or_else(|| unreadable("a row's bytes do not read"))?;
            if l.readers.is_some() && manifest.version != ARCHIVE_VERSION_NAMES_READERS {
                return Err(unreadable(
                    "a row names readers in an archive of a version that holds none",
                ));
            }
            rows.push((
                RowKey::new(l.table, key),
                Row::new(l.kind, l.place, l.stamp, body).with_readers(l.readers),
            ));
        }
    }
    // One way of writing: version 2 only for an archive a row of which names readers.
    if manifest.version == ARCHIVE_VERSION_NAMES_READERS
        && !rows.iter().any(|(_, r)| r.readers.is_some())
    {
        return Err(unreadable(
            "an archive of the version that holds readers names none",
        ));
    }
    let mut secrets = Vec::new();
    if let Some(bytes) = files.get(FILE_SECRETS) {
        for l in from_lines::<SecretLine>(bytes, FILE_SECRETS, words::ARCHIVE_UNREADABLE)? {
            let secret =
                id_unhex(&l.secret).ok_or_else(|| unreadable("a secret's id does not read"))?;
            let value =
                unhex(&l.value).ok_or_else(|| unreadable("a secret's value does not read"))?;
            secrets.push(CarriedSecret::new(secret, l.label, value));
        }
    }
    let mut attached = Vec::new();
    for h in &manifest.attached {
        let bytes = file(&format!("files/{h}"))?;
        let hash = BlobHash(core_base::fingerprint::file_hash(bytes));
        if &hash.to_hex() != h {
            return Err(refuse(
                words::ARCHIVE_CHANGED,
                "an attached file does not match its name",
            ));
        }
        attached.push((hash, bytes.clone()));
    }
    let mut attached_to = Vec::new();
    for u in &manifest.attached_to {
        let key = unhex(&u.key)
            .ok_or_else(|| unreadable("the key of a row that uses a file does not read"))?;
        let (hash, _) = attached
            .iter()
            .find(|(h, _)| h.to_hex() == u.file)
            .ok_or_else(|| unreadable("a row uses a file the archive does not carry"))?;
        attached_to.push((RowKey::new(u.table.clone(), key), *hash));
    }
    let id = Id::of(PURPOSE_ARCHIVE_ID, &[manifest_bytes]);
    Ok(Verified {
        manifest,
        id,
        vault,
        storage,
        catalogue,
        acts,
        rows,
        secrets,
        attached,
        attached_to,
    })
}

/// What the Gate hands to the bringing in of an archive.
pub struct BringIn<'a> {
    /// This machine's table of declarations.
    pub kinds: &'a [KindDecl],
    /// The keys the Gate holds as the owner's: the key the acting owner proved now, where the
    /// fold (of this vault, or of the archive's own log on an empty store) says it is an owner's.
    pub owner_keys: &'a BTreeSet<PublicKey>,
    pub now: Moment,
    /// The acting owner.
    pub by: Id,
}

/// The steps of bringing an archive in, in their fixed order (step 2, 3.2 item 4).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BringInStep {
    AuthorityLogAndStandingGrants,
    Rows,
    PlainLinks,
    LinksWithBothEnds,
    IndexMarkers,
    Schedules,
    /// Replica's record (the receipt's content) and, for the owner's own, the copy's state.
    Record,
}

/// What came back and what was retained ("The restore report names what came back").
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BringInReport {
    pub brought_back: Id,
    pub own: bool,
    /// The archive was made by this same copy (same storage id).
    pub same_install: bool,
    pub acts: u64,
    pub acts_held_aside: u64,
    pub came_back: BTreeMap<Name, u64>,
    pub retained: BTreeMap<Name, u64>,
    /// Rows made again on this machine, never landed (indexes, the log's heads, a copy's state).
    pub made_again: BTreeMap<Name, u64>,
    /// Rows that do not come back: erased here since, or custody rows (the secrets come back
    /// through Secret's door from the archive's secrets file).
    pub not_landed: BTreeMap<Name, u64>,
    pub missing_in_archive: Vec<Missing>,
    pub secrets: u64,
}

/// The act of bringing an archive in: the report, the batches in their order, and the values the
/// Gate passes on (the owner's secrets to Secret's put, the attached files to the Store's staging).
/// The Gate joins the batches in this order into one commit: "It passes the Gate once".
#[derive(Debug)]
pub struct BroughtIn {
    pub report: BringInReport,
    pub steps: Vec<(BringInStep, Batch)>,
    pub secrets: Vec<CarriedSecret>,
    pub attached: Vec<(BlobHash, Vec<u8>)>,
    /// The rows the manifest names as using an attached file: the Gate binds each file to those of them that land
    /// (`Op::UseBlobFor`), so the row's reader reads its bytes again.
    pub attached_to: Vec<(RowKey, BlobHash)>,
    /// The stamp each landed row had in the copy it came from (second pass).
    pub first_stamps: BTreeMap<RowKey, Stamp>,
    /// For each secret the archive carries (by its id), the custody record the archive carried for
    /// it: its place, bindings, placement and paid flag, which Secret's put needs and
    /// [`CarriedSecret`] does not keep (gate-j1-9). Its sealed versions are of the old keystore
    /// and open nothing here. A secret with no record here has none in the archive.
    pub custody: BTreeMap<Id, CustodyRecord>,
}

impl BroughtIn {
    /// Every step's batch, joined in order. Its rows take the stamp of the act that brings them.
    pub fn batch(&self) -> Batch {
        self.steps
            .iter()
            .fold(Batch::new(), |b, (_, s)| b.and(s.clone()))
    }
    /// The one change of the act, with each landed row under the stamp it had in the copy it came
    /// from and every other row under `stamp`, as [`crate::Taken::into_change`] does for a row that
    /// arrives from a peer.
    pub fn into_change(&self, stamp: &Stamp) -> Change {
        with_first_stamps(self.batch(), stamp, &self.first_stamps)
    }
    /// The attached files that come back with the owner's own archive, for the Gate to stage in
    /// the Store (`WriteHandle::stage_blob`) before the commit. Someone else's archive brings
    /// none in: its rows are retained, and the approval is a batch, which cannot name a blob
    /// (store-10).
    pub fn files_to_stage(&self) -> &[(BlobHash, Vec<u8>)] {
        if self.report.own { &self.attached } else { &[] }
    }
}

/// The change of a batch whose landed rows keep their first stamps.
// TRIAL[replica-copies-13]: a Batch carries no stamp; the live part kept each arriving row's stamp beside the batch (replica-1), this part had let the act's stamp replace it, and a restored row then wins every later-stamp merge against what peers wrote after the copy was taken. Joined: both halves give the Gate a change with the rows' own stamps.
pub(crate) fn with_first_stamps(
    batch: Batch,
    stamp: &Stamp,
    first: &BTreeMap<RowKey, Stamp>,
) -> Change {
    let mut change = Change::from_batch(batch, stamp);
    for op in &mut change.ops {
        if let Op::Put { key, row } = op
            && let Some(s) = first.get(key)
        {
            row.stamp = *s;
        }
    }
    change
}

enum Bucket {
    Grant,
    Row,
    PlainLink,
    BothEnds,
    MadeAgain,
    Custody,
}

fn standing_grant(row: &Row) -> bool {
    use core_grant::rows::GrantRow;
    matches!(
        row.read::<GrantRow>(),
        Some(
            GrantRow::Vault {
                state: core_grant::GrantState::Standing,
                ..
            } | GrantRow::OwnData {
                state: core_grant::GrantState::Standing,
                ..
            }
        )
    )
}

fn bucket(key: &RowKey, row: &Row, decl: Option<&KindDecl>) -> Bucket {
    if key.table == core_secret::custody::TABLE_CUSTODY
        || key.table == core_secret::custody::TABLE_LEND
    {
        return Bucket::Custody;
    }
    if decl.is_some_and(is_made_again) {
        return Bucket::MadeAgain;
    }
    if row.kind == core_grant::rows::KIND_GRANT && standing_grant(row) {
        return Bucket::Grant;
    }
    if row.kind == core_rows::memory::KIND_LINEAGE {
        return Bucket::PlainLink;
    }
    if row.kind == core_memory::shapes::KIND_EDGE {
        return Bucket::BothEnds;
    }
    Bucket::Row
}

fn count(map: &mut BTreeMap<Name, u64>, kind: &Name) {
    *map.entry(kind.clone()).or_default() += 1;
}

/// The rows of one step as they are written: landed, or retained under the record.
struct Landing<'a> {
    base: &'a dyn View,
    id: Id,
    report: BringInReport,
    landed: Vec<(RowKey, Name)>,
    /// Rows a mark of the archive itself keeps out: they never land beside it.
    kept_out: KeptOut,
    first_stamps: BTreeMap<RowKey, Stamp>,
    /// `BothStand` targets declared `FromOwnArchive::RetainedNotLive`, whose surviving
    /// `version_beside`, companion lineage/holders, and `versions_seen` rows must also be retained.
    retained_both_stand_targets: BTreeSet<RowKey>,
}

impl Landing<'_> {
    fn land(&mut self, batch: Batch, key: &RowKey, row: &Row) -> Batch {
        // ME-9: what an erase destroyed never comes back, by an image or an archive; and a delete
        // mark, here or in the archive itself, keeps its row out by this way in too (RP-3).
        if kept_out_here(self.base, key, &row.stamp, WayIn::RestoreFromBackup).is_err()
            || self.kept_out.keeps_out(key, &row.stamp)
        {
            count(&mut self.report.not_landed, &row.kind);
            return batch;
        }
        count(&mut self.report.came_back, &row.kind);
        self.landed.push((key.clone(), row.kind.clone()));
        self.first_stamps.insert(key.clone(), row.stamp);
        // TRIAL[replica-copies-13]: a Batch carries no stamp, so a row brought back is stamped by this act; its first stamp stays in the archive file.
        // The row's readers come back with it; the restored stamp does not clear them (`Draft::stamped`).
        let draft = Draft::new(key.clone(), row.kind.clone(), row.place, row.body.clone())
            .with_readers(row.readers.clone());
        batch.expect(key.clone(), Expected::Absent).put(draft)
    }

    fn retain(&mut self, batch: Batch, key: &RowKey, row: &Row, why: WhyRetained) -> Batch {
        count(&mut self.report.retained, &row.kind);
        let body = RetainedRow {
            brought_back: self.id,
            key: key.clone(),
            kind: row.kind.clone(),
            place: row.place,
            stamp: row.stamp,
            body: row.body.clone(),
            why,
            readers: row.readers.clone(),
        };
        let draft = retained_draft(&body);
        batch.expect(draft.key.clone(), Expected::Absent).put(draft)
    }

    /// The owner's own archive brings each kind back as it declared (ARCHIVE-RESTORE-LIVE = B). A
    /// kind no declaration names lands untouched: it is shown to nobody until its declaration
    /// arrives (ST-7; step 2, 4.5 item 4).
    fn is_retained_both_stand_row(&self, key: &RowKey) -> bool {
        if self.retained_both_stand_targets.contains(key) {
            return true;
        }
        if let Some(target) = crate::versions_beside::row_of_seen_key(key) {
            return self.retained_both_stand_targets.contains(&target);
        }
        if let Some((target, _)) = crate::versions_beside::parse_version_beside_key(key) {
            return self.retained_both_stand_targets.contains(&target);
        }
        if let Some(owner) =
            core_memory::row_of_lineage_key(key).or_else(|| core_memory::row_of_holders_key(key))
        {
            return self.retained_both_stand_targets.contains(&owner)
                || crate::versions_beside::parse_version_beside_key(&owner)
                    .is_some_and(|(t, _)| self.retained_both_stand_targets.contains(&t));
        }
        false
    }

    fn by_class(
        &mut self,
        batch: Batch,
        key: &RowKey,
        row: &Row,
        decl: Option<&KindDecl>,
    ) -> Batch {
        // CHOICE[C69]: what a row does on the way back in is its kind's declared class.
        // TRIAL[replica-copies-11]: a kind that stays on one machine still lands from the owner's archive (his schedules come back live); RP-16 and #10250 rest on each kind's class.
        // TRIAL[replica-copies-15]: the ruling's retained rows are per row (money bound to the old host account, pending legal-hold erases); a kind can only declare per kind.
        // TRIAL[replica-copies-14]: "a compute period whose seed is still sealed stays home" has no declared form and is not carried.
        // TRIAL[replica-copies-18]: a kind no declaration names lands untouched (shown to nobody); over a live vault the same kind refuses on a difference.
        if self.is_retained_both_stand_row(key)
            || decl.map(|d| d.from_own_archive) == Some(FromOwnArchive::RetainedNotLive)
        {
            if kept_out_here(self.base, key, &row.stamp, WayIn::RestoreFromBackup).is_err()
                || self.kept_out.keeps_out(key, &row.stamp)
            {
                count(&mut self.report.not_landed, &row.kind);
                return batch;
            }
            return self.retain(batch, key, row, WhyRetained::KindRetainedNotLive);
        }
        self.land(batch, key, row)
    }
}

/// Brings an archive in: one act of the owner, in the fixed order of step 2, 3.2 item 4.
///
/// The whole archive is verified first and nothing lands if that fails. The owner's own archive
/// (its manifest signed by a key the Gate holds as his, and of this copy's vault if it has one)
/// lands only into an empty place, and the copy is then "restored, not joined". An archive from
/// someone else is retained whole until the owner approves ([`approve_retained`]) or drops it.
// CHOICE[C45]: one act of the owner through the Gate, in a fixed order, with one record of what came back.
// TRIAL[join-civil]: the Gate's three callers build `BringIn` and call this; it hands Schedule no zone rules, so an archive holding a wall-time job refuses as a whole with `schedule.zone_not_known` until the callers move to [`bring_in_with_zones`].
pub fn bring_in(
    view: &dyn WholeView,
    archive: &VaultArchive,
    cx: &BringIn<'_>,
) -> Result<BroughtIn, Refusal> {
    bring_in_with_zones(view, archive, cx, &core_schedule::NO_ZONE)
}

/// [`bring_in`] with the zone rules this machine knows, handed to Schedule's rebase: a stored wall
/// time whose zone is not among them refuses the whole bringing in with Schedule's word
/// (`schedule.zone_not_known`), and nothing is written.
pub fn bring_in_with_zones(
    view: &dyn WholeView,
    archive: &VaultArchive,
    cx: &BringIn<'_>,
    zones: &core_schedule::KnownZones,
) -> Result<BroughtIn, Refusal> {
    let v = verify(archive)?;
    let storage = core_rows::store::read_storage_id(view)
        .ok_or_else(|| refuse(words::NO_STORAGE_ID, "the store has had no first commit"))?;
    let here_vault = core_vault::log::identity(view).map(|i| i.vault);
    // TRIAL[replica-copies-5]: "who made it" has only the manifest's signer to go on; whether that key is the owner's is handed in.
    let own = cx.owner_keys.contains(&v.manifest.made_by)
        && (here_vault.is_none() || here_vault == v.vault);
    let id = Id::of(
        PURPOSE_BROUGHT_BACK,
        &[
            &v.id.to_stored(),
            &storage.to_stored(),
            &cx.now.0.to_le_bytes(),
        ],
    );
    let stamp = Stamp {
        who: cx.by,
        when: cx.now,
        basis: Id::of(PURPOSE_PENDING_STAMP, &[&id.to_stored()]),
        machine: storage,
    };
    let report = BringInReport {
        brought_back: id,
        own,
        same_install: v.storage == storage,
        acts: 0,
        acts_held_aside: 0,
        came_back: BTreeMap::new(),
        retained: BTreeMap::new(),
        made_again: BTreeMap::new(),
        not_landed: BTreeMap::new(),
        missing_in_archive: v.manifest.missing.clone(),
        secrets: v.secrets.len() as u64,
    };
    let kept_out = kept_out_by(v.rows.iter().map(|(k, r)| (k, r)));
    let mut l = Landing {
        base: view,
        id,
        report,
        landed: Vec::new(),
        kept_out,
        first_stamps: BTreeMap::new(),
        retained_both_stand_targets: BTreeSet::new(),
    };
    let mut p = Pending::new(view, stamp);
    let mut steps = Vec::new();

    if !own {
        COPY_BACK_LIFE.go(
            CopyBackState::ArchiveFromSomeoneElse,
            CopyBackMove::BringIn,
            CopyBackState::Retained,
        )?;
        let mut b = Batch::new();
        for act in &v.acts {
            let row = Row::new(
                KIND_SIGNED_ACT,
                core_vault::log::log_place(),
                stamp,
                core_vault::log::act_row_body(act),
            );
            b = l.retain(
                b,
                &RowKey::by_id(TABLE_ACT, act.id().0),
                &row,
                WhyRetained::ArchiveFromSomeoneElse,
            );
        }
        for (key, row) in &v.rows {
            b = l.retain(b, key, row, WhyRetained::ArchiveFromSomeoneElse);
        }
        steps.push((BringInStep::Rows, p.take(b)));
        let record = record_of(&l, &v, cx);
        let draft = brought_back_draft(&record);
        steps.push((
            BringInStep::Record,
            p.take(
                Batch::new()
                    .expect(draft.key.clone(), Expected::Absent)
                    .put(draft),
            ),
        ));
        let custody = custody_of(&v);
        return Ok(BroughtIn {
            report: l.report,
            steps,
            secrets: v.secrets,
            attached: v.attached,
            attached_to: v.attached_to,
            first_stamps: BTreeMap::new(),
            custody,
        });
    }

    if !is_empty_place(view) {
        return Err(refuse(
            words::NOT_AN_EMPTY_PLACE,
            "the owner's archive comes back into an empty store only",
        ));
    }
    COPY_BACK_LIFE.go(
        CopyBackState::OwnArchiveVerified,
        CopyBackMove::BringIn,
        CopyBackState::RestoredNotJoined,
    )?;

    let sanitized_rows = super::sanitize_empty_copy_both_stand(&v.rows, &l.kept_out);
    let rows_in_force: &[(RowKey, Row)] = match &sanitized_rows {
        Some((rows, dropped)) => {
            for kind in dropped {
                count(&mut l.report.not_landed, kind);
            }
            rows.as_slice()
        }
        None => v.rows.as_slice(),
    };

    let is_retained_both_stand_kind = |kind: &Name| {
        declaration(cx.kinds, &v.catalogue, kind).is_some_and(|d| {
            d.from_own_archive == FromOwnArchive::RetainedNotLive
                && d.written_apart == core_rows::store::WrittenApart::BothStand
        })
    };
    for (key, row) in v.rows.iter().chain(rows_in_force.iter()) {
        if is_retained_both_stand_kind(&row.kind) {
            l.retained_both_stand_targets.insert(key.clone());
        } else if key.table == crate::versions_beside::TABLE_VERSION_BESIDE
            && let Ok(vb) = row.read_in_form::<crate::versions_beside::VersionBeside>()
            && is_retained_both_stand_kind(&vb.row.kind)
        {
            l.retained_both_stand_targets.insert(vb.key);
        } else if key.table == core_memory::shapes::TABLE_MARK
            && let Some(target) = crate::unit::marked_by(key)
            && let Some(kind) = row
                .read::<core_memory::Mark>()
                .and_then(|m| m.kept_kind().cloned())
            && is_retained_both_stand_kind(&kind)
        {
            l.retained_both_stand_targets.insert(target);
        }
    }
    for (key, _) in rows_in_force {
        if let Some(target) = crate::versions_beside::row_of_seen_key(key)
            && !l.retained_both_stand_targets.contains(&target)
        {
            let mut table_bs_decls: Vec<&KindDecl> = cx
                .kinds
                .iter()
                .filter(|d| {
                    d.table == target.table
                        && d.written_apart == core_rows::store::WrittenApart::BothStand
                })
                .collect();
            for d in &v.catalogue {
                if d.table == target.table
                    && d.written_apart == core_rows::store::WrittenApart::BothStand
                    && !table_bs_decls.iter().any(|h| h.name == d.name)
                {
                    table_bs_decls.push(d);
                }
            }
            if !table_bs_decls.is_empty()
                && table_bs_decls
                    .iter()
                    .all(|d| d.from_own_archive == FromOwnArchive::RetainedNotLive)
            {
                l.retained_both_stand_targets.insert(target);
            }
        }
    }

    let mut grants = Vec::new();
    let mut plain = Vec::new();
    let mut both_ends = Vec::new();
    let mut others = Vec::new();
    for (key, row) in rows_in_force {
        let decl = declaration(cx.kinds, &v.catalogue, &row.kind);
        match bucket(key, row, decl) {
            Bucket::Grant => grants.push((key, row, decl)),
            Bucket::Row => others.push((key, row, decl)),
            Bucket::PlainLink => plain.push((key, row, decl)),
            Bucket::BothEnds => both_ends.push((key, row, decl)),
            Bucket::MadeAgain => count(&mut l.report.made_again, &row.kind),
            Bucket::Custody => count(&mut l.report.not_landed, &row.kind),
        }
    }

    // 1. The authority log, through the frame (never as raw rows), and the owner's standing Grants.
    // Each use of a Grant at the restore with a receipt of its own (#9707) is the Gate's: it folds these acts in the commit.
    let ordered = order_acts(&v.acts);
    let (log, arrivals) = core_vault::log::append_many(&p, &ordered)?;
    l.report.acts = arrivals
        .iter()
        .filter(|(_, a)| *a == Arrival::Framed)
        .count() as u64;
    l.report.acts_held_aside = arrivals.len() as u64 - l.report.acts;
    let mut b = log;
    for (key, row, decl) in grants {
        b = l.by_class(b, key, row, decl);
    }
    steps.push((BringInStep::AuthorityLogAndStandingGrants, p.take(b)));

    // 2. The rows.
    let mut b = Batch::new();
    for (key, row, decl) in others {
        b = l.by_class(b, key, row, decl);
    }
    steps.push((BringInStep::Rows, p.take(b)));

    // 3. Plain links.
    let mut b = Batch::new();
    for (key, row, decl) in plain {
        b = l.by_class(b, key, row, decl);
    }
    steps.push((BringInStep::PlainLinks, p.take(b)));

    // 4. Links that need both ends present (#9131): the ends are looked for in what has landed.
    // TRIAL[replica-copies-6]: a kind cannot declare that it is a link or which ends it needs; only Memory's lineage and edges are known as links.
    let mut b = Batch::new();
    for (key, row, decl) in both_ends {
        let ends = row
            .read::<core_memory::shapes::EdgeBody>()
            .is_some_and(|e| {
                p.get(&core_memory::shapes::entity_key(e.from)).is_some()
                    && p.get(&core_memory::shapes::entity_key(e.to)).is_some()
            });
        b = if ends {
            l.by_class(b, key, row, decl)
        } else {
            l.retain(b, key, row, WhyRetained::LinkWithoutBothEnds)
        };
    }
    steps.push((BringInStep::LinksWithBothEnds, p.take(b)));

    // 5. The markers for what the indexes owe.
    steps.push((
        BringInStep::IndexMarkers,
        p.take(index_markers(&l.landed, cx.kinds, &v.catalogue)),
    ));

    // 6. Schedules counted on from now (SC-4).
    steps.push((
        BringInStep::Schedules,
        p.take(core_schedule::rebase_with_zones(&p, cx.now, zones)?),
    ));

    // 7. The record, and the copy's state: restored, not joined (RP-12).
    let record = record_of(&l, &v, cx);
    let draft = brought_back_draft(&record);
    let state = CopyStateRow {
        storage,
        joined: false,
        image_of: v.storage,
        brought_back: id,
        enrolment: None,
        joined_by: None,
    };
    let (state_key, state_is) = copy_state_expectation(view);
    let b = Batch::new()
        .expect(draft.key.clone(), Expected::Absent)
        .put(draft)
        .expect(state_key, state_is)
        .put(copy_state_draft(&state));
    steps.push((BringInStep::Record, p.take(b)));
    let custody = custody_of(&v);
    Ok(BroughtIn {
        report: l.report,
        steps,
        secrets: v.secrets,
        attached: v.attached,
        attached_to: v.attached_to,
        first_stamps: l.first_stamps,
        custody,
    })
}

/// The custody record the archive carried for each of its secrets, by the secret's id.
fn custody_of(v: &Verified) -> BTreeMap<Id, CustodyRecord> {
    let wanted: BTreeSet<Id> = v.secrets.iter().map(|s| s.secret).collect();
    v.rows
        .iter()
        .filter(|(k, _)| k.table == core_secret::custody::TABLE_CUSTODY)
        .filter_map(|(_, r)| r.read::<CustodyRecord>())
        .filter(|r| wanted.contains(&r.id.0))
        .map(|r| (r.id.0, r))
        .collect()
}

fn order_acts(acts: &[SignedAct]) -> Vec<SignedAct> {
    let order = core_vault::fold_order(acts, &BTreeSet::new());
    let by_id: BTreeMap<ActId, &SignedAct> = acts.iter().map(|a| (a.id(), a)).collect();
    order
        .acts
        .iter()
        .chain(&order.unresolved)
        .filter_map(|id| by_id.get(id).map(|a| (*a).clone()))
        .collect()
}

/// The markers for what the indexes owe for the rows a copy brought back: a row of a kind that
/// declares an index, and an edit of an entity's document (its entity's entry holds its words).
/// A way back in lands many rows in one commit, and Memory's `index_arrived` keeps one upkeep per
/// call, so the entries are made at `tick`, one row per commit, from these markers.
pub(crate) fn index_markers(
    landed: &[(RowKey, Name)],
    here: &[KindDecl],
    carried: &[KindDecl],
) -> Batch {
    let mut b = Batch::new();
    for (key, kind) in landed {
        if crate::receive::owes_index(declaration(here, carried, kind), &key.table) {
            b = b.owe(WORK_INDEX_OWED, core_memory::index::encode_row_key(key));
        }
    }
    b
}

fn record_of(l: &Landing<'_>, v: &Verified, cx: &BringIn<'_>) -> BroughtBack {
    let retained: u64 = l.report.retained.values().sum();
    BroughtBack {
        id: l.id,
        from: KindOfCopy::VaultArchive,
        own: l.report.own,
        source_storage: v.storage,
        content: v.id,
        at: cx.now,
        by: cx.by,
        came_back: l.report.came_back.values().sum(),
        retained,
        retained_state: if retained > 0 {
            RetainedState::Open
        } else {
            RetainedState::Nothing
        },
    }
}

fn open_record(view: &dyn View, id: Id) -> Result<(Row, BroughtBack), Refusal> {
    match brought_back(view, id) {
        Some((row, rec)) if rec.retained_state == RetainedState::Open => Ok((row, rec)),
        _ => Err(refuse(
            words::NOTHING_RETAINED,
            "no retained rows of this record wait for the owner",
        )),
    }
}

/// The owner approves what a copy brought back holds retained: each row comes into force at its
/// own key. A live row at that key stands; a row a mark here keeps out (an erase, ME-9; a delete,
/// RP-3), or a mark among the retained rows keeps out, never comes back; a signed act never comes
/// into force as a row (only the frame takes an act in), so it is dropped. A retained mark joins
/// the mark here by strength (a mark never weakens), and a mark that keeps a row out takes that
/// row out here, with what it reaches on this machine, as if it had arrived from a peer.
///
/// A row that comes into force KEEPS THE STAMP IT HAD in the copy (need ART-N5): the stamp it was judged by is the
/// stamp it lands with ([`Approved::into_change`]). Stamped by the approving act instead, a row of a backup that
/// predates a delete would outlive the delete's mark (ordered by stamps) on a machine the mark has not reached yet,
/// and be served again on every machine.
pub fn approve_retained(view: &dyn View, id: Id, kinds: &[KindDecl]) -> Result<Approved, Refusal> {
    let (row, mut rec) = open_record(view, id)?;
    COPY_BACK_LIFE.go(
        CopyBackState::Retained,
        CopyBackMove::Approve,
        CopyBackState::InForce,
    )?;
    let mut b = Batch::new().expect(brought_back_key(id), Expected::Version(row.version()));
    let retained = retained_rows(view, id);
    let as_rows: Vec<(RowKey, Row)> = retained
        .iter()
        .map(|(_, r)| {
            (
                r.key.clone(),
                Row::new(r.kind.clone(), r.place, r.stamp, r.body.clone())
                    .with_readers(r.readers.clone()),
            )
        })
        .collect();
    let kept_by_copy = kept_out_by(as_rows.iter().map(|(k, r)| (k, r)));
    let mut chain = MarkChain::new(view);
    let mut landed = Vec::new();
    let mut first_stamps = BTreeMap::new();
    let mut handled_both_stand: BTreeSet<RowKey> = BTreeSet::new();
    let mut removed_both_stand: Vec<RowKey> = Vec::new();
    let mut removed_companions: Vec<RowKey> = Vec::new();

    // Pre-pass: join live BothStand rows atomically with the archive's `versions_seen`,
    // `version_beside`, delete marks, and isolated lineage/holders companions so the main loop
    // never emits raw unmerged puts, re-applies stale delete marks, or cross-wires companions.
    let retained_by_key: BTreeMap<RowKey, Row> = as_rows.iter().cloned().collect();
    let mut both_stand_targets: BTreeSet<RowKey> = BTreeSet::new();
    for (rk, rr) in &retained_by_key {
        if let Some(target) = crate::versions_beside::row_of_seen_key(rk) {
            both_stand_targets.insert(target);
        } else if let Some((target, _)) = crate::versions_beside::parse_version_beside_key(rk) {
            both_stand_targets.insert(target);
        } else if kinds
            .iter()
            .find(|d| d.name == rr.kind)
            .is_some_and(|d| d.written_apart == core_rows::store::WrittenApart::BothStand)
        {
            both_stand_targets.insert(rk.clone());
        } else if is_mark_table(rk)
            && let Some(target) = crate::unit::marked_by(rk)
            && (rk.table == crate::TABLE_DELETE_MARK
                || matches!(
                    rr.read::<core_memory::Mark>(),
                    Some(core_memory::Mark::Deleted { .. })
                ))
            && (view
                .get(&target)
                .and_then(|lr| kinds.iter().find(|d| d.name == lr.kind))
                .is_some_and(|d| d.written_apart == core_rows::store::WrittenApart::BothStand)
                || view
                    .get(&crate::versions_beside::seen_key(&target))
                    .is_some()
                || !crate::versions_beside::read_beside(view, &target).is_empty())
        {
            both_stand_targets.insert(target);
        }
    }

    for target in &both_stand_targets {
        let sk = crate::versions_beside::seen_key(target);
        let prefix = crate::versions_beside::version_beside_prefix(target);
        let arch_vb_keys: Vec<RowKey> = retained_by_key
            .keys()
            .filter(|k| {
                k.table == crate::versions_beside::TABLE_VERSION_BESIDE
                    && k.key.starts_with(&prefix)
                    && crate::versions_beside::parse_version_beside_key(k)
                        .is_some_and(|(t, _)| t == *target)
            })
            .cloned()
            .collect();
        let live_row = view.get(target);
        let live_seen = view.get(&sk);
        let live_beside = crate::versions_beside::read_beside(view, target);

        let mem_mk = core_memory::mark_key_of(target);
        let arch_erased = retained_by_key.get(&mem_mk).is_some_and(|r| {
            matches!(
                r.read::<core_memory::Mark>(),
                Some(core_memory::Mark::Erased { .. })
            )
        });
        if arch_erased || core_memory::admit_way_in(view, target, WayIn::RestoreFromBackup).is_err()
        {
            handled_both_stand.insert(target.clone());
            handled_both_stand.insert(core_memory::lineage_key(target));
            handled_both_stand.insert(core_memory::holders_key(target));
            handled_both_stand.insert(sk);
            for vk in &arch_vb_keys {
                handled_both_stand.insert(vk.clone());
                handled_both_stand.insert(core_memory::lineage_key(vk));
                handled_both_stand.insert(core_memory::holders_key(vk));
            }
            continue;
        }

        let local_state = crate::versions_beside::read_local_state(view, target);
        let local_live_id = live_row
            .as_ref()
            .map(crate::versions_beside::VersionId::of_row);
        let local_beside_map: BTreeMap<crate::versions_beside::VersionId, RowKey> = live_beside
            .iter()
            .map(|(vk, vid, _)| (*vid, vk.clone()))
            .collect();
        let mut arr_state = crate::versions_beside::KeyState::default();
        let mut arch_live_id: Option<crate::versions_beside::VersionId> = None;
        let mut any_kept_out = false;
        if let Some(ar) = retained_by_key.get(target) {
            if !kept_by_copy.keeps_out(target, &ar.stamp) {
                let vid = crate::versions_beside::VersionId::of_row(ar);
                arch_live_id = Some(vid);
                arr_state.record(vid.machine, vid.moment);
                arr_state.versions.insert(vid, ar.clone());
            } else {
                any_kept_out = true;
            }
        }
        let mut arch_beside_map: BTreeMap<crate::versions_beside::VersionId, RowKey> =
            BTreeMap::new();
        for vk in &arch_vb_keys {
            if let Some(vr) = retained_by_key.get(vk)
                && let Ok(vb) = vr.read_in_form::<crate::versions_beside::VersionBeside>()
                && vb.key == *target
            {
                if kept_by_copy.keeps_out(target, &vb.row.stamp) {
                    any_kept_out = true;
                } else {
                    let vid = crate::versions_beside::VersionId::of_row(&vb.row);
                    arch_beside_map.insert(vid, vk.clone());
                    arr_state.record(vid.machine, vid.moment);
                    arr_state.versions.insert(vid, vb.row);
                }
            }
        }
        let rep_mk = crate::unit::mark_key_in(crate::TABLE_DELETE_MARK, target);
        let arch_delete_mark = retained_by_key
            .get(&mem_mk)
            .filter(|r| {
                matches!(
                    r.read::<core_memory::Mark>(),
                    Some(core_memory::Mark::Deleted { .. })
                )
            })
            .or_else(|| retained_by_key.get(&rep_mk));
        if let Some(sr) = retained_by_key.get(&sk)
            && let Ok(vs) = sr.read_in_form::<crate::versions_beside::VersionsSeen>()
        {
            if !any_kept_out {
                for (m, t) in vs.seen {
                    arr_state.record(m, t);
                }
            }
            for d in vs.deletes {
                arr_state.record(d.machine, d.moment);
                arr_state.deletes.insert(d);
            }
        }
        if arch_live_id.is_none()
            && arr_state.deletes.is_empty()
            && let Some(mrow) = arch_delete_mark
        {
            let did = crate::versions_beside::VersionId::of_stamp(&mrow.stamp);
            arr_state.record(did.machine, did.moment);
            arr_state.deletes.insert(did);
        }

        handled_both_stand.insert(target.clone());
        handled_both_stand.insert(core_memory::lineage_key(target));
        handled_both_stand.insert(core_memory::holders_key(target));
        handled_both_stand.insert(sk.clone());
        for vk in &arch_vb_keys {
            handled_both_stand.insert(vk.clone());
            handled_both_stand.insert(core_memory::lineage_key(vk));
            handled_both_stand.insert(core_memory::holders_key(vk));
        }
        if arr_state.versions.is_empty()
            && arr_state.deletes.is_empty()
            && arr_state.seen.is_empty()
        {
            continue;
        }

        let joined = crate::versions_beside::join_states(&local_state, &arr_state, |_| true);
        let (winner, beside) = crate::versions_beside::winner_and_beside(&joined);

        let place_companions =
            |vid: crate::versions_beside::VersionId,
             dest_key: &RowKey,
             b: &mut Batch,
             first_stamps: &mut BTreeMap<RowKey, Stamp>,
             removed_companions: &mut Vec<RowKey>| {
                let local_src: Option<&RowKey> = if local_live_id == Some(vid) {
                    Some(target)
                } else {
                    local_beside_map.get(&vid)
                };
                let arch_src: Option<&RowKey> = if arch_live_id == Some(vid) {
                    Some(target)
                } else {
                    arch_beside_map.get(&vid)
                };
                let local_lin = local_src.and_then(|src| view.get(&core_memory::lineage_key(src)));
                let arch_lin =
                    arch_src.and_then(|src| retained_by_key.get(&core_memory::lineage_key(src)));
                let dest_lk = core_memory::lineage_key(dest_key);
                let live_dest_lin = view.get(&dest_lk);
                match crate::versions_beside::resolve_version_lineage(
                    view,
                    local_lin.as_ref(),
                    arch_lin,
                ) {
                    Some(resolved) => {
                        if live_dest_lin.as_ref() != Some(&resolved) {
                            first_stamps.insert(dest_lk.clone(), resolved.stamp);
                            let exp = live_dest_lin
                                .as_ref()
                                .map_or(Expected::Absent, |old| Expected::Version(old.version()));
                            *b = std::mem::take(b).expect(dest_lk.clone(), exp).put(
                                Draft::new(dest_lk, resolved.kind, resolved.place, resolved.body)
                                    .with_readers(resolved.readers),
                            );
                        }
                    }
                    None => {
                        if live_dest_lin.is_some() {
                            removed_companions.push(dest_lk);
                        }
                    }
                }
                let local_h = local_src.and_then(|src| view.get(&core_memory::holders_key(src)));
                let arch_h =
                    arch_src.and_then(|src| retained_by_key.get(&core_memory::holders_key(src)));
                let dest_hk = core_memory::holders_key(dest_key);
                let live_dest_h = view.get(&dest_hk);
                match crate::versions_beside::resolve_version_holders(
                    view,
                    local_h.as_ref(),
                    arch_h,
                ) {
                    Some(resolved) => {
                        if live_dest_h.as_ref() != Some(&resolved) {
                            first_stamps.insert(dest_hk.clone(), resolved.stamp);
                            let exp = live_dest_h
                                .as_ref()
                                .map_or(Expected::Absent, |old| Expected::Version(old.version()));
                            *b = std::mem::take(b).expect(dest_hk.clone(), exp).put(
                                Draft::new(dest_hk, resolved.kind, resolved.place, resolved.body)
                                    .with_readers(resolved.readers),
                            );
                        }
                    }
                    None => {
                        if live_dest_h.is_some() {
                            removed_companions.push(dest_hk);
                        }
                    }
                }
            };

        if let Some((win_id, win_row)) = winner {
            if live_row.as_ref() != Some(win_row) {
                landed.push((target.clone(), win_row.kind.clone()));
                chain.lands(target);
                first_stamps.insert(target.clone(), win_row.stamp);
                let exp = live_row
                    .as_ref()
                    .map_or(Expected::Absent, |old| Expected::Version(old.version()));
                b = b.expect(target.clone(), exp).put(
                    Draft::new(
                        target.clone(),
                        win_row.kind.clone(),
                        win_row.place,
                        win_row.body.clone(),
                    )
                    .with_readers(win_row.readers.clone()),
                );
            }
            place_companions(
                win_id,
                target,
                &mut b,
                &mut first_stamps,
                &mut removed_companions,
            );
        } else if live_row.is_some()
            || view.get(&core_memory::lineage_key(target)).is_some()
            || view.get(&core_memory::holders_key(target)).is_some()
        {
            removed_both_stand.push(target.clone());
        }

        if joined.deletes.is_empty() {
            // Stale delete mark already observed & lifted by the BothStand join: skip in mark loop.
            // Genuine Erase and Redacted marks are never suppressed.
            handled_both_stand.insert(rep_mk.clone());
            let arch_non_deleted_mark = retained_by_key.get(&mem_mk).is_some_and(|r| {
                !matches!(
                    r.read::<core_memory::Mark>(),
                    Some(core_memory::Mark::Deleted { .. })
                )
            });
            if !arch_non_deleted_mark && retained_by_key.contains_key(&mem_mk) {
                handled_both_stand.insert(mem_mk.clone());
            }
            if winner.is_some() {
                if !arch_non_deleted_mark
                    && view.get(&mem_mk).is_some_and(|r| {
                        matches!(
                            r.read::<core_memory::Mark>(),
                            Some(core_memory::Mark::Deleted { .. })
                        )
                    })
                {
                    removed_companions.push(mem_mk.clone());
                }
                if view.get(&rep_mk).is_some() {
                    removed_companions.push(rep_mk.clone());
                }
            }
        }

        let mut kept_vb_keys: BTreeSet<RowKey> = BTreeSet::new();
        for (vid, brow) in &beside {
            let (vb_key, vb_outer) = crate::versions_beside::version_beside_row(target, brow);
            kept_vb_keys.insert(vb_key.clone());
            handled_both_stand.insert(vb_key.clone());
            handled_both_stand.insert(core_memory::lineage_key(&vb_key));
            handled_both_stand.insert(core_memory::holders_key(&vb_key));
            if view.get(&vb_key).as_ref() != Some(&vb_outer) {
                first_stamps.insert(vb_key.clone(), vb_outer.stamp);
                let exp = view
                    .get(&vb_key)
                    .map_or(Expected::Absent, |old| Expected::Version(old.version()));
                b = b.expect(vb_key.clone(), exp).put(
                    Draft::new(vb_key.clone(), vb_outer.kind, vb_outer.place, vb_outer.body)
                        .with_readers(vb_outer.readers),
                );
            }
            place_companions(
                *vid,
                &vb_key,
                &mut b,
                &mut first_stamps,
                &mut removed_companions,
            );
        }
        for (old_vb_key, _, _) in &live_beside {
            handled_both_stand.insert(old_vb_key.clone());
            handled_both_stand.insert(core_memory::lineage_key(old_vb_key));
            handled_both_stand.insert(core_memory::holders_key(old_vb_key));
            if !kept_vb_keys.contains(old_vb_key) {
                removed_both_stand.push(old_vb_key.clone());
            }
        }

        let vs = joined.to_versions_seen();
        if (vs.seen.is_empty() && vs.deletes.is_empty())
            || vs.is_implicit_for(winner.map(|(_, r)| r), !beside.is_empty())
        {
            if live_seen.is_some() {
                removed_both_stand.push(sk);
            }
        } else if live_seen
            .as_ref()
            .and_then(|r| {
                r.read_in_form::<crate::versions_beside::VersionsSeen>()
                    .ok()
            })
            .as_ref()
            != Some(&vs)
        {
            let seen_place = winner
                .map(|(_, r)| r.place)
                .or_else(|| beside.first().map(|(_, r)| r.place))
                .or_else(|| live_seen.as_ref().map(|r| r.place))
                .or_else(|| retained_by_key.get(&sk).map(|r| r.place))
                .or_else(|| live_row.as_ref().map(|r| r.place))
                .or_else(|| retained_by_key.get(target).map(|r| r.place))
                .or_else(|| {
                    crate::versions_beside::delete_mark_row_here(view, target).map(|(_, r)| r.place)
                })
                .or_else(|| arch_delete_mark.map(|r| r.place));
            if let Some(place) = seen_place {
                let exp = live_seen
                    .as_ref()
                    .map_or(Expected::Absent, |old| Expected::Version(old.version()));
                b = b
                    .expect(sk, exp)
                    .put(crate::versions_beside::seen_draft(target, place, &vs));
            }
        }
    }

    for (k, _) in as_rows
        .iter()
        .filter(|(k, _)| is_mark_table(k) && !handled_both_stand.contains(k))
    {
        chain.given(k);
    }

    for ((key, r), (_, as_row)) in retained.into_iter().zip(&as_rows) {
        b = b.delete(key);
        if r.kind == KIND_SIGNED_ACT {
            continue;
        }
        if handled_both_stand.contains(&r.key) {
            continue;
        }
        if is_mark_table(&r.key) {
            let (next, written) = take_mark_of_copy(view, b, &mut chain, &r.key, as_row)?;
            b = next;
            if let Some(stamp) = written {
                first_stamps.insert(r.key.clone(), stamp);
            }
            continue;
        }
        let stands = view.get(&r.key).is_some();
        // Someone else's archive is no backup of this vault (ME-9 speaks of a backup): a delete
        // here keeps the row out under either reading of replica-19.
        let kept = kept_out_here(view, &r.key, &r.stamp, WayIn::RestoreFromBackup).is_err()
            || kept_by_copy.keeps_out(&r.key, &r.stamp);
        if stands || kept {
            continue;
        }
        landed.push((r.key.clone(), r.kind.clone()));
        chain.lands(&r.key);
        first_stamps.insert(r.key.clone(), r.stamp);
        b = b
            .expect(r.key.clone(), Expected::Absent)
            .put(Draft::new(r.key, r.kind, r.place, r.body).with_readers(r.readers));
    }
    rec.retained_state = RetainedState::InForce;
    let batch = b
        .and(chain.finish(|r| {
            for k in &removed_both_stand {
                r.remove_with_holders(k);
            }
            for k in &removed_companions {
                r.delete_row(k);
            }
        }))
        .and(index_markers(&landed, kinds, &[]))
        .put(brought_back_draft(&rec));
    Ok(Approved {
        batch,
        first_stamps,
    })
}

/// What the owner's approval of retained rows lands ([`approve_retained`]).
#[derive(Debug)]
pub struct Approved {
    /// The approval's batch. Applied as it is, its rows would take the stamp of the approving act: apply
    /// [`Approved::into_change`].
    pub batch: Batch,
    /// The stamp each row that comes into force had in the copy it came from, the stamp it was judged by.
    pub first_stamps: BTreeMap<RowKey, Stamp>,
}

impl Approved {
    /// The one change of the approval, each row that comes into force under its first stamp and every other row
    /// under `stamp` (as [`BroughtIn::into_change`]).
    pub fn into_change(&self, stamp: &Stamp) -> Change {
        with_first_stamps(self.batch.clone(), stamp, &self.first_stamps)
    }
}

/// A mark that a copy brings back (an image over a live vault, an approved retained row): it joins
/// the mark here by strength, by the live part's merge (RP-3: the stronger stands); when it keeps
/// a row out, that row leaves this machine's live vault with its lineage and index entries, and so
/// does what the mark reaches here (rows derived here, parts written here), by Memory's own move
/// for a mark of Memory's (third pass), chained with the other marks of the same batch.
/// Gives the batch and, when it wrote the mark, the stamp of the mark it wrote.
pub(crate) fn take_mark_of_copy(
    view: &dyn View,
    mut b: Batch,
    chain: &mut MarkChain<'_>,
    key: &RowKey,
    row: &Row,
) -> Result<(Batch, Option<Stamp>), Refusal> {
    // Replica's delete mark of a row whose erase stands (here, or by an erase mark of the copy taken before it in key
    // order): the erase takes the mark held here with it and the copy's does not land beside it. The key is given, so
    // the chain's own removal of it is dropped and this one stands alone.
    if key.table == crate::TABLE_DELETE_MARK
        && crate::unit::marked_by(key).is_some_and(|row| chain.erase_stands(&row))
    {
        chain.given(key);
        if let Some(held) = view.get(key) {
            b = b
                .expect(key.clone(), Expected::Version(held.version()))
                .delete(key.clone());
        }
        return Ok((b, None));
    }
    let mark = match view.get(key) {
        None => {
            b = b.expect(key.clone(), Expected::Absent).put(
                Draft::new(key.clone(), row.kind.clone(), row.place, row.body.clone())
                    .with_readers(row.readers.clone()),
            );
            row.clone()
        }
        Some(held) => match merge_rows(MergeRule::StrongerMark, key, &held, row)? {
            Merged::Take(joined) => {
                b = b
                    .expect(key.clone(), Expected::Version(held.version()))
                    .put(
                        Draft::new(
                            key.clone(),
                            joined.kind.clone(),
                            joined.place,
                            joined.body.clone(),
                        )
                        .with_readers(joined.readers.clone()),
                    );
                joined
            }
            _ => return Ok((b, None)),
        },
    };
    chain.given(key);
    if AnyMark::read(&mark, &key.table).is_some_and(|m| m.keeps_out()) {
        chain.take(key, &mark)?;
    }
    Ok((b, Some(mark.stamp)))
}

/// The owner drops what a copy brought back holds retained: the rows are removed.
pub fn drop_retained(view: &dyn View, id: Id) -> Result<Batch, Refusal> {
    let (row, mut rec) = open_record(view, id)?;
    COPY_BACK_LIFE.go(
        CopyBackState::Retained,
        CopyBackMove::Drop,
        CopyBackState::Gone,
    )?;
    let mut b = Batch::new().expect(brought_back_key(id), Expected::Version(row.version()));
    for (key, _) in retained_rows(view, id) {
        b = b.delete(key);
    }
    rec.retained_state = RetainedState::Gone;
    Ok(b.put(brought_back_draft(&rec)))
}
