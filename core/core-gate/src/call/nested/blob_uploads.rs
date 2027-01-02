//! An upload of large bytes that goes on over several acts (`CoreCalls::begin_blob_upload` and its kin). The bytes
//! are in the Store's staging, sealed; here is who may go on with each upload, and what Secret's scan found so far.
//! Memory of this open Gate only: a stop ends every upload, and the Store's next open removes its file.

use super::{GateCalls, words};
use crate::Gate;
use crate::tables::keys;
use core_base::fingerprint::Id;
use core_base::register::{Name, Refusal};
use core_decls::grant::Holder;
use core_rows::scope::Place;
use core_secret::scan::{SCAN_WINDOW_BYTES, first_pattern_in, first_pattern_in_stored};
use std::cell::RefMut;

/// An upload nobody went on with for this long, by the recording clock, is ended and its bytes removed.
pub(crate) const BLOB_UPLOAD_TTL_MS: u64 = 30 * 60 * 1000;
/// The most uploads open at once in this Gate.
pub(crate) const MAX_OPEN_BLOB_UPLOADS: usize = 128;
/// The most uploads one actor has open at once.
pub(crate) const MAX_OPEN_BLOB_UPLOADS_PER_ACTOR: usize = 32;

/// Whose an upload is. Only an act with all four the same goes on with it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct BlobUploadOwner {
    pack: Name,
    actor: Holder,
    for_whom: Holder,
    place: Place,
}

/// One open upload. How far it is and when it was last asked for, the Store knows.
pub(crate) struct ActiveBlobUpload {
    pub(super) owner: BlobUploadOwner,
    pub(super) scanner: StreamingSecretScanner,
    pub(super) bytes_written: u64,
    pub(super) expected_bytes: Option<u64>,
}

/// Secret's scan of bytes that come a piece at a time: what [`super::StagedPart::scanned`] finds in the whole.
///
/// The bytes kept from before a piece are [`SCAN_WINDOW_BYTES`], not the shorter overlap the scan's own windows
/// share. A private key block may be longer than that overlap: the scan names one by its BEGIN line once armored
/// text runs on to the end of a whole window. With a whole window kept, a BEGIN line leaves the kept bytes only in a
/// scan that held a whole window after it, so the scan has named its block by then.
///
/// One difference stays. A body in the stored form is also read field by field, which needs the whole of it: an
/// upload in several pieces is read so only while all of it is at most one window long.
#[derive(Default)]
pub(crate) struct StreamingSecretScanner {
    /// The last bytes taken, at most [`SCAN_WINDOW_BYTES`].
    tail: Vec<u8>,
    /// Bytes came before `tail`.
    tail_is_cut: bool,
    /// The first pattern, and the first other than that one (`StagedPart::found`).
    found: (Option<Name>, Option<Name>),
}

impl StreamingSecretScanner {
    pub(super) fn update(&mut self, chunk: &[u8]) {
        // With two patterns known the answer for every allowed pattern is known.
        if chunk.is_empty() || self.found.1.is_some() {
            return;
        }
        let mut read = std::mem::take(&mut self.tail);
        read.extend_from_slice(chunk);
        let first_in = match self.tail_is_cut {
            true => first_pattern_in,
            false => first_pattern_in_stored,
        };
        if self.found.0.is_none() {
            self.found.0 = first_in(&read, None);
        }
        if let Some(first) = &self.found.0 {
            self.found.1 = first_in(&read, Some(first));
        }
        let cut = read.len().saturating_sub(SCAN_WINDOW_BYTES);
        self.tail_is_cut |= cut > 0;
        // A vector of its own length: the piece's memory goes now.
        self.tail = read.split_off(cut);
    }

    pub(super) fn finish(self) -> (Option<Name>, Option<Name>) {
        self.found
    }
}

/// One word and one sentence for an upload that is not open, has run out, or is another's.
pub(super) fn no_such_upload() -> Refusal {
    Refusal::new(
        words::NO_SUCH_LARGE_BYTES,
        "no upload of large bytes with this id is open to this act",
    )
}

/// The two bounds in force on large bytes: on one staging, and on an act's sum.
pub(super) fn large_bytes_bounds(gate: &Gate) -> Result<(Option<u64>, Option<u64>), Refusal> {
    Ok((
        crate::tick::bound_in_force(gate, &keys::LARGE_BYTES_ONE_MAX)?,
        crate::tick::bound_in_force(gate, &keys::LARGE_BYTES_ACT_MAX)?,
    ))
}

pub(super) fn within_one_staging(size: u64, one: Option<u64>) -> Result<(), Refusal> {
    match one.filter(|one| size > *one) {
        None => Ok(()),
        Some(one) => Err(Refusal::new(
            words::LARGE_BYTES_OVER_BOUND,
            format!(
                "{size} bytes staged at once, and the Setting {} allows {one}",
                keys::LARGE_BYTES_ONE_MAX
            ),
        )),
    }
}

