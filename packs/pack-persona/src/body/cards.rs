//! The card of a person in a vault: the preview, the export bound to the preview's stamp, and the read of a kept card.
//! The rules are in `crate::card`; this module reads the claims, writes the record and reads it back.

use super::claims::{Claims, subject_field};
use crate::card::{self, Bound, Candidate, Caps, Clamp};
use crate::forms::{Card, CardArgs, CardExportArgs, CardGetArgs, CardPreview, CardRow, CardWritten};
use crate::{declaration, keys, kinds, words};
use core_pack_api::{Answer, CoreCalls};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::memory::{NewRecord, RecordBody, Source, WriteContext, WriterClass, record_key};
use core_pack_api::rows::scope::level;
use core_pack_api::rows::store::{KindDecl, RowKey};
use std::collections::BTreeMap;

/// The bands a table names: a claim of any other band is of an unclear band.
const BANDS: [u8; 5] = [level::PUBLIC, level::PRIVATE, level::SENSITIVE, level::RESTRICTED, level::SEALED];

/// One compile of a card: its rows with the version of each row's claim, the identity line and the stamp.
struct Compiled {
    rows: Vec<(CardRow, Id)>,
    identity: String,
    stamp: Id,
}

fn key_text(key: &RowKey) -> String {
    format!("{}/{}", key.table, card::hex(&key.key))
}

fn key_of(text: &str) -> Option<RowKey> {
    let (table, key) = text.split_once('/')?;
    Some(RowKey::new(Name::parse(table).ok()?, card::unhex(key)?))
}

/// A kept card's fields, in plain text so that a scan and an erase meet its words: one field for each row, the
/// value last (`struck`, claim, predicate, sources, value; split by a tab). A struck row keeps its key and predicate
/// only (`card::kept`); a struck identity line is kept as `card::STRUCK_IDENTITY`.
fn stored(args: &CardArgs, compiled: &Compiled) -> BTreeMap<String, String> {
    let mut fields: BTreeMap<String, String> = [("subject".to_string(), subject_field(&args.subject)), ("stamp".to_string(), subject_field(&compiled.stamp)), ("identity".to_string(), compiled.identity.clone())].into();
    // Not written today (a contact's card is refused); kept so the record's shape stays frozen for CONTACT-SCOPE.
    if let Some(contact) = &args.for_contact {
        fields.insert("for_contact".into(), subject_field(contact));
    }
    for (n, (row, _)) in compiled.rows.iter().enumerate() {
        let row = card::kept(row);
        let sources: Vec<String> = row.sources.iter().map(key_text).collect();
        fields.insert(format!("row/{n:05}"), format!("{}\t{}\t{}\t{}\t{}", u8::from(row.struck), key_text(&row.claim), row.predicate, sources.join(","), row.value));
    }
    fields
}

/// True when the opt-in Settings allow higher bands and at least one candidate sits in a band
/// that needs Owner-access eligibility (`RESTRICTED`, or above when `top_band` is also on).
fn needs_owner_band(candidates: &[Candidate], restricted: bool, top_band: bool) -> bool {
    restricted
        && candidates.iter().any(|c| {
            c.level
                .is_some_and(|b| b == level::RESTRICTED || (b > level::RESTRICTED && top_band))
        })
}

fn row_of(field: &str) -> Option<CardRow> {
    let mut parts = field.splitn(5, '\t');
    let (struck, claim, predicate, sources, value) = (parts.next()?, parts.next()?, parts.next()?, parts.next()?, parts.next()?);
    let sources: Option<Vec<RowKey>> = sources.split(',').filter(|s| !s.is_empty()).map(key_of).collect();
    Some(CardRow { claim: key_of(claim)?, predicate: Name::parse(predicate).ok()?, value: value.to_string(), sources: sources?, struck: struck == "1" })
}

