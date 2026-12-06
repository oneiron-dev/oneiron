// PORTED FROM crates/oneiron/src/origin/lfs/batch_client.rs @ fc850abbb26
//! Large files on git's wire: Git LFS's id of a body (its SHA-256, the id on the wire only), the check an upload
//! passes before anything is published (`crates/oneiron/src/origin/lfs/store.rs` lines 105-147), and the batch API
//! of a mirror: the request body, the answer read within its bound, and the plan of uploads, verifies and downloads
//! an answer gives. The requests themselves are the broker's; the plan says what to send and what is still missing.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

/// The hex width of an LFS id (SHA-256).
pub const LFS_OID_HEX_LEN: usize = 64;
/// The one transfer adapter asked for.
pub const LFS_BASIC_TRANSFER: &str = "basic";
/// The media type of the batch API.
pub const LFS_JSON_MEDIA_TYPE: &str = "application/vnd.git-lfs+json";
/// The bound of one batch answer read into memory.
pub const LFS_BATCH_ANSWER_MAX_BYTES: usize = 16 * 1024 * 1024;
/// Today's number of objects in one batch call (the Setting `git.lfs.batch_objects` defaults to it).
pub const LFS_BATCH_OBJECTS_DEFAULT: usize = 100;
/// Ceiling of objects in one batch call: it keeps a request bounded and is no policy.
pub const LFS_BATCH_OBJECTS_CEILING: usize = 10_000;

/// Why an LFS value was refused.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LfsWireRefusal(pub &'static str);

/// Git LFS's id of a body: its SHA-256.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct LfsOid(pub [u8; 32]);

impl LfsOid {
    /// Reads 64 hex characters, in either case.
    pub fn parse_hex(value: &str) -> Result<Self, LfsWireRefusal> {
        if value.len() != LFS_OID_HEX_LEN {
            return Err(LfsWireRefusal("lfs oid must be 64 hex characters"));
        }
        let mut out = [0u8; 32];
        for (slot, pair) in out.iter_mut().zip(value.as_bytes().chunks_exact(2)) {
            let (Some(high), Some(low)) = (hex_value(pair[0]), hex_value(pair[1])) else {
                return Err(LfsWireRefusal("lfs oid is not hex"));
            };
            *slot = high << 4 | low;
        }
        Ok(Self(out))
    }

    /// The id in lower-case hex.
    #[must_use]
    pub fn to_hex(self) -> String {
        self.0.iter().map(|byte| format!("{byte:02x}")).collect()
    }

    /// The SHA-256 of `bytes`.
    #[must_use]
    pub fn digest(bytes: &[u8]) -> Self {
        Self(Sha256::digest(bytes).into())
    }
}

fn hex_value(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}

/// The SHA-256 and length of a body taken in stretches: a body is streamed, never held whole
/// (`crates/oneiron/src/origin/lfs/upload.rs` lines 55-104).
#[derive(Debug, Clone, Default)]
pub struct LfsBodyDigest {
    hasher: Sha256,
    length: u64,
    expected_size: Option<u64>,
}

impl LfsBodyDigest {
    /// A digest that refuses a body as soon as it passes its declared size.
    #[must_use]
    pub fn expecting(expected_size: Option<u64>) -> Self {
        Self { expected_size, ..Self::default() }
    }

    /// Takes the next stretch of the body; past the declared size it is refused at once, before more is read.
    pub fn update(&mut self, stretch: &[u8]) -> Result<(), LfsWireRefusal> {
        self.length = self.length.checked_add(stretch.len() as u64).ok_or(LfsWireRefusal("lfs size overflow"))?;
        if self.expected_size.is_some_and(|limit| self.length > limit) {
            return Err(LfsWireRefusal("lfs size exceeds declaration"));
        }
        self.hasher.update(stretch);
        Ok(())
    }

    /// The body's id and length.
    #[must_use]
    pub fn finish(self) -> (LfsOid, u64) {
        (LfsOid(self.hasher.finalize().into()), self.length)
    }
}

