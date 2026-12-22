//! What this pack has promised on the volumes of its machines: one row for each volume, which the placing loop
//! alone writes. The reads, the assessment and the check before a launch read the same rows.

use super::super::super::body::{Call, answer, numbered, part, parted, refuse};
use super::super::snapshot::Snapshot;
use super::super::{HEAD, live, read_head_unchecked, stored};
use super::{
    Ask, CHECK, Disk, Hold, LEASE, Lease, MIB, On, Verdict, Why, known, lane_bounds, named, plan,
    serves,
};
use crate::forms::{
    AttemptRef, AttemptRow, OfferRow, OrderRow, PlacementRow, Request, WorkloadPin,
};
use crate::{kinds, scope_bounds};
use core_pack_api::Answer;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::scope::{Moment, Place};
use core_pack_api::rows::store::{Batch, Row, RowKey};
use serde::{Deserialize, Serialize};
use std::cell::OnceCell;
use std::collections::BTreeMap;

/// A lease, the attempt it stands for and the moment that was placed.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct Placed {
    pub attempt: AttemptRef,
    pub at: Moment,
    pub lease: Lease,
}

/// A `gpu.disk_lease` row: every lease that stands on one volume. A pass that charges the volume writes this one row
/// over the version it read, so of two passes that read the same remaining bytes only one lands.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq, Eq)]
pub struct Leases {
    pub leases: Vec<Placed>,
}

/// One volume's row as this act has it.
#[derive(Default)]
struct Page {
    leases: Vec<Placed>,
    /// A row this pack cannot read may promise everything: nothing more goes to its volume.
    unreadable: bool,
    changed: bool,
}

/// Every promise on every volume, as one act reads it and adds to it.
pub(crate) struct Book<'a> {
    call: &'a Call<'a>,
    /// By machine, then volume.
    pages: BTreeMap<(Id, Id), Page>,
    /// The placed requests that name no disk, by machine; read when a named disk is first planned.
    scalar: OnceCell<Vec<(Id, Hold)>>,
    /// Those this act places itself.
    scalar_placed: Vec<(Id, Hold)>,
}

/// Who asks for room: the place of an order and, once the order is placed, the key its lease stands under.
pub(crate) struct Asker<'a> {
    pub book: &'a Book<'a>,
    pub place: Place,
    pub placed: Option<Id>,
}

/// One request for a named disk, beside everything that is promised on the machine.
pub(crate) struct Claim {
    ask: Ask,
    holds: Vec<Hold>,
    place: Option<Place>,
    /// For a placed attempt its lease: no other disk will do.
    leased: Option<Result<Lease, Why>>,
}

/// What a machine said of itself last: the only proof that nothing of a key is left on a volume.
struct Proof {
    offer: Option<OfferRow>,
    head: Option<Snapshot>,
}

/// Whether anything can still be written under a placement's key.
enum Over {
    No,
    /// Its machine never asked for the launch, and wrote the end on the word of its own scope, which did not know the
    /// key: nothing was written, and nothing will be.
    Unused,
    /// Nothing starts after this moment; what was written may still be there.
    Since(Moment),
}

fn in_bytes(mib: u64) -> u64 {
    // More MiB than there are bytes: more than any disk has room for.
    mib.checked_mul(MIB).unwrap_or(u64::MAX)
}

fn over(call: &Call, placed: &Placed) -> Over {
    let AttemptRef { order, n } = placed.attempt;
    // No machine takes a placement after its start window.
    let untaken = Moment(placed.at.0.saturating_add(call.window_ms()));
    let Some(row) = call.view.get(&numbered(kinds::ATTEMPT, order, n)) else {
        // An order that was erased took its placement along.
        let placement = call.view.get(&numbered(kinds::PLACEMENT, order, n));
        return placement.map_or(Over::Since(untaken), |_| Over::No);
    };
    match row.read_in_form::<AttemptRow>() {
        Ok(attempt) if attempt.end.is_none() => Over::No,
        Ok(attempt) if !attempt.launch_not_asked => Over::Since(row.stamp.when),
        // Where home serves too, its machine writes the end of a cancel and of a write-off as well: neither rests on
        // that word.
        Ok(attempt) if attempt.scope_not_known && row.stamp.machine == placed.lease.machine => {
            Over::Unused
        }
        Ok(_) => Over::Since(untaken.max(row.stamp.when)),
        Err(_) => Over::No,
    }
}

