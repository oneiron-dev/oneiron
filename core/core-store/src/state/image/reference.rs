//! The image as a value of plain maps, read by the canonical reader alone: what the streamed writer and the streamed
//! reader are held to, for tests.

use super::super::*;
use crate::tests::{K, T, WORK, place, stamp};
use crate::{ReaderRule, Shape};
use core_rows::readers::Readers;
use proofs_harness::proptest::{self, prelude::*};

/// The layout of an image. The canonical reader takes only the bytes it writes itself for the value it read.
#[derive(Serialize, Deserialize)]
struct ImageIn {
    seq: u64,
    rows: BTreeMap<RowKey, Row>,
    markers: BTreeMap<MarkerKey, Marker>,
    feed: Vec<FeedItem>,
    pruned_through: u64,
    cursors: BTreeMap<Vec<u8>, Cursor>,
    kinds: Option<BTreeMap<Name, KindDecl>>,
    blob_uses: BTreeMap<BlobHash, u64>,
    blob_rows: BTreeMap<RowKey, BTreeSet<BlobHash>>,
    commit_of_row: BTreeMap<RowKey, u64>,
}

impl State {
    /// The whole moment as the plain bytes of one image.
    pub fn image(&self) -> Vec<u8> {
        let mut out = Vec::new();
        let whole = self.gathered();
        whole.stream_image(Some(&mut out)).expect("a moment of the store encodes");
        out
    }

    /// The moment an image holds (tests only; live opens stream via [`State::read_image`]).
    pub fn from_image(plain: &[u8]) -> Result<State, Refusal> {
        let mut state = State::read_image(&mut &plain[..])
            .map_err(|why| Refusal::new(words::DAMAGED, format!("the image of the store ({why:?})")))?;
        let State { rows, kinds, .. } = &mut state;
        rows.settle(kinds.as_deref());
        Ok(state)
    }
}

/// Whether `plain` is an image, by the canonical reader.
fn is_an_image(plain: &[u8]) -> bool {
    core_rows::form::decode::<ImageIn>(plain).is_ok_and(|image| {
        let seqs: Vec<u64> = image.feed.iter().map(|item| item.entry.seq).collect();
        image.pruned_through <= image.seq
            && seqs.is_sorted()
            && seqs.iter().all(|seq| *seq > image.pruned_through && *seq <= image.seq)
    })
}

/// A moment with every field of an image in use, and keys on both sides of each length a shorter form ends at.
fn moment() -> State {
    let mut held = KindDecl::new(K, T, Shape::Table);
    held.readers = ReaderRule::Holders;
    held.goes_with.push(T);
    let open = KindDecl::new(Name::new("open"), T, Shape::Record);
    let state = State::default().with_kinds([(held.name.clone(), held), (open.name.clone(), open)].into());
    let mut inside = place();
    inside.project = core_rows::scope::Axis::One(stamp().who);
    let readers = Readers::named([stamp().who]).meet(&Readers::roster(inside.world));
    let mut ops = Vec::new();
    for n in [0usize, 1, 31, 32, 255, 256, 300] {
        let key = RowKey::new(T, vec![200; n]);
        let row = Row::new(K, if n % 2 == 0 { place() } else { inside }, stamp(), vec![n as u8; n]);
        let row = if n > 255 { row.with_readers(Some(readers.clone())) } else { row };
        ops.push(Op::Put { key: key.clone(), row });
        ops.push(Op::UseBlobFor { key: key.clone(), hash: BlobHash::of(&[n as u8]) });
        ops.push(Op::UseBlobFor { key, hash: BlobHash::of(b"shared") });
        ops.push(Op::Owe { work: WORK, key: vec![n as u8; n] });
        ops.push(Op::Resync { reader: vec![n as u8; n], through: 0, at: Moment(1 << n.min(63)) });
    }
    ops.push(Op::Delete { key: RowKey::new(T, vec![200]) });
    let change = Change { expects: Vec::new(), ops };
    State::steps(state, &change, &|_| true, false).unwrap().next
}

fn streamed(plain: &[u8]) -> Option<Vec<u8>> {
    State::read_image(&mut &plain[..]).ok().map(|state| state.image())
}

/// A stream that gives a few bytes at a time.
struct Trickle<'a>(&'a [u8], usize);

impl std::io::Read for Trickle<'_> {
    fn read(&mut self, out: &mut [u8]) -> std::io::Result<usize> {
        let n = out.len().min(self.0.len()).min(self.1);
        out[..n].copy_from_slice(&self.0[..n]);
        self.0 = &self.0[n..];
        Ok(n)
    }
}

#[test]
fn an_image_reads_back_as_the_moment_it_was_written_from() {
    for state in [State::default(), moment()] {
        let plain = state.image();
        for step in [1, 7, usize::MAX] {
            let read = State::read_image(&mut Trickle(&plain, step)).unwrap();
            assert!(read.image() == plain, "{step} bytes at a time");
        }
        // Cut anywhere, or with a byte behind it, it is no image.
        for end in 0..plain.len() {
            assert!(State::read_image(&mut &plain[..end]).is_err(), "cut at {end}");
        }
        assert!(State::read_image(&mut &[&plain[..], &[0]].concat()[..]).is_err());
    }
}

/// True when the streamed reader takes `changed`; the canonical reader must say the same of it.
fn judged_alike(changed: &[u8]) -> bool {
    let read = streamed(changed);
    assert_eq!(read.is_some(), is_an_image(changed));
    read.is_some()
}

/// Each byte of the image changed: the streamed reader takes what the canonical reader takes, and refuses the rest.
#[test]
fn a_changed_image_is_judged_as_the_canonical_reader_judges_it() {
    let plain = moment().image();
    let mut taken = 0;
    for at in 0..plain.len() {
        for flip in [1, 0x10, 0x80] {
            let mut changed = plain.clone();
            changed[at] ^= flip;
            taken += usize::from(judged_alike(&changed));
        }
    }
    assert!(taken > 0, "a changed body is another image");
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(512))]
    #[test]
    fn no_bytes_are_judged_otherwise_than_the_canonical_reader_judges_them(
        cuts in proptest::collection::vec((any::<proptest::sample::Index>(), any::<proptest::sample::Index>(), any::<proptest::sample::Index>()), 1..4),
    ) {
        // Runs of the image itself moved over others: lengths, heads and fields that mean something, in wrong places.
        let mut changed = moment().image();
        for (from, to, len) in cuts {
            let len = 1 + len.index(40);
            let (from, to) = (from.index(changed.len() - len), to.index(changed.len() - len));
            changed.copy_within(from..from + len, to);
        }
        judged_alike(&changed);
    }
}
