macro_rules! slot_stage_blob {
    () => {
    // Need G3. Each staging is one part, bounded by a Setting as the working memory it takes; the part is sealed
    // into the Store's staging on this machine at once, and only its hash and its scan stay here, with the act's sum.
    // The act's commit binds the parts its batch uses as they lie; the act's end removes those no row uses
    // (`super::go_on`). A part that holds a pattern of Secret's scan lies sealed on the disk until its act ends.
    fn stage_blob(&self, bytes: &[u8]) -> Result<BlobHash, Refusal> {
        if let Some(refusal) = self.stopped.borrow().clone() {
            return Err(refusal);
        }
        self.no_carried_answer_held()?;
        use crate::tables::keys;
        let mut gate = self.gate.try_borrow_mut().map_err(|_| {
            Refusal::new(
                super::words::NESTED_TOO_DEEP,
                "the Gate is already lent to a call of this body",
            )
        })?;
        let (one, act) = (
            crate::tick::bound_in_force(&gate, &keys::LARGE_BYTES_ONE_MAX)?,
            crate::tick::bound_in_force(&gate, &keys::LARGE_BYTES_ACT_MAX)?,
        );
        // Both bounds are judged on the length alone, before a byte is hashed or copied.
        let size = bytes.len() as u64;
        if let Some(one) = one.filter(|one| size > *one) {
            return Err(Refusal::new(
                super::words::LARGE_BYTES_OVER_BOUND,
                format!(
                    "{size} bytes staged at once, and the Setting {} allows {one}",
                    keys::LARGE_BYTES_ONE_MAX
                ),
            ));
        }
        let mut staged = self.staged.borrow_mut();
        let held = self.staged_sum.get();
        let hash = BlobHash::of(bytes);
        if staged.contains_key(&hash) {
            return Ok(hash);
        }
        if let Some(act) = act.filter(|act| held.saturating_add(size) > *act) {
            return Err(Refusal::new(
                super::words::LARGE_BYTES_OVER_BOUND,
                format!(
                    "{size} bytes staged after {held} in this act, and the Setting {} allows {act} for one act",
                    keys::LARGE_BYTES_ACT_MAX
                ),
            ));
        }
        let is_read = gate
            .tables
            .verbs
            .get(&self.header.act.verb)
            .is_some_and(|verb| !verb.decl.is_write());
        let part = if is_read {
            // A read verb cannot write rows or bind `UseBlob`, so keep staged bytes (such as guest
            // code in `codemode.view`) in memory for this act alone without disk encryption/fsync.
            StagedPart::ephemeral(bytes.to_vec())
        } else {
            let part = StagedPart::scanned(bytes);
            crate::commit::stage_blob(&mut gate, bytes)?;
            // Each open act holds what it staged (S71's second reading, HIGH): an inner act that stages and binds the same
            // bytes gives back its own hold at its end, and the outer act's hold keeps the file until the outer act ends.
            gate.staged_parts.push(hash);
            part
        };
        staged.insert(hash, part);
        self.staged_sum.set(held.saturating_add(size));
        Ok(hash)
    }
    };
}
pub(super) use slot_stage_blob;

macro_rules! slot_read_blob {
    () => {
    // Need G3. The view the body hands in is NOT asked: a body can make a view of its own. The row is judged by
    // the narrowed view the Gate made for this act, and the bytes by the Store's own list of what that row uses.
    // The stretch is judged on the length the Store says, before a byte of it is copied for the body; what a
    // length and a stretch cost inside the Store is the Store's mark (`core_store::Store::blob_len`).
    fn read_blob(
        &self,
        _view: &dyn View,
        row: &RowKey,
        hash: &BlobHash,
        range: ByteRange,
    ) -> Result<Vec<u8>, Refusal> {
        if let Some(refusal) = self.stopped.borrow().clone() {
            return Err(refusal);
        }
        // One word and one sentence for a row that is not there, a row this act's view hides, and a row that does not use these bytes.
        let none = || {
            Refusal::new(
                super::words::NO_SUCH_LARGE_BYTES,
                format!(
                    "no row of {} that this act may read uses those large bytes",
                    row.table
                ),
            )
        };
        if !(self.header.gives)(row) {
            return Err(none());
        }
        let gate = self.gate.try_borrow().map_err(|_| {
            Refusal::new(
                super::words::NESTED_TOO_DEEP,
                "the Gate is already lent to a call of this body",
            )
        })?;
        if !gate.store.blobs_of_row(row).contains(hash) {
            return Err(none());
        }
        let len = gate.store.blob_len(hash)?.ok_or_else(none)?;
        // The stretch is judged against the length before anything is sized by it.
        if range
            .from
            .checked_add(range.len)
            .is_none_or(|end| end > len)
        {
            return Err(Refusal::new(
                super::words::RANGE_PAST_THE_END,
                format!(
                    "the stretch from {} of {} bytes ends past the end of the {len} large bytes",
                    range.from, range.len
                ),
            ));
        }
        let stretch = gate.store.blob_range(hash, range)?.ok_or_else(none)?;
        // The stretch is in the body's hands: its act keeps no answer, so that no stored row holds bytes past their erase.
        self.read_bytes.set(true);
        Ok(stretch)
    }
    };
}
pub(super) use slot_read_blob;