impl Proof {
    fn of(call: &Call, machine: Id) -> Proof {
        Proof {
            offer: call.offer(machine),
            head: stored(call, &RowKey::by_id(HEAD, machine)).unwrap_or(None),
        }
    }

    /// A lease is over when nothing can be written under its key any more and nothing of it is left. Until both are
    /// proved it stands, whatever became of the attempt.
    fn frees(&self, call: &Call, placed: &Placed) -> bool {
        match over(call, placed) {
            Over::No => false,
            Over::Unused => true,
            Over::Since(moment) => {
                self.left_the_scope(placed.lease.key, moment)
                    && self.left_the_volume(&placed.lease, moment)
            }
        }
    }

    /// The scope, asked after `since`, named no run and no kept payload of the key.
    fn left_the_scope(&self, key: Id, since: Moment) -> bool {
        self.offer.as_ref().is_some_and(|offer| {
            let facts = &offer.facts;
            offer.seen_at > since
                && facts.running.iter().all(|run| run.key != key)
                && !facts.ended.contains(&key)
        })
    }

    /// The leased place, measured after `since` and still the leased volume, shows no folder of the key.
    fn left_the_volume(&self, lease: &Lease, since: Moment) -> bool {
        let Some(head) = self.head.as_ref().filter(|head| head.stamp.at > since) else {
            return false;
        };
        let on_it = |disk: &&Disk| disk.mount.volume == lease.volume;
        let disks: Vec<&Disk> = head.places.iter().filter(on_it).collect();
        let measured = |disk: &&Disk| disk.mount.id == lease.place && known(disk).is_some();
        let readings = disks.iter().filter_map(|disk| known(disk));
        let mut folders = readings.flat_map(|reading| &reading.folders);
        disks.iter().any(measured)
            && folders.all(|(key, _)| *key != lease.key)
            && head.load.running.iter().all(|(key, _)| *key != lease.key)
    }
}

impl Page {
    /// The leases of a stored row that still stand.
    fn read(call: &Call, machine: Id, row: &Row) -> Page {
        let Ok(Leases { leases: stored }) = row.read_in_form() else {
            return Page {
                unreadable: true,
                ..Page::default()
            };
        };
        let proof = Proof::of(call, machine);
        let before = stored.len();
        let stands = |placed: &Placed| !proof.frees(call, placed);
        let leases: Vec<Placed> = stored.into_iter().filter(stands).collect();
        Page {
            changed: leases.len() != before,
            leases,
            unreadable: false,
        }
    }
}