/// The one check an upload passes before anything is written: the declared size first, then the SHA-256. One rule
/// for every way a body arrives. A refusal here answers `git.lfs_digest_differs`.
pub fn check_lfs_digest(
    expected_oid: LfsOid,
    expected_size: Option<u64>,
    actual_oid: LfsOid,
    actual_size: u64,
) -> Result<(), LfsWireRefusal> {
    if expected_size.is_some_and(|expected| expected != actual_size) {
        return Err(LfsWireRefusal("declared lfs size does not match the body length"));
    }
    if actual_oid != expected_oid {
        return Err(LfsWireRefusal("body sha256 does not match the declared lfs oid"));
    }
    Ok(())
}

/// The direction of a batch call.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LfsOperation {
    Upload,
    Download,
}

impl LfsOperation {
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Upload => "upload",
            Self::Download => "download",
        }
    }
}

#[derive(Serialize)]
struct BatchBody<'a> {
    operation: &'a str,
    transfers: [&'a str; 1],
    objects: Vec<ObjectRef>,
    hash_algo: &'a str,
}

#[derive(Serialize)]
struct ObjectRef {
    oid: String,
    size: u64,
}

/// One action of an answer: where to send, and the headers the request carries.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct LfsAction {
    pub href: String,
    #[serde(default)]
    pub header: BTreeMap<String, String>,
}

#[derive(Debug, Clone, Deserialize)]
struct BatchActions {
    #[serde(default)]
    upload: Option<LfsAction>,
    #[serde(default)]
    verify: Option<LfsAction>,
    #[serde(default)]
    download: Option<LfsAction>,
}

#[derive(Debug, Clone, Deserialize)]
struct BatchObject {
    oid: String,
    #[serde(default)]
    actions: Option<BatchActions>,
    #[serde(default)]
    error: Option<serde_json::Value>,
}

/// A batch answer as the mirror sent it.
#[derive(Debug, Clone, Deserialize)]
pub struct BatchAnswer {
    objects: Vec<BatchObject>,
}

/// The objects of one batch call each, in order; `per_batch` is the Setting `git.lfs.batch_objects`.
pub fn batches(
    objects: &[(LfsOid, u64)],
    per_batch: usize,
) -> Result<std::slice::Chunks<'_, (LfsOid, u64)>, LfsWireRefusal> {
    if per_batch == 0 || per_batch > LFS_BATCH_OBJECTS_CEILING {
        return Err(LfsWireRefusal("objects in one batch must be 1 to LFS_BATCH_OBJECTS_CEILING"));
    }
    Ok(objects.chunks(per_batch))
}

/// The body of a batch call for `objects` (the basic transfer, SHA-256 ids).
pub fn batch_request_body(operation: LfsOperation, objects: &[(LfsOid, u64)]) -> Result<Vec<u8>, LfsWireRefusal> {
    if objects.len() > LFS_BATCH_OBJECTS_CEILING {
        return Err(LfsWireRefusal("objects in one batch must be 1 to LFS_BATCH_OBJECTS_CEILING"));
    }
    let body = BatchBody {
        operation: operation.as_str(),
        transfers: [LFS_BASIC_TRANSFER],
        objects: objects.iter().map(|(oid, size)| ObjectRef { oid: oid.to_hex(), size: *size }).collect(),
        hash_algo: "sha256",
    };
    serde_json::to_vec(&body).map_err(|_| LfsWireRefusal("an LFS batch did not encode"))
}

/// The body of a verify call for one object.
pub fn verify_request_body(oid: LfsOid, size: u64) -> Result<Vec<u8>, LfsWireRefusal> {
    serde_json::to_vec(&ObjectRef { oid: oid.to_hex(), size }).map_err(|_| LfsWireRefusal("an LFS verify did not encode"))
}