pub(super) fn within_the_act(size: u64, held: u64, act: Option<u64>) -> Result<(), Refusal> {
    match act.filter(|act| held.saturating_add(size) > *act) {
        None => Ok(()),
        Some(act) => Err(Refusal::new(
            words::LARGE_BYTES_OVER_BOUND,
            format!(
                "{size} bytes staged after {held} in this act, and the Setting {} allows {act} for one act",
                keys::LARGE_BYTES_ACT_MAX
            ),
        )),
    }
}

/// Refused when one more upload of `owner`'s actor would be over a bound.
pub(super) fn room_for_one_more(gate: &Gate, owner: &BlobUploadOwner) -> Result<(), Refusal> {
    let over = |whose: &str, most: usize| {
        let why = format!(
            "{whose} has {most} uploads of large bytes open, the most at once; finish or cancel one first"
        );
        Err(Refusal::new(words::LARGE_BYTES_OVER_BOUND, why))
    };
    let of_actor = gate
        .blob_uploads
        .values()
        .filter(|open| open.owner.actor == owner.actor);
    if of_actor.count() >= MAX_OPEN_BLOB_UPLOADS_PER_ACTOR {
        return over("this actor", MAX_OPEN_BLOB_UPLOADS_PER_ACTOR);
    }
    if gate.blob_uploads.len() >= MAX_OPEN_BLOB_UPLOADS {
        return over("this vault", MAX_OPEN_BLOB_UPLOADS);
    }
    Ok(())
}

/// An id no one can foresee, made from fresh bytes of Secret's. It is made under the purpose of an act's random
/// bytes: a purpose of its own would change the core's declaration.
pub(super) fn fresh_upload_id() -> Id {
    let entropy = core_secret::FileKey::generate().seal(0, b"gate.blob.upload");
    Id::of(
        super::super::PURPOSE_ACT_RANDOM,
        &[b"gate.blob.upload", &entropy],
    )
}

impl<'g> GateCalls<'g> {
    /// The Gate, for one call on an upload, once the uploads that ran out are ended. Refused as a staging is, and to
    /// a read verb, which can bind nothing.
    pub(super) fn gate_for_upload(&self) -> Result<RefMut<'_, &'g mut Gate>, Refusal> {
        if let Some(refusal) = self.stopped.borrow().clone() {
            return Err(refusal);
        }
        self.no_carried_answer_held()?;
        let mut gate = self.gate.try_borrow_mut().map_err(|_| {
            Refusal::new(
                words::NESTED_TOO_DEEP,
                "the Gate is already lent to a call of this body",
            )
        })?;
        let verb = gate.tables.verbs.get(&self.header.act.verb);
        if !verb.is_some_and(|verb| verb.decl.is_write()) {
            return Err(Refusal::new(
                words::LARGE_BYTES_USE_REFUSED,
                format!(
                    "{} is no write verb, so it uploads no large bytes",
                    self.header.act.verb
                ),
            ));
        }
        crate::commit::sweep_blob_uploads(&mut gate, self.times.recording.0);
        Ok(gate)
    }

    pub(super) fn upload_owner(&self) -> BlobUploadOwner {
        BlobUploadOwner {
            pack: self.pack.clone(),
            actor: self.header.act.actor,
            for_whom: self.header.act.for_whom,
            place: self.header.act.place,
        }
    }