impl<'a> Book<'a> {
    pub(crate) fn read(call: &'a Call<'a>) -> Book<'a> {
        let mut pages = BTreeMap::new();
        for (key, row) in call.view.scan(&LEASE, &[]) {
            let ids = parted(&key).and_then(|(id, rest)| Some((id, Id::from_stored(rest)?)));
            if let Some((machine, volume)) = ids {
                pages.insert((machine, volume), Page::read(call, machine, &row));
            }
        }
        Book {
            call,
            pages,
            scalar: OnceCell::new(),
            scalar_placed: Vec::new(),
        }
    }

    fn placed(&self) -> impl Iterator<Item = &Placed> {
        self.pages.values().flat_map(|page| &page.leases)
    }

    fn leases(&self) -> impl Iterator<Item = &Lease> {
        self.placed().map(|placed| &placed.lease)
    }

    fn lease(&self, key: Id) -> Option<&Lease> {
        self.leases().find(|lease| lease.key == key)
    }

    /// Everything promised on `machine`: each lease on its volume, and on the scratch the requests that name no disk.
    fn holds(&self, machine: Id) -> Vec<Hold> {
        let mut holds: Vec<Hold> = self
            .leases()
            .filter(|lease| lease.machine == machine)
            .map(Lease::hold)
            .collect();
        for ((_, volume), _) in self
            .pages
            .iter()
            .filter(|((on, _), page)| *on == machine && page.unreadable)
        {
            holds.push(Hold {
                key: *volume,
                on: On::Volume(*volume),
                bytes: u64::MAX,
            });
        }
        let scalar = self.scalar.get_or_init(|| self.scalar_in_flight());
        let placed = scalar.iter().chain(&self.scalar_placed);
        holds.extend(
            placed
                .filter(|(on, _)| *on == machine)
                .map(|(_, hold)| hold.clone()),
        );
        holds
    }

    /// The placed requests that name no disk and whose attempt has no end, with the machine of each.
    fn scalar_in_flight(&self) -> Vec<(Id, Hold)> {
        let view = self.call.view;
        let in_flight = |open: &[u8]| {
            let (order, _) = parted(open)?;
            let prefix = part(kinds::PLACEMENT, order, &[]).key;
            let (number, row) = view.scan(&kinds::PLACEMENT, &prefix).pop()?;
            let placement: PlacementRow = row.read_in_form().ok()?;
            // An attempt is keyed as its placement.
            let attempt = view.get(&RowKey::new(kinds::ATTEMPT, number));
            let ended = attempt
                .and_then(|row| row.read_in_form::<AttemptRow>().ok())
                .is_some_and(|attempt| attempt.end.is_some());
            if ended || self.lease(placement.key).is_some() {
                return None;
            }
            let order = view.get(&RowKey::by_id(kinds::ORDER, order))?;
            let order: OrderRow = order.read_in_form().ok()?;
            Some((placement.machine, on_scratch(placement.key, &order.request)))
        };
        let open = view.scan(&kinds::OPEN, &[]);
        open.iter().filter_map(|(key, _)| in_flight(key)).collect()
    }

    /// Promises the disk of an attempt that is being placed, before anything is spent on it. False when the plan that
    /// said it fits gives no volume: then nothing is placed.
    pub(crate) fn promise(
        &mut self,
        claim: Option<&Claim>,
        request: &Request,
        machine: Id,
        attempt: AttemptRef,
        key: Id,
    ) -> bool {
        let Some(claim) = claim else {
            self.scalar_placed.push((machine, on_scratch(key, request)));
            return true;
        };
        let Some(mut map) = read_head_unchecked(self.call, machine).0 else {
            return false;
        };
        // The assessment has just judged this very sample, its age included.
        map.stale = false;
        let plan = plan(Some(&map), &claim.holds, &claim.ask, claim.place.as_ref());
        let Some(lease) = plan.lease(key, &map) else {
            return false;
        };
        let page = self.pages.entry((machine, lease.volume)).or_default();
        page.changed = true;
        page.leases.push(Placed {
            attempt,
            at: self.call.cx.at,
            lease,
        });
        true
    }

    /// `request` as the machine's scalar bears it: whole, or without the bytes of a lease that is on no scratch.
    pub(crate) fn borne_by_scalar(&self, key: Id, request: &Request) -> Request {
        let elsewhere = self.lease(key).is_some_and(|lease| !lease.scratch);
        Request {
            disk_mib: if elsewhere { 0 } else { request.disk_mib },
            ..request.clone()
        }
    }

    /// Takes from the scalar of each offer what stands leased on that machine's scratch and its scope does not show
    /// yet, so a request that names no disk is not placed on the same bytes.
    pub(crate) fn charge_scalars(&self, offers: &mut [(Id, OfferRow)]) {
        for (machine, offer) in offers {
            let proof = &offer.facts;
            let shown = |key: Id| {
                proof.running.iter().any(|run| run.key == key) || proof.ended.contains(&key)
            };
            let on_scratch = |lease: &&Lease| lease.machine == *machine && lease.scratch;
            let leased = self.leases().filter(on_scratch);
            let mib = leased
                .filter(|lease| !shown(lease.key))
                .fold(0_u64, |sum, lease| {
                    sum.saturating_add(lease.bytes.div_ceil(MIB))
                });
            offer.facts.disk_free_mib = offer.facts.disk_free_mib.saturating_sub(mib);
        }
    }

    /// What the launch of the attempt under `key` requires of its scope: the bounds of the pin and, for a named disk,
    /// the one place and the volume its lease stands on, and the place of its order, which is who asked for the disk.
    pub(crate) fn launch_bounds(&self, pin: &WorkloadPin, key: Id) -> Vec<Name> {
        let mut required = scope_bounds::required_of(pin);
        if let Some(placed) = self.placed().find(|placed| placed.lease.key == key) {
            let order = RowKey::by_id(kinds::ORDER, placed.attempt.order);
            let place = self.call.view.get(&order).map(|row| row.place);
            required.extend(placed.lease.bounds());
            required.extend(place.iter().flat_map(lane_bounds));
        }
        required
    }

    /// Writes every volume this act charged or freed, each over the version it was read at.
    pub(crate) fn write(self, mut batch: Batch) -> Result<Batch, Refusal> {
        for ((machine, volume), page) in self.pages {
            if !page.changed {
                continue;
            }
            let key = part(LEASE, machine, &volume.to_stored());
            let row = Leases {
                leases: page.leases,
            };
            batch = self.call.put_as_read(batch, self.call.draft(key, &row)?);
        }
        Ok(batch)
    }
}

