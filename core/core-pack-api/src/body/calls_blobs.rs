macro_rules! methods {
    () => {
    /// Stages large bytes for this act and answers with their hash. Staged bytes are kept only when a row of
    /// the act's batch uses them (`Batch::use_blob`, on a row that same batch puts); the hash alone opens nothing.
    /// Each call stages its bytes to the disk at once, sealed, and the act keeps only their hash and length in
    /// working memory; they are kept only by the commit that pins them to their row: an act that refuses, is held
    /// or kept waiting, or whose batch uses none of them, leaves no byte (the core takes the staged file back). A
    /// staging the disk cannot take is refused `store.staging_not_written` and leaves nothing. Two bounds, each a
    /// Setting the refusal names: on one staging and on an act's sum.
    /// The bytes go with the LAST row that uses them: when that row is deleted or erased, their file leaves this
    /// machine after that commit. An archived row keeps its bytes (it may be restored).
    /// It can NOT bind bytes the act did not stage itself (a hash of bytes another row keeps is refused), nor
    /// bind bytes to a row its batch does not put, and it tells nothing of who else keeps the same bytes.
    fn stage_blob(&self, bytes: &[u8]) -> Result<BlobHash, Refusal>;
    /// Reads a stretch of the large bytes the row at `row` uses: refused unless the act's own narrowed view gives
    /// that row and the row uses those bytes, with one word for a row that is not there, a row the view hides
    /// and a row that does not use them. The row then counts among what the act was shown. A stretch that ends
    /// past the end is refused (keep the length in the row). There is no read by hash alone. An act that read
    /// large bytes keeps no answer, and neither does an act whose body was handed such an act's answer: a repeat
    /// of it is told done with its answer not at hand. As built, the whole of the bytes is read and opened in
    /// working memory for every stretch.
    /// It can NOT reach bytes of a row another pack keeps or the audience may not see: the row is judged by the
    /// view the core made for this act; the `view` handed in is not what decides.
    fn read_blob(
        &self,
        view: &dyn View,
        row: &RowKey,
        hash: &BlobHash,
        range: ByteRange,
    ) -> Result<Vec<u8>, Refusal>;
    };
}
pub(super) use methods;