impl Claims<'_> {
    fn int(&self, key: &Name, default: i64) -> i64 {
        self.cx.settings.get(key).and_then(Value::as_int).unwrap_or(default)
    }

    /// The card of the act's own caller, compiled now from the live claims about them at the place of the act.
    /// Higher-band eligibility consults `direct_owner_access` only when opt-ins and a
    /// higher-band candidate demand it.
    fn compile(&self, core: &dyn CoreCalls, args: &CardArgs) -> Result<Compiled, Refusal> {
        // NEED[G116]: an act cannot name the person it is about and wait for that person's own yes; until it can, a
        // card is previewed and exported by the person it is of.
        if self.cx.actor.id != args.subject {
            return Err(Refusal::new(words::NOT_THE_SUBJECT, "a card is previewed and exported by the person it is of"));
        }
        // NEED[CONTACT-SCOPE]: old `compile.rs` holds a card for a contact to what that contact's Scope admits; no
        // declared read answers a contact's Scope (not Memory's, not `trusted-contact`'s `trust.list`), so a card for
        // a contact is refused, preview and export alike, rather than kept un-narrowed.
        if args.for_contact.is_some() {
            return Err(Refusal::new(words::CONTACT_CARD_NOT_BUILT, "a card for a contact is not built: no declared read answers that contact's Scope"));
        }
        // Old `compile.rs` lines 327 to 329: a card is of a person.
        if self.memory.writer().map(|w| w.class) != Some(WriterClass::Human) {
            return Err(Refusal::new(words::NOT_A_PERSON, "a card is of a person"));
        }
        let on = |key: &Name| self.cx.settings.get(key).and_then(Value::as_bool).unwrap_or(false);
        let cap = |key: &Name, default: i64| usize::try_from(self.int(key, default)).unwrap_or(0);
        // The claims a card starts from: the value that stands for each predicate, in the family's order.
        let all = self.live_about(&kinds::EXPRESSION, &args.subject);
        let standing = super::standing_values(&all.iter().collect::<Vec<_>>());
        let live: Vec<_> = standing.iter().filter_map(|value| all.iter().find(|read| read.key == value.claim)).collect();
        let sources = |key: &RowKey| self.memory.sources_of(self.view, key).map(|s| s.shown).unwrap_or_default();
        let candidates: Vec<Candidate> = live
            .iter()
            .map(|r| Candidate { claim: r.key.clone(), version: r.version, predicate: r.claim.predicate.clone(), value: r.claim.value.clone(), sources: sources(&r.key), level: BANDS.contains(&r.claim.level).then_some(r.claim.level), third_person: None })
            .collect();
        // Old `compile.rs` lines 24 to 34: higher bands only under opt-ins and direct Owner access.
        let (restricted, top_band) = (
            on(&keys::SNAPSHOT_RESTRICTED),
            on(&keys::SNAPSHOT_TOP_BAND),
        );
        let of_a_live_owner = needs_owner_band(&candidates, restricted, top_band)
            && super::direct_owner_access(core);
        let clamp = Clamp { of_a_live_owner, restricted, top_band };
        let caps = Caps { claims: cap(&keys::SNAPSHOT_CLAIMS, declaration::SNAPSHOT_CLAIMS), per_relation: cap(&keys::SNAPSHOT_PER_RELATION, declaration::SNAPSHOT_PER_RELATION) };
        let rows: Vec<(CardRow, Id)> = card::rows(&candidates, clamp, caps, &args.add, &args.strike).into_iter().filter_map(|row| Some((candidates.iter().find(|c| c.claim == row.claim)?.version, row))).map(|(version, row)| (row, version)).collect();
        // NEED[CARD-1]: a pack is not told a person's name either: the identity line names the person by id. Struck,
        // it is the placeholder in the stamp, the record and both renderings (old `export.rs` lines 176 to 183).
        let identity = if args.strike.contains(&card::identity_key(args.subject)) { card::STRUCK_IDENTITY.to_string() } else { format!("person {}", args.subject.short()) };
        let bound = Bound { subject: args.subject, identity: &identity, for_contact: args.for_contact, stale_after_secs: self.int(&keys::SNAPSHOT_STALE_AFTER, declaration::SNAPSHOT_STALE_AFTER) };
        let stamp = card::stamp(&bound, &rows);
        Ok(Compiled { rows, identity, stamp })
    }

    /// `persona.snapshot.preview`: the rows with their sources, the default strikes and the stamp a yes is given to.
    pub fn card_preview(&self, core: &dyn CoreCalls, args: CardArgs) -> Result<Answer, Refusal> {
        let compiled = self.compile(core, &args)?;
        super::read(&CardPreview { rows: compiled.rows.into_iter().map(|(row, _)| row).collect(), stamp: compiled.stamp, copy_line: card::COPY_LINE.to_string() })
    }

    /// `persona.snapshot.export`: the same compile; a stamp that is not the stamp of the sources now is refused
    /// (`persona.stale_stamp`: make a new preview). Else ONE record of the card, written from every claim a row of
    /// it holds, so an erase of a source reaches it; its id is made from the act, so a replay writes no second one.
    pub fn card_export(
        &self,
        core: &dyn CoreCalls,
        kind: &KindDecl,
        writer: WriteContext,
        args: CardExportArgs,
    ) -> Result<Answer, Refusal> {
        let compiled = self.compile(core, &args.card)?;
        if compiled.stamp != args.stamp {
            return Err(Refusal::new(words::STALE_STAMP, "a source of the card changed since the preview this stamp was given to: make a new preview"));
        }
        let rows: Vec<CardRow> = compiled.rows.iter().map(|(row, _)| row.clone()).collect();
        let new = NewRecord {
            place: self.cx.place,
            text: card::render(&compiled.identity, &rows, false),
            fields: stored(&args.card, &compiled),
            source: Source::Inferred,
            level: level::PRIVATE,
            written_from: rows.iter().map(|row| row.claim.clone()).collect(),
            origin: self.cx.act.to_stored().to_vec(),
            occurred: None,
        };
        let (id, batch) = self.memory.put_record(self.view, kind, &writer, new)?;
        let output = postcard::to_allocvec(&CardWritten { card: record_key(id), stamp: compiled.stamp }).expect("plain data encodes");
        Ok(Answer { output, batch, ..Answer::default() }.ending_in(words::EXPORTED))
    }

    /// `persona.snapshot.get`: a kept card the reader is shown, rendered from its record both ways at this read.
    pub fn card_get(&self, args: CardGetArgs) -> Result<Answer, Refusal> {
        let none = || Refusal::new(words::NO_SUCH_ROW, "no card with that key is shown to the caller here");
        let row = self.memory.read_row(self.view, &args.card).filter(|row| row.kind == kinds::SNAPSHOT).ok_or_else(none)?;
        let body = row.read::<RecordBody>().ok_or_else(none)?;
        let id = |field: &str| body.fields.get(field).and_then(|hex| card::unhex(hex)).and_then(|bytes| Id::from_stored(&bytes));
        let rows: Vec<CardRow> = body.fields.iter().filter(|(name, _)| name.starts_with("row/")).filter_map(|(_, field)| row_of(field)).collect();
        let identity = body.fields.get("identity").map(String::as_str).unwrap_or_default();
        let stale = card::stale(row.stamp.when, self.cx.at, self.int(&keys::SNAPSHOT_STALE_AFTER, declaration::SNAPSHOT_STALE_AFTER));
        super::read(&Card {
            card: args.card,
            subject: id("subject").ok_or_else(none)?,
            stamp: id("stamp").ok_or_else(none)?,
            exported_by: body.writer.id,
            for_contact: id("for_contact"),
            at: row.stamp.when,
            with_refs: card::render(identity, &rows, true),
            without_refs: card::render(identity, &rows, false),
            rows,
            stale,
        })
    }
}
