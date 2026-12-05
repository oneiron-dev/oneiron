//! `persona.kit.compile`: the text the next model is handed so that a person stays the same person on other weights.
//! It reads four kinds through the act's view and no other: the standing claims, the rulings, the live cases and
//! the exchanges of the person at the place of the call.

use super::continuity::not_the_packs;
use super::read;
use super::writes::ClaimWrite;
use crate::forms::{Kit, KitChoice, KitCompileArgs, KitCut, KitPart, KitSection, LeavesTo, Signal};
use crate::kit::{self, Chosen};
use crate::{case, declaration, keys, kinds, standing, turn, words};
use core_pack_api::Answer;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::memory::WriterClass;
use core_pack_api::rows::store::RowKey;
use std::collections::{BTreeMap, BTreeSet};

const KIT_ID: Purpose = Purpose::new("persona.kit.id");

type Row = (RowKey, Id);

/// `rows` in the order of `rank` (the first is served first), cut to `most`; then the rows past it.
fn first<T, R: Ord>(mut rows: Vec<T>, rank: impl Fn(&T) -> R, most: usize) -> (Vec<T>, Vec<T>) {
    rows.sort_by_key(rank);
    let rest = rows.split_off(most.min(rows.len()));
    (rows, rest)
}

impl ClaimWrite<'_> {
    /// How many of a part a kit chooses: the Setting, never below zero.
    fn most(&self, key: &Name, default: i64) -> usize {
        usize::try_from(self.cx.settings.get(key).and_then(Value::as_int).unwrap_or(default).max(0)).unwrap_or(usize::MAX)
    }

    /// The kit of `args.person` for `args.situation`. In the study's order: every live standing claim (a person's
    /// own word first, as the standing block ranks them); the rulings that stand (not replaced) and are about
    /// nothing in particular or about a subject the situation names; the live cases nearest the situation; the
    /// exchanges whose words the reader is shown, the approved ones first and then the nearest, a corrected one
    /// never (it is a case to be, not an example). A case that waits is not served: a live claim is an approved one. Then the room cuts: the smaller of
    /// the caller's `room_tokens` and the Setting `persona.kit.room`.
    ///
    /// EVERY ROW LEFT OUT IS NAMED in `cut` with its word: a record no verb of this pack wrote
    /// (`persona.not_the_packs_row`), a ruling replaced or not named by the situation, a case or an exchange past the
    /// Setting's count, an exchange corrected, not shown or said before, and the rows the room or the host cut.
    ///
    /// `reader` changes no byte. `leaves_to`: `Home` and `OwnMachines` are served the whole kit; `Hosted` (a reader
    /// at a provider with a host, or of a locality the caller does not know) is served NO row until the plan's N7
    /// marks which rows may leave: every row is in `cut` with `persona.may_leave_not_built`.
    pub fn kit_compile(&self, args: KitCompileArgs) -> Result<Answer, Refusal> {
        self.kit_compile_by(args, None, &[])
    }

    /// [`ClaimWrite::kit_compile`] by a CHOICE (a version of a seat names one): the choice's counts and room narrow
    /// the Owner's Settings `persona.kit.cases`, `persona.kit.exchanges` and `persona.kit.room`, never widen them.
    /// Which rows are chosen changes; no word of a row and no order does. A live case that is the situation of one of
    /// `held_out` (a probe's question) is cut with `persona.kit.cut.a_probe`.
    pub(super) fn kit_compile_by(&self, args: KitCompileArgs, choice: Option<KitChoice>, held_out: &[String]) -> Result<Answer, Refusal> {
        let count = |chosen: Option<u32>, key: &Name, default: i64| {
            let setting = self.most(key, default);
            chosen.map_or(setting, |n| usize::try_from(n).unwrap_or(usize::MAX).min(setting))
        };
        let (most_cases, most_exchanges) = (count(choice.map(|c| c.cases), &keys::KIT_CASES, declaration::KIT_CASES), count(choice.map(|c| c.exchanges), &keys::KIT_EXCHANGES, declaration::KIT_EXCHANGES));
        let (shelf, claims, person) = (self.shelf(), self.claims(), args.person);
        let mut chosen: Vec<Chosen<Row>> = Vec::new();
        let mut put = |section: KitSection, row: Row, text: String| chosen.push(Chosen { section, row, text });
        let mut left_out: Vec<KitCut> = Vec::new();
        let mut leave = |section: KitSection, row: RowKey, why: Name| left_out.push(KitCut { section, row, why });

        let facts = claims.live_about(&kinds::STANDING, &person);
        let versions: BTreeMap<RowKey, Id> = facts.iter().map(|fact| (fact.key.clone(), fact.version)).collect();
        let ranked = standing::rank(facts.into_iter().map(|fact| standing::Ranked { persons_own: fact.claim.writer.class == WriterClass::Human, believed_from: fact.claim.believed.from, line: fact.claim.value, key: fact.key }).collect());
        for (key, line) in ranked {
            let version = versions[&key];
            put(KitSection::Persona, (key, version), line);
        }

        let asked = kit::stems(&args.situation);
        let (rulings, forged) = self.rulings(&person);
        let mut cuts = not_the_packs(KitSection::Ruling, forged);
        let replaced: BTreeSet<&RowKey> = rulings.iter().filter_map(|(_, _, ruling)| ruling.replaces.as_ref()).collect();
        let named = |about: &[Name]| about.is_empty() || about.iter().any(|name| !kit::stems(name.as_str()).is_disjoint(&asked));
        let mut stand = Vec::new();
        for (key, version, ruling) in &rulings {
            match (replaced.contains(key), named(&ruling.about)) {
                (true, _) => leave(KitSection::Ruling, key.clone(), words::KIT_CUT_REPLACED),
                (false, false) => leave(KitSection::Ruling, key.clone(), words::KIT_CUT_NOT_NAMED),
                (false, true) => stand.push((key, version, ruling)),
            }
        }
        for (key, version, ruling) in first(stand, |(key, _, ruling)| (ruling.said_at, (*key).clone()), usize::MAX).0 {
            put(KitSection::Ruling, (key.clone(), *version), format!("[{}] \"{}\"", ruling.said_at.0, ruling.words));
        }

        let (probes, live) = claims.live_about(&kinds::CASE, &person).into_iter().partition::<Vec<_>, _>(|live| held_out.iter().any(|asks| crate::seat::is_the_case(asks, &live.claim.value)));
        probes.into_iter().for_each(|live| leave(KitSection::Case, live.key, words::KIT_CUT_A_PROBE));
        let cases: Vec<(Row, std::cmp::Reverse<Option<_>>, String)> = live
            .into_iter()
            .map(|live| {
                let (text, _) = case::rendered(&live.claim.value, &mut |quote| turn::at_span(&shelf.turn(&quote.said_in)?, quote.start, quote.len).map(str::to_owned));
                ((live.key, live.version), std::cmp::Reverse(live.claim.believed.from), text)
            })
            .collect();
        let near = kit::nearness(&args.situation, &cases.iter().map(|(_, _, text)| text.as_str()).collect::<Vec<_>>());
        let cases: Vec<_> = cases.into_iter().zip(near).collect();
        let (served, past) = first(cases, |((row, newest, _), near)| (std::cmp::Reverse(*near), *newest, row.0.clone()), most_cases);
        for ((row, _, text), _) in served {
            put(KitSection::Case, row, text);
        }
        past.into_iter().for_each(|(((key, _), _, _), _)| leave(KitSection::Case, key, words::KIT_CUT_MOST));

        let mut said_before = BTreeSet::new();
        let (exchanges, forged) = self.exchanges(&person);
        cuts.extend(not_the_packs(KitSection::Exchange, forged));
        let mut examples = Vec::new();
        for (key, version, stored) in exchanges {
            let turns = (stored.signal != Signal::Corrected).then(|| Some((shelf.turn(&stored.asked)?, shelf.turn(&stored.said)?))).flatten();
            let Some((asked, said)) = turns else {
                leave(KitSection::Exchange, key, words::KIT_CUT_NOT_AN_EXAMPLE);
                continue;
            };
            let text = format!("{}\n{asked}\n{said}", kit::EXCHANGE_START);
            if said_before.insert(text.clone()) {
                examples.push(((key, version), stored.signal, std::cmp::Reverse(stored.at), text));
            } else {
                leave(KitSection::Exchange, key, words::KIT_CUT_SAID_BEFORE);
            }
        }
        let exchanges = examples;
        let near = kit::nearness(&args.situation, &exchanges.iter().map(|(_, _, _, text)| text.as_str()).collect::<Vec<_>>());
        let exchanges: Vec<_> = exchanges.into_iter().zip(near).collect();
        let (served, past) = first(exchanges, |((row, signal, newest, _), near)| (*signal, std::cmp::Reverse(*near), *newest, row.0.clone()), most_exchanges);
        for ((row, _, _, text), _) in served {
            put(KitSection::Exchange, row, text);
        }
        past.into_iter().for_each(|(((key, _), _, _, _), _)| leave(KitSection::Exchange, key, words::KIT_CUT_MOST));

        // FAIL CLOSED until the may-leave rule (the plan's N7): a reader with a host is served no row of the person,
        // every chosen row is named in `cut` with the word that says why, and the text is empty.
        let (why, (text, taken)) = match args.leaves_to {
            LeavesTo::Hosted => (words::MAY_LEAVE_NOT_BUILT, (String::new(), vec![false; chosen.len()])),
            LeavesTo::Home | LeavesTo::OwnMachines => {
                let room = args.room_tokens.min(u32::try_from(self.most(&keys::KIT_ROOM, declaration::KIT_ROOM)).unwrap_or(u32::MAX)).min(choice.map_or(u32::MAX, |c| c.room_tokens));
                (words::KIT_CUT_ROOM, kit::lay_out(&chosen, room))
            }
        };
        let (mut parts, mut cut) = (Vec::new(), cuts);
        cut.append(&mut left_out);
        for (row, taken) in chosen.into_iter().zip(taken) {
            let (section, (row, version)) = (row.section, row.row);
            if taken { parts.push(KitPart { section, row, version }) } else { cut.push(KitCut { section, row, why: why.clone() }) }
        }
        // The kit's version: every row served, at the version it was read at, and the text they were served as.
        let served: Vec<Vec<u8>> = parts.iter().map(|part| postcard::to_allocvec(part).expect("plain data encodes")).collect();
        let kit = Id::of(KIT_ID, &served.iter().map(Vec::as_slice).chain([text.as_bytes()]).collect::<Vec<_>>());
        read(&Kit { text, kit, parts, cut })
    }
}
