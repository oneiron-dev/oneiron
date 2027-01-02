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
    /// Opens an upload of large bytes that come over several acts, for a file too long for one call, and gives the
    /// id the later calls name. The upload belongs to this pack, this act's caller, whom the act is for and its
    /// place: an act that differs in any of them is told what is told of an id that was never given out. It ends with
    /// [`CoreCalls::finish_blob_upload`] or [`CoreCalls::cancel_blob_upload`], when no act goes on with it for 30
    /// minutes, and when the Gate closes. An act that refuses does not take back what it appended. At most 32 are
    /// open for one caller, and 128 in all. A read verb is refused all upload calls.
    fn begin_blob_upload(&self) -> Result<core_base::fingerprint::Id, Refusal> {
        Err(calls_blobs::no_blob_uploads())
    }
    /// Appends the next piece, of any length, and gives the offset after it. `offset` is where the piece begins; when
    /// the upload stands elsewhere the piece is refused, the refusal says where, and nothing changes. The two bounds
    /// of [`CoreCalls::stage_blob`] hold for the whole uploaded file and for the sum of the act's. An empty piece keeps the upload
    /// open. A write the disk cannot take ends the upload.
    fn append_blob_upload(
        &self,
        upload_id: core_base::fingerprint::Id,
        offset: u64,
        bytes: &[u8],
    ) -> Result<u64, Refusal> {
        let _ = (upload_id, offset, bytes);
        Err(calls_blobs::no_blob_uploads())
    }
    /// Records or checks the upload's declared total length across acts and returns the total
    /// length in force for this upload (`None` if no call has declared one yet). Once set, a
    /// conflicting length or a length shorter than already-appended bytes is refused, and
    /// [`CoreCalls::finish_blob_upload`] enforces that the final byte count equals this total.
    fn expect_blob_upload_bytes(
        &self,
        upload_id: core_base::fingerprint::Id,
        expected_bytes: Option<u64>,
    ) -> Result<Option<u64>, Refusal> {
        let _ = (upload_id, expected_bytes);
        Err(calls_blobs::no_blob_uploads())
    }
    /// Ends the upload. From here its bytes are as if this act had staged them whole with
    /// [`CoreCalls::stage_blob`]: a row of the act's batch binds them, or they are gone when the act ends. So check
    /// all else the act could refuse for before this call.
    fn finish_blob_upload(
        &self,
        upload_id: core_base::fingerprint::Id,
    ) -> Result<core_rows::store::BlobUploadFinished, Refusal> {
        let _ = upload_id;
        Err(calls_blobs::no_blob_uploads())
    }
    /// Ends the upload and drops its bytes.
    fn cancel_blob_upload(
        &self,
        upload_id: core_base::fingerprint::Id,
    ) -> Result<bool, Refusal> {
        let _ = upload_id;
        Err(calls_blobs::no_blob_uploads())
    }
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

/// The answer of a `CoreCalls` that keeps no uploads.
pub(super) fn no_blob_uploads() -> core_base::register::Refusal {
    core_base::register::Refusal::new(
        core_rows::store::words::STAGING_NOT_WRITTEN,
        "this door takes no upload of large bytes over several acts",
    )
}