/// Reads a batch answer within `LFS_BATCH_ANSWER_MAX_BYTES`. The caller has already refused an answer whose status
/// is not a success ("the LFS batch call was refused").
pub fn read_batch_answer(bytes: &[u8]) -> Result<BatchAnswer, LfsWireRefusal> {
    if bytes.len() > LFS_BATCH_ANSWER_MAX_BYTES {
        return Err(LfsWireRefusal("the LFS batch answer passed its bound"));
    }
    serde_json::from_slice(bytes).map_err(|_| LfsWireRefusal("the LFS batch answer did not decode"))
}

/// One object to send: its upload (none: only verify) and its verify (none: sent is held).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UploadStep {
    pub oid: LfsOid,
    pub size: u64,
    pub upload: Option<LfsAction>,
    pub verify: Option<LfsAction>,
}

/// What one upload batch's answer asks: the steps, in the answer's order, and the objects already known missing
/// there (refused by the mirror, or left out of its answer). A step whose send or verify fails is missing as well.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct UploadPlan {
    pub steps: Vec<UploadStep>,
    pub missing: BTreeSet<LfsOid>,
}

/// The plan of one upload batch: an id that does not read or was not asked is passed over; an object with an error
/// is missing; one with no action is held there already; one the answer leaves out is missing.
#[must_use]
pub fn plan_upload(asked: &[(LfsOid, u64)], answer: BatchAnswer) -> UploadPlan {
    let sizes: BTreeMap<LfsOid, u64> = asked.iter().copied().collect();
    let mut answered = BTreeSet::new();
    let mut plan = UploadPlan::default();
    for object in answer.objects {
        let Ok(oid) = LfsOid::parse_hex(&object.oid) else { continue };
        let Some(&size) = sizes.get(&oid) else { continue };
        answered.insert(oid);
        if object.error.is_some() {
            plan.missing.insert(oid);
            continue;
        }
        let Some(actions) = object.actions else { continue };
        plan.steps.push(UploadStep { oid, size, upload: actions.upload, verify: actions.verify });
    }
    plan.missing.extend(sizes.into_keys().filter(|oid| !answered.contains(oid)));
    plan
}

/// One object to fetch: the download action. Its body passes `check_lfs_digest` before it is kept.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DownloadStep {
    pub oid: LfsOid,
    pub size: u64,
    pub download: LfsAction,
}

/// The fetches of one download batch: an object that was asked, has no error and has a download action. Every
/// asked object that does not then arrive is missing.
#[must_use]
pub fn plan_download(asked: &[(LfsOid, u64)], answer: BatchAnswer) -> Vec<DownloadStep> {
    let sizes: BTreeMap<LfsOid, u64> = asked.iter().copied().collect();
    let mut steps = Vec::new();
    for object in answer.objects {
        let Ok(oid) = LfsOid::parse_hex(&object.oid) else { continue };
        let (Some(&size), None, Some(download)) =
            (sizes.get(&oid), &object.error, object.actions.and_then(|actions| actions.download))
        else {
            continue;
        };
        steps.push(DownloadStep { oid, size, download });
    }
    steps
}

#[cfg(test)]
mod tests {
    use super::*;

    fn oid(byte: u8) -> LfsOid {
        LfsOid([byte; 32])
    }

    #[test]
    fn an_oid_reads_either_case_and_writes_lower_case() {
        let upper = "AB".repeat(32);
        assert_eq!(LfsOid::parse_hex(&upper).unwrap(), oid(0xab));
        assert_eq!(oid(0xab).to_hex(), "ab".repeat(32));
        assert!(LfsOid::parse_hex(&"ab".repeat(31)).is_err());
        assert!(LfsOid::parse_hex(&"zz".repeat(32)).is_err());
    }