    /// Refused unless the upload is open and this act's.
    pub(super) fn owns_upload(&self, gate: &Gate, upload_id: &Id) -> Result<(), Refusal> {
        let open = gate.blob_uploads.get(upload_id);
        match open.is_some_and(|open| open.owner == self.upload_owner()) {
            true => Ok(()),
            false => Err(no_such_upload()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::StagedPart;
    use super::*;
    use core_secret::scan::{AWS_ACCESS_KEY_ID, GITHUB_TOKEN, PRIVATE_KEY_BLOCK, RECOVERY_PHRASE};

    fn streamed<'a>(pieces: impl IntoIterator<Item = &'a [u8]>) -> (Option<Name>, Option<Name>) {
        let mut scanner = StreamingSecretScanner::default();
        pieces.into_iter().for_each(|piece| scanner.update(piece));
        scanner.finish()
    }

    fn whole(bytes: &[u8]) -> (Option<Name>, Option<Name>) {
        StagedPart::scanned(bytes).found
    }

    /// Values of the patterns, put together here so that no file of the repository holds one.
    fn aws() -> String {
        ["AK", "IA", "QWERTYUIOP234567"].concat()
    }
    fn github() -> String {
        ["gh", "p_", &"a1B2".repeat(9)].concat()
    }
    fn private_key(body_len: usize) -> String {
        let line = "MIIEvQIBADANBgkqhkiG9w0BAQEFAASCBKcwggSjAgEAAoIBAQC7VJTUt9Us8cKj\n";
        let label = ["PRIVATE", " KEY"].concat();
        let body = line.repeat(body_len.div_ceil(line.len()));
        format!("-----BEGIN {label}-----\n{body}-----END {label}-----")
    }
    fn phrase() -> String {
        "legal winner thank year wave sausage worth useful legal winner thank yellow".into()
    }

    /// Words that hold no pattern and no list of words of a phrase.
    fn filler(len: usize) -> Vec<u8> {
        b"row 17: nothing 0f n0te; "
            .iter()
            .copied()
            .cycle()
            .take(len)
            .collect()
    }

    #[test]
    fn a_secret_cut_at_any_byte_by_the_edge_of_two_pieces_is_found() {
        let values = [
            (aws(), AWS_ACCESS_KEY_ID),
            (github(), GITHUB_TOKEN),
            (private_key(300), PRIVATE_KEY_BLOCK),
            (phrase(), RECOVERY_PHRASE),
        ];
        for (secret, pattern) in values {
            let all = [
                filler(1_000),
                b" . ".to_vec(),
                secret.clone().into_bytes(),
                b" . ".to_vec(),
                filler(1_000),
            ]
            .concat();
            for cut in 1_003..=1_003 + secret.len() {
                let (before, after) = all.split_at(cut);
                assert_eq!(
                    streamed([before, after]).0,
                    Some(pattern.clone()),
                    "{pattern} cut at {cut}"
                );
            }
        }
    }

    /// The pieces are of many lengths, the value lies past the first window, and its edges fall anywhere in them.
    #[test]
    fn a_secret_far_into_pieces_of_any_length_is_found() {
        for (secret, pattern) in [
            (aws(), AWS_ACCESS_KEY_ID),
            (private_key(2_000), PRIVATE_KEY_BLOCK),
            (phrase(), RECOVERY_PHRASE),
        ] {
            let all = [
                filler(150_000),
                b" . ".to_vec(),
                secret.into_bytes(),
                b" . ".to_vec(),
                filler(90_000),
            ]
            .concat();
            for piece in [2_999, 4_096, 65_536, 100_000] {
                assert_eq!(
                    streamed(all.chunks(piece)).0,
                    Some(pattern.clone()),
                    "{pattern} in pieces of {piece}"
                );
            }
        }
    }

    /// A block longer than the overlap of the scan's windows, and one longer than a whole window.
    #[test]
    fn a_private_key_longer_than_any_kept_tail_is_found_across_pieces() {
        for body in [20_000, 50_000, 200_000] {
            let all = [
                filler(40_000),
                b"\n".to_vec(),
                private_key(body).into_bytes(),
                b"\n".to_vec(),
                filler(40_000),
            ]
            .concat();
            for piece in [3_001, 17_000, 18_000, 65_536, 90_000] {
                let found = streamed(all.chunks(piece)).0;
                assert_eq!(
                    found,
                    Some(PRIVATE_KEY_BLOCK),
                    "a body of {body} in pieces of {piece}"
                );
            }
        }
    }

    /// The Owner lets one pattern through: another in the same upload is still named, whichever comes first.
    #[test]
    fn two_patterns_in_pieces_of_their_own_are_both_kept() {
        let (first, second) = (github().into_bytes(), aws().into_bytes());
        let all = [
            b"a ".to_vec(),
            first,
            filler(200_000),
            b" ".to_vec(),
            second,
            b" z".to_vec(),
        ]
        .concat();
        let found = streamed(all.chunks(50_000));
        assert_eq!(found, (Some(GITHUB_TOKEN), Some(AWS_ACCESS_KEY_ID)));
        assert_eq!(found, whole(&all));
        let part = StagedPart::from_scanned(found);
        assert!(part.on_disk());
        assert_eq!(
            part.pattern_other_than(Some(&GITHUB_TOKEN)),
            Some(AWS_ACCESS_KEY_ID)
        );
        assert_eq!(
            part.pattern_other_than(Some(&AWS_ACCESS_KEY_ID)),
            Some(GITHUB_TOKEN)
        );
    }

    #[test]
    fn clean_bytes_are_clean_in_pieces_and_the_kept_tail_is_bounded() {
        let all = filler(700_000);
        assert_eq!(streamed(all.chunks(33_333)), (None, None));
        assert_eq!(streamed([]), (None, None));
        let mut scanner = StreamingSecretScanner::default();
        scanner.update(&all);
        scanner.update(b"");
        assert_eq!(scanner.tail.len(), SCAN_WINDOW_BYTES);
        assert!(scanner.tail.capacity() < 2 * SCAN_WINDOW_BYTES);
    }

    /// A body in the stored form whose raw bytes hide a phrase: only its decoded field shows it.
    #[test]
    fn a_short_body_in_the_stored_form_is_read_field_by_field_over_two_pieces() {
        #[derive(serde::Serialize)]
        struct Body {
            words: Vec<u8>,
        }
        // In a list of numbers each byte of the dash takes two bytes, so the raw gap between two words is too long.
        let words = phrase().replace(' ', " \u{2014} ").into_bytes();
        let body = core_rows::form::encode(&Body { words }).expect("a body encodes");
        assert_eq!(first_pattern_in(&body, None), None, "the raw bytes hide it");
        assert_eq!(whole(&body).0, Some(RECOVERY_PHRASE));
        assert_eq!(streamed(body.chunks(body.len().div_ceil(2))), whole(&body));
    }
}
