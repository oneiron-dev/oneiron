use super::*;

/// Every box that is neither gone nor lost: one that may be let go (the one rule of `gpu.box.let_go`) is let go
/// with ONE request at its provider, through the port as the rent went; any other is looked up, and a box that is
/// letting go and that its provider still has is asked again (after the wait of `gpu.rent.down_again_after_ms`, or
/// at once on the word `gpu.rent_delete_failed`; while the mark of a held request stands, neither). Of a look-up: a box that was asked for and is up is written up with its resource; a box the provider took away, or has
/// none of under the key, is lost. What the provider cannot tell changes nothing: the box stays as it is and is
/// asked again at the next pass. A let-go whose fill is held for an ask (a provider's entry that asks) does not
/// stop the pass, which places the orders of the whole vault: the box is written letting go, the held request is
/// kept by this act that ends done, and the look-up of a later pass reads what became of the box; the loop asks
/// again only as said above, each time under the same rule of asking. The act that is told "held" writes the mark's
/// row beside the box (`gpu.box_down`) and never the box's own row, which the held request is bound to.
pub(super) fn boxes_looked_up(call: &Call, batch: &mut Batch, now: Moment) -> Result<(), Refusal> {
    for (key, row) in call.rows::<BoxRow>(&kinds::BOX, &[]) {
        let Some(box_id) = Id::from_stored(&key) else {
            continue;
        };
        // A lost box is looked at once more only when the Owner wrote it off for a word that then came as "sent":
        // its let-go is owed.
        if row.state == BoxState::Gone
            || (row.state == BoxState::Lost && !(row.let_go_owed && row.up_told == Some(true)))
        {
            continue;
        }
        let row_key = RowKey::by_id(kinds::BOX, box_id);
        let owed = row.let_go_owed
            || (row.state != BoxState::LettingGo && super::renting::may_be_let_go(call, &row));
        // Every call of the port for a box names the place where the box's row stands, as the request to take it
        // down does: its provider keeps the account and its own row of the box there.
        let look_up = |batch, row| super::place_exit::look_up(call, batch, box_id, row);
        let after = match (row.up_told, row.state) {
            // A create told "not confirmed" may have made a box: its provider is asked what it shows under the key,
            // with the word left out, so that it answers on what it shows and never "gone" by silence. A box it shows
            // is up and its create was sent: the next pass sends an owed let-go. Any other answer tells nothing, and
            // the box stays for the Owner's write-off after the wait.
            (None, BoxState::CreateNotKnown) => match look_up(batch, &row)? {
                Some(RentState::Up {
                    resource, machine, ..
                }) => BoxRow {
                    state: BoxState::Up,
                    resource: Some(resource),
                    machine,
                    up_told: Some(true),
                    let_go_owed: owed,
                    ..row.clone()
                },
                _ => BoxRow {
                    let_go_owed: owed,
                    ..row.clone()
                },
            },
            // The word on the create has not come: no request to take the box down is sent, since "gone" or "not there"
            // before the create left is no proof, and the create could leave afterwards. A positive Up answer from the
            // provider proves the box exists and reads its observer and term.
            // The create was never sent: no box was made, there is nothing to take down, and the box is gone.
            (Some(false), _) => BoxRow {
                state: BoxState::Gone,
                let_go_owed: false,
                ..row.clone()
            },
            (
                None,
                BoxState::Asked
                | BoxState::UpNotTold
                | BoxState::Stopped
                | BoxState::LettingGo
                | BoxState::Gone
                | BoxState::Lost,
            ) => super::place_exit::pending_box(call, batch, box_id, &row, owed, now)?,
            (Some(true), _) | (None, BoxState::Up) => {
                // The word came late (or the create itself answered Up): the box is confirmed at its provider.
                let row = BoxRow {
                    up_told: Some(true),
                    state: if matches!(row.state, BoxState::UpNotTold | BoxState::CreateNotKnown) {
                        BoxState::Asked
                    } else {
                        row.state
                    },
                    ..row.clone()
                };
                // A request of the box that is held for an ask is marked beside it (`gpu.box_down`): the box is then
                // read as letting go, and its own row is left as it stands, since the held request is bound to it.
                let held: Option<BoxDownRow> = call.row(&super::renting::down_key(box_id));
                let state = if held.is_some() {
                    BoxState::LettingGo
                } else {
                    row.state
                };
                // The mark STANDS for the wait of the Setting, counted from its `at`, and no longer, whatever became
                // of the held request (the Owner said no, never answered, or said yes and the request did not take
                // with no word from the provider): a mark never stands for good.
                let wait_ms = call.setting_int(
                    &keys::RENT_DOWN_AGAIN_AFTER_MS,
                    crate::declaration::defaults::RENT_DOWN_AGAIN_AFTER_MS,
                );
                let marked = held.is_some_and(|mark| now.0 < mark.at.0.saturating_add(wait_ms));
                let down = |batch: &mut Batch, row: &BoxRow| -> Result<Option<BoxRow>, Refusal> {
                    match super::place_exit::try_down(call, batch, box_id, row, now)? {
                        super::place_exit::DownStep::Sent(sent) => Ok(Some(sent)),
                        _ => Ok(None),
                    }
                };
                let taken = if owed && state != BoxState::LettingGo {
                    match super::place_exit::try_down(call, batch, box_id, &row, now)? {
                        super::place_exit::DownStep::Sent(sent) => Some(sent),
                        super::place_exit::DownStep::Held => continue,
                        super::place_exit::DownStep::Unavailable => None,
                    }
                } else {
                    None
                };
                if let Some(sent) = taken {
                    sent
                } else {
                    let Some(told) = look_up(batch, &row)? else {
                        continue;
                    };
                    // A box that is letting go and that its provider still has is asked to go AGAIN: at once on the
                    // provider's word that its last delete failed; after the wait of the Setting, counted from the
                    // last request, when it shows the box up or stopped with its disk kept (a delete may still run
                    // inside that wait). Each request is counted on the row and goes as the first went. No count of
                    // requests settles the box: only the provider's "gone" does.
                    // ONE standing ask for a box: while a mark stands NOTHING is sent, on the word as well (the held
                    // request may have left on the Owner's yes and failed: it waits for the mark's end like any
                    // other). Past the mark's wait ONE new request is sent; held again, its mark replaces the old
                    // one in the same batch, so the loop asks once in each wait and a box never bills on unasked.
                    let letting_go = state == BoxState::LettingGo;
                    let waited = row
                        .down_at
                        .is_none_or(|at| now.0 >= at.0.saturating_add(wait_ms));
                    if claim::mismatched(&row, &told) {
                        let set_apart = BoxRow {
                            state: BoxState::UpNotTold,
                            ..row
                        };
                        if call.row(&row_key).as_ref() != Some(&set_apart) {
                            let key = row_key.clone();
                            let draft = call.draft_beside(&row_key, key, &set_apart)?;
                            *batch = call.put_as_read(std::mem::take(batch), draft);
                        }
                        continue;
                    }
                    // Some providers identify the observer only on a later Up. Never touch the
                    // box row while a held take-down mark stands; look_up keeps it beside the term.
                    let row = with_observer(row, &told, held.is_some());
                    match told {
                        RentState::Up { .. } if matches!(state, BoxState::Asked | BoxState::Up) => {
                            BoxRow {
                                state: BoxState::Up,
                                ..row
                            }
                        }
                        RentState::Gone { .. } => BoxRow {
                            state: BoxState::Gone,
                            ..row
                        },
                        RentState::Refused { word }
                            if letting_go && word == words::RENT_DELETE_FAILED && marked =>
                        {
                            continue;
                        }
                        RentState::Up { .. } | RentState::TakenAway
                            if letting_go && held.is_some() && (marked || !waited) =>
                        {
                            continue;
                        }
                        RentState::Up { .. } | RentState::TakenAway if letting_go && !waited => row,
                        RentState::Refused { word }
                            if letting_go && word == words::RENT_DELETE_FAILED =>
                        {
                            match down(batch, &row)? {
                                Some(sent) => sent,
                                None => continue,
                            }
                        }
                        RentState::Up { .. } | RentState::TakenAway if letting_go => {
                            match down(batch, &row)? {
                                Some(sent) => sent,
                                None => continue,
                            }
                        }
                        // "Not there" once is no proof for a box whose request's outcome is not known: the request may
                        // land later and bill to its end. Such a box is asked again until the end it was asked with
                        // has passed.
                        RentState::NotThere if state == BoxState::Asked && now < row.ends_at => row,
                        RentState::TakenAway | RentState::NotThere | RentState::Refused { .. } => {
                            BoxRow {
                                state: BoxState::Lost,
                                ..row
                            }
                        }
                        _ if held.is_some() => continue,
                        _ => row,
                    }
                }
            }
        };
        if after == row {
            continue;
        }
        // A written box takes the mark of its held request away: that request leaves no more.
        *batch = super::renting::down_mark_gone(
            call,
            call.put_as_read(
                std::mem::take(batch),
                call.draft_beside(&row_key, row_key.clone(), &after)?,
            ),
            box_id,
        );
    }
    Ok(())
}

fn with_observer(row: BoxRow, told: &RentState, held: bool) -> BoxRow {
    match told {
        RentState::Up {
            resource, machine, ..
        } if !held => BoxRow {
            resource: row.resource.or_else(|| Some(resource.clone())),
            machine: row.machine.or(*machine),
            ..row
        },
        _ => row,
    }
}
