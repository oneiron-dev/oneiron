//! Of which facets a turn is, kept beside it: the turn's own row says people alone. A post writes the facets it is
//! addressed to in its own batch ([`of_a_post`]); the turn's author names the facet they spoke as ([`stamp`]); whoever is
//! shown the turn is told both ([`read`]).

use super::edits::{is_its_author, turn_shown};
use super::{Call, done, refuse};
use crate::forms::{
    FacetMention, FacetStamp, TurnFacetRow, TurnFacetsArgs, TurnFacetsOut, TurnStampFacetArgs,
};
use crate::kept_forms::{conversation_prefix, own_id, turn_of, turn_row_key};
use crate::turn_plan::PostPlan;
use crate::{kinds, words};
use core_pack_api::Answer;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Refusal;
use core_pack_api::carry::facet_policy::{facet_key, is_facet_slug};
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::store::{Batch, Draft, Expected, Row, RowKey, View};

/// The most rows one answer holds.
const ROWS_MOST: usize = 4_096;
/// The most bytes of a stamp's display name, and of each reference of its picture.
const NAME_MOST: usize = 256;
const REFERENCE_MOST: usize = 4_096;

/// A turn's own key, in the table of its facets: it goes with the turn.
fn key_of(room: Id, turn: Id) -> RowKey {
    RowKey::new(kinds::TURN_FACET, turn_row_key(room, turn).key)
}

fn draft(key: RowKey, place: Place, row: &TurnFacetRow) -> Result<Draft, Refusal> {
    Draft::in_form(key, kinds::TURN_FACET, place, row).map_err(|e| {
        let why = format!("the facets of a turn do not encode as their form: {e}");
        refuse(words::INPUT_UNREADABLE, why)
    })
}

fn invalid(why: &str) -> Refusal {
    refuse(words::INVALID_FACET, why.into())
}

/// The row of a post that writes a turn and names facets: as the plan resolved them, or as the begin of its stream did.
pub(super) fn of_a_post(
    call: &Call<'_>,
    place: Place,
    plan: &PostPlan,
) -> Result<Option<Draft>, Refusal> {
    let facets = if plan.addressed_facets.is_empty() {
        call.facets
    } else {
        &plan.addressed_facets
    };
    let Some(turn) = plan.new_turn.as_ref().filter(|_| !facets.is_empty()) else {
        return Ok(None);
    };
    let row = TurnFacetRow {
        turn: plan.turn,
        room: turn.room,
        author_person: turn.author,
        author_facet: None,
        addressed_facets: facets.to_vec(),
    };
    draft(key_of(turn.room, plan.turn), place, &row).map(Some)
}

/// A stamp is the caller's own facet, by its own key.
fn check_stamp(stamp: &FacetStamp, actor: Id) -> Result<(), Refusal> {
    if stamp.person != actor {
        return Err(invalid("author_facet is a facet of another person"));
    }
    if !is_facet_slug(&stamp.facet_id) || stamp.facet_key != facet_key(actor, &stamp.facet_id) {
        return Err(invalid(
            "author_facet's facet_key is not that of its person and facet_id",
        ));
    }
    let references = [&stamp.avatar.preset, &stamp.avatar.badge_hint];
    let long = references
        .into_iter()
        .flatten()
        .any(|text| text.len() > REFERENCE_MOST);
    if stamp.display_name.trim().is_empty() || stamp.display_name.len() > NAME_MOST || long {
        return Err(invalid(
            "author_facet's display_name is empty, or it or the avatar is too long",
        ));
    }
    Ok(())
}