    #[test]
    fn a_body_that_differs_from_its_id_or_size_is_refused_size_first() {
        let body = b"large file body";
        let mut digest = LfsBodyDigest::expecting(Some(body.len() as u64));
        digest.update(&body[..5]).unwrap();
        digest.update(&body[5..]).unwrap();
        let (actual, length) = digest.finish();
        let mut short = LfsBodyDigest::expecting(Some(4));
        assert_eq!(short.update(&body[..5]), Err(LfsWireRefusal("lfs size exceeds declaration")));
        assert_eq!(actual, LfsOid::digest(body));
        assert_eq!(check_lfs_digest(actual, Some(length), actual, length), Ok(()));
        assert_eq!(check_lfs_digest(actual, None, actual, length), Ok(()));
        assert_eq!(
            check_lfs_digest(oid(1), Some(length + 1), actual, length),
            Err(LfsWireRefusal("declared lfs size does not match the body length"))
        );
        assert_eq!(
            check_lfs_digest(oid(1), Some(length), actual, length),
            Err(LfsWireRefusal("body sha256 does not match the declared lfs oid"))
        );
    }

    #[test]
    fn the_batch_body_has_the_basic_transfer_and_sha256() {
        let body = batch_request_body(LfsOperation::Upload, &[(oid(1), 7)]).unwrap();
        let value: serde_json::Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(value["operation"], "upload");
        assert_eq!(value["transfers"][0], "basic");
        assert_eq!(value["hash_algo"], "sha256");
        assert_eq!(value["objects"][0]["oid"], oid(1).to_hex());
        assert_eq!(value["objects"][0]["size"], 7);
    }

    #[test]
    fn an_answer_past_its_bound_is_refused() {
        let big = vec![b' '; LFS_BATCH_ANSWER_MAX_BYTES + 1];
        assert_eq!(read_batch_answer(&big).unwrap_err(), LfsWireRefusal("the LFS batch answer passed its bound"));
    }

    #[test]
    fn an_upload_plan_marks_errors_and_left_out_objects_missing() {
        let asked = [(oid(1), 1), (oid(2), 2), (oid(3), 3), (oid(4), 4)];
        let answer = format!(
            r#"{{"objects":[
              {{"oid":"{a}","actions":{{"upload":{{"href":"https://lfs.example/u","header":{{"x":"y"}}}},"verify":{{"href":"https://lfs.example/v"}}}}}},
              {{"oid":"{b}","error":{{"code":422}}}},
              {{"oid":"{c}"}},
              {{"oid":"{other}","actions":{{"upload":{{"href":"https://lfs.example/o"}}}}}},
              {{"oid":"not-hex"}}]}}"#,
            a = oid(1).to_hex(),
            b = oid(2).to_hex(),
            c = oid(3).to_hex(),
            other = oid(9).to_hex()
        );
        let plan = plan_upload(&asked, read_batch_answer(answer.as_bytes()).unwrap());
        assert_eq!(plan.steps.len(), 1);
        assert_eq!(plan.steps[0].oid, oid(1));
        assert_eq!(plan.steps[0].upload.as_ref().unwrap().header["x"], "y");
        assert!(plan.steps[0].verify.is_some());
        assert_eq!(plan.missing, [oid(2), oid(4)].into_iter().collect());
    }

    #[test]
    fn a_download_plan_takes_only_asked_objects_with_a_download_and_no_error() {
        let asked = [(oid(1), 1), (oid(2), 2)];
        let answer = format!(
            r#"{{"objects":[{{"oid":"{a}","actions":{{"download":{{"href":"https://lfs.example/d"}}}}}},{{"oid":"{b}","error":{{}},"actions":{{"download":{{"href":"https://lfs.example/e"}}}}}}]}}"#,
            a = oid(1).to_hex(),
            b = oid(2).to_hex()
        );
        let steps = plan_download(&asked, read_batch_answer(answer.as_bytes()).unwrap());
        assert_eq!(steps.len(), 1);
        assert_eq!(steps[0].download.href, "https://lfs.example/d");
    }

    #[test]
    fn batches_follow_the_setting_and_refuse_zero() {
        let objects: Vec<(LfsOid, u64)> = (0..250u8).map(|n| (oid(n), 1)).collect();
        let sizes: Vec<usize> = batches(&objects, LFS_BATCH_OBJECTS_DEFAULT).unwrap().map(<[_]>::len).collect();
        assert_eq!(sizes, vec![100, 100, 50]);
        assert!(batches(&objects, 0).is_err());
    }
}