fn on_scratch(key: Id, request: &Request) -> Hold {
    Hold {
        key,
        on: On::Scratch,
        bytes: in_bytes(request.disk_mib),
    }
}

impl Asker<'_> {
    /// What `request` claims of the disks its pin names on `machine`; `None` when the pin names none.
    pub(crate) fn claim(&self, pin: &WorkloadPin, request: &Request, machine: Id) -> Option<Claim> {
        let bare = Claim::bare(pin, request, machine)?;
        let leased = |key| self.book.lease(key).cloned().ok_or(Why::NoLease);
        Some(Claim {
            holds: self.book.holds(machine),
            place: Some(self.place),
            leased: self.placed.map(leased),
            ..bare
        })
    }
}

impl Claim {
    /// The claim by itself, for a caller that is told neither the order's place nor what else is promised.
    pub(crate) fn bare(pin: &WorkloadPin, request: &Request, machine: Id) -> Option<Claim> {
        let places = named(&pin.require);
        (!places.is_empty()).then(|| Claim {
            ask: Ask {
                machine,
                bytes: in_bytes(request.disk_mib),
                places,
                booking: true,
            },
            holds: Vec::new(),
            place: None,
            leased: None,
        })
    }

    /// Whether the machine takes the claim on `map`: on any disk the pin names or, once placed, on the leased volume.
    pub(crate) fn verdict(&self, map: Option<&Snapshot>) -> Verdict {
        let place = self.place.as_ref();
        match &self.leased {
            None => plan(map, &self.holds, &self.ask, place).verdict(),
            Some(Err(why)) => Verdict::NoAnswer(*why),
            Some(Ok(lease)) => {
                let bytes = self.ask.bytes;
                let asked = Lease {
                    bytes,
                    ..lease.clone()
                };
                let renewed = asked.renewed(map, &self.holds, place);
                renewed.err().unwrap_or(Verdict::Fits)
            }
        }
    }
}

/// `gpu.storage.fit` and `gpu.storage.check`: one plan for the lanes of the call's place, beside everything that is
/// promised on the machine. The one answers it whatever it says; the other refuses unless the bytes fit.
pub(crate) fn storage(call: &Call, verb: &Name) -> Result<Answer, Refusal> {
    let ask: Ask = call.args()?;
    let place = &call.cx.place;
    // A caller none of whose lanes lies on the machine learns nothing of it.
    let has_a_lane = |map: &Snapshot| map.places.iter().any(|disk| serves(disk, place));
    let mut map = live(call, ask.machine)?.filter(has_a_lane);
    if let Some(map) = &mut map {
        map.stale |= map.stamp.at > call.cx.at;
    }
    let holds = Book::read(call).holds(ask.machine);
    let plan = plan(map.as_ref(), &holds, &ask, Some(place));
    match plan.verdict().word() {
        Some(word) if *verb == CHECK => Err(refuse(word, plan.to_string())),
        _ => Ok(answer(&plan)),
    }
}