/// `talk.turn.stamp_facet`, by the turn's author alone: not by an Owner, and for no one else.
pub(super) fn stamp(call: &Call<'_>, args: TurnStampFacetArgs) -> Result<Answer, Refusal> {
    let turn = turn_shown(call, args.turn).filter(|turn| turn.row.room == args.room);
    let turn =
        turn.ok_or_else(|| invalid("no such turn of the room is shown to this caller here"))?;
    if !is_its_author(call, &turn) {
        return Err(invalid(
            "a turn's facet is named by its author, while in the room",
        ));
    }
    if turn.place != call.cx.place {
        return Err(invalid(
            "a turn's facet is named at the place the turn stands at",
        ));
    }
    if let Some(stamp) = &args.author_facet {
        check_stamp(stamp, call.cx.actor.id)?;
    }
    let addressed = |facet: &FacetMention| {
        is_facet_slug(&facet.facet_id) && turn.row.addressed_to.contains(&facet.person)
    };
    let few = args.addressed_facets.len() <= ROWS_MOST;
    let short = args
        .addressed_facets
        .iter()
        .all(|facet| facet.handle.len() <= REFERENCE_MOST);
    if !few || !short || !args.addressed_facets.iter().all(addressed) {
        return Err(invalid(
            "addressed_facets names a facet of somebody the turn is not addressed to, or no facet",
        ));
    }

    let key = key_of(args.room, args.turn);
    let stored = call.view.get(&key);
    let was = stored
        .as_ref()
        .map_or(Expected::Absent, |row| Expected::Version(row.version()));
    let old = stored.as_ref().map(row_of).transpose()?;
    let mut row = old.clone().unwrap_or(TurnFacetRow {
        turn: args.turn,
        room: args.room,
        author_person: turn.row.author,
        author_facet: None,
        addressed_facets: Vec::new(),
    });
    // Who spoke is no opinion that may be changed later.
    if args.author_facet.is_some() && row.author_facet.is_none() {
        row.author_facet = args.author_facet;
    } else if args.author_facet.is_some() && row.author_facet != args.author_facet {
        return Err(invalid("the turn is stamped with another facet already"));
    }
    if row.addressed_facets.is_empty() {
        row.addressed_facets = args.addressed_facets;
    } else if !args.addressed_facets.is_empty() && row.addressed_facets != args.addressed_facets {
        return Err(invalid("the turn is addressed to other facets already"));
    }
    if old.as_ref() == Some(&row) || (row.author_facet.is_none() && row.addressed_facets.is_empty())
    {
        return Ok(done(&row, Batch::new()));
    }
    let batch = Batch::new()
        .expect(key.clone(), was)
        .put(draft(key, turn.place, &row)?);
    Ok(done(&row, batch))
}

fn row_of(row: &Row) -> Result<TurnFacetRow, Refusal> {
    let why = "the facets kept beside a turn do not read as their form";
    row.read_in_form()
        .map_err(|_| refuse(words::INPUT_UNREADABLE, why.into()))
}

/// `talk.read.turn_facets`. A turn this caller is not shown has no facets here, and neither does one of another room.
pub(super) fn read(call: &Call<'_>, args: TurnFacetsArgs) -> Result<Answer, Refusal> {
    if args.turns.len() > ROWS_MOST {
        return Err(refuse(
            words::TOO_MANY,
            format!("the turns of one read are at most {ROWS_MOST}"),
        ));
    }
    let mut out = TurnFacetsOut {
        room: args.room,
        rows: Vec::new(),
        cut: false,
    };
    if !super::kept::matches_room(call, args.room) {
        return Ok(done(&out, Batch::new()));
    }
    let shown = |turn: Id| {
        let row = call.view.get(&turn_row_key(args.room, turn));
        let row = row.filter(|row| call.cx.place.is_inside(&row.place));
        row.and_then(|row| turn_of(&row))
            .is_some_and(|(turn, ..)| turn.room == args.room)
    };
    if args.turns.is_empty() {
        let prefix = conversation_prefix(args.room);
        for (key, row) in call.view.scan(&kinds::TURN_FACET, &prefix) {
            if !own_id(&key).is_some_and(shown) {
                continue;
            }
            if out.rows.len() == ROWS_MOST {
                out.cut = true;
                break;
            }
            out.rows.push(row_of(&row)?);
        }
    } else {
        for turn in args.turns {
            let row = call.view.get(&key_of(args.room, turn));
            if let Some(row) = row.filter(|_| shown(turn)) {
                out.rows.push(row_of(&row)?);
            }
        }
    }
    Ok(done(&out, Batch::new()))
}
