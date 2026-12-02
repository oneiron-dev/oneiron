// PORTED FROM crates/oneiron-organ-host/src/seal/binding.rs @ fc850abbb26
//! The seal's binding, the compiled part's one sharp rule (SEAL-I2). Ported from the old organ host's binding
//! (`crates/oneiron-organ-host/src/seal/binding.rs`): the key signs only the signed attributes of a signature place
//! (a revision) written after the frozen bytes, whose messageDigest this part computed itself over that place's
//! ByteRange, once for each place; an ask that names another operation, place or range, a place already signed, or
//! attributes that are not exactly the three a seal signs is refused before Secret is asked. A sealed output is
//! admitted only when it begins with one of those places, byte for byte outside its hole, and the hole holds the CMS
//! of a signature issued for it in this call. Byte and DER checks only: no PDF is parsed here.
// CHOICE[SEAL-2]: the check of SEAL-I2 is in the compiled part, never in the organ.
use crate::words;
use cms::cert::CertificateChoices;
use cms::content_info::{CmsVersion, ContentInfo};
use cms::signed_data::{SignedData, SignerIdentifier};
use const_oid::ObjectIdentifier;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Refusal;
use der::asn1::Any;
use der::{Decode, Encode, Reader, SliceReader};
use sha2::{Digest, Sha256};
use std::collections::BTreeSet;
use x509_cert::spki::AlgorithmIdentifierOwned;

const ID_DATA: ObjectIdentifier = ObjectIdentifier::new_unwrap("1.2.840.113549.1.7.1");
const ID_SIGNED_DATA: ObjectIdentifier = ObjectIdentifier::new_unwrap("1.2.840.113549.1.7.2");
const ID_SHA256: ObjectIdentifier = ObjectIdentifier::new_unwrap("2.16.840.1.101.3.4.2.1");
const ID_CONTENT_TYPE: ObjectIdentifier = ObjectIdentifier::new_unwrap("1.2.840.113549.1.9.3");
const ID_MESSAGE_DIGEST: ObjectIdentifier = ObjectIdentifier::new_unwrap("1.2.840.113549.1.9.4");
const ID_SIGNING_CERT_V2: ObjectIdentifier = ObjectIdentifier::new_unwrap("1.2.840.113549.1.9.16.2.47");
const ID_ECDSA_SHA256: ObjectIdentifier = ObjectIdentifier::new_unwrap("1.2.840.10045.4.3.2");
const ID_SHA256_WITH_RSA: ObjectIdentifier = ObjectIdentifier::new_unwrap("1.2.840.113549.1.1.11");
const ID_EC_PUBLIC_KEY: ObjectIdentifier = ObjectIdentifier::new_unwrap("1.2.840.10045.2.1");
const ID_P256: ObjectIdentifier = ObjectIdentifier::new_unwrap("1.2.840.10045.3.1.7");
const ID_RSA: ObjectIdentifier = ObjectIdentifier::new_unwrap("1.2.840.113549.1.1.1");

/// The most bytes a PDF the seal reads or writes spans: an object's offset is a 32-bit xref entry. A format bound.
pub const PDF_FORMAT_BYTES: u64 = u32::MAX as u64;

/// One signature place written after the frozen bytes: what is appended, and its ByteRange
/// `[0, open, close, rest]` in the whole revision (the frozen bytes, then `suffix`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Revision {
    pub suffix: Vec<u8>,
    pub byte_range: [u64; 4],
}

/// The organ's ask for one signature: no digest; the place, its range, and the `[0] IMPLICIT` signed attributes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SignAsk {
    pub operation: Id,
    pub revision: u32,
    pub byte_range: [u64; 4],
    pub signed_attributes_der: Vec<u8>,
}

/// The key's algorithm, as its certificate names it (the two the old seal key took).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Algorithm {
    EcdsaP256Sha256,
    RsaPkcs1v15Sha256,
}

/// The identity that signs this call: its certificate and chain (DER), and what a SignerInfo names of it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Signer {
    pub certificate: Vec<u8>,
    pub chain: Vec<Vec<u8>>,
    issuer: Vec<u8>,
    serial: Vec<u8>,
    algorithm: Algorithm,
}

impl Signer {
    /// Reads the certificate's issuer, serial and key algorithm. A certificate that is not DER, or whose key is
    /// neither P-256 nor RSA, signs nothing.
    pub fn of(certificate: &[u8], chain: &[Vec<u8>]) -> Result<Signer, Refusal> {
        let unreadable = || refused("the identity's certificate is not DER");
        let cert = x509_cert::Certificate::from_der(certificate).map_err(|_| unreadable())?;
        let tbs = &cert.tbs_certificate;
        let key = &tbs.subject_public_key_info.algorithm;
        let algorithm = match key.oid {
            ID_EC_PUBLIC_KEY if key.parameters.as_ref().and_then(|curve| curve.decode_as::<ObjectIdentifier>().ok()) == Some(ID_P256) => Algorithm::EcdsaP256Sha256,
            ID_RSA => Algorithm::RsaPkcs1v15Sha256,
            _ => return Err(refused("the identity's key is neither P-256 nor RSA")),
        };
        Ok(Signer { certificate: certificate.to_vec(), chain: chain.to_vec(), issuer: tbs.issuer.to_der().map_err(|_| unreadable())?, serial: tbs.serial_number.to_der().map_err(|_| unreadable())?, algorithm })
    }
}

/// A signature the key issued in this call, and what it signed.
struct Issued {
    revision: usize,
    /// The signed attributes, under the universal `SET OF` tag.
    attributes: Vec<u8>,
    signature: Vec<u8>,
}

/// One seal call's binding: the frozen bytes, the places written after them, the signer, what the key issued.
pub struct Binding<'a> {
    operation: Id,
    frozen: &'a [u8],
    revisions: &'a [Revision],
    signer: Signer,
    /// The places the key was asked for, marked before it runs: a key may sign and still fail.
    asked: Vec<usize>,
    issued: Vec<Issued>,
}

/// The place a sealed output was admitted on: its ByteRange and the end of the bytes this part wrote, never the
/// organ's word.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Admitted {
    pub byte_range: [u64; 4],
    pub byte_end: u64,
}

fn refused(why: &str) -> Refusal {
    Refusal::new(words::INPUT_REFUSED, why.to_string())
}

/// The hole of `revision`: the offsets of its `<` and one past its `>` in the whole revision. `None` unless the
/// ByteRange starts at 0, leaves out exactly the hole and runs to the revision's end, the hole lies after the frozen
/// bytes, holds an even, non-zero count of hex digits between its delimiters, and is all ASCII zeros.
pub fn hole(frozen_len: usize, revision: &Revision) -> Option<(usize, usize)> {
    let len = frozen_len.checked_add(revision.suffix.len())?;
    let [start, open, close, rest] = revision.byte_range.map(|at| usize::try_from(at).ok());
    let (open, close, rest) = (open?, close?, rest?);
    let digits = close.checked_sub(open)?.checked_sub(2)?;
    if start != Some(0) || open < frozen_len || digits == 0 || !digits.is_multiple_of(2) || close.checked_add(rest)? != len {
        return None;
    }
    let hole = &revision.suffix[open - frozen_len..close - frozen_len];
    let zeros = &hole[1..hole.len() - 1];
    (hole[0] == b'<' && hole[hole.len() - 1] == b'>' && zeros.iter().all(|byte| *byte == b'0')).then_some((open, close))
}

/// A DER TLV with a one-byte tag.
fn tlv(tag: u8, content: &[u8]) -> Vec<u8> {
    let mut out = vec![tag];
    let len = content.len();
    if len < 0x80 {
        out.push(len as u8);
    } else {
        let bytes = len.to_be_bytes();
        let significant = &bytes[bytes.iter().take_while(|byte| **byte == 0).count()..];
        out.push(0x80 | significant.len() as u8);
        out.extend_from_slice(significant);
    }
    out.extend_from_slice(content);
    out
}

/// The three signed attributes a seal signs, as the seal's own assembler writes them, sorted, under `SET OF`:
/// content type id-data, the place's messageDigest, and signingCertificateV2 for the signer's certificate.
pub fn expected_attributes(content: &[u8; 32], signer: &Signer) -> Vec<u8> {
    let attribute = |oid: ObjectIdentifier, value: &[u8]| tlv(0x30, &[tlv(0x06, oid.as_bytes()), tlv(0x31, value)].concat());
    let cert_hash = tlv(0x04, &Sha256::digest(&signer.certificate));
    // IssuerSerial: GeneralNames with one directoryName, then the serial.
    let issuer_serial = tlv(0x30, &[tlv(0x30, &tlv(0xA4, &signer.issuer)), signer.serial.clone()].concat());
    // SigningCertificateV2 { certs: [ESSCertIDv2 { certHash, issuerSerial }] }
    let signing_certificate = tlv(0x30, &tlv(0x30, &tlv(0x30, &[cert_hash, issuer_serial].concat())));
    let mut attributes = [attribute(ID_CONTENT_TYPE, &tlv(0x06, ID_DATA.as_bytes())), attribute(ID_MESSAGE_DIGEST, &tlv(0x04, content)), attribute(ID_SIGNING_CERT_V2, &signing_certificate)];
    attributes.sort();
    tlv(0x31, &attributes.concat())
}

/// The organ's `[0] IMPLICIT` signed attributes, accepted only when, under the `SET OF` tag, they are byte for byte
/// the three a seal signs over `content` for `signer`: equal bytes are canonical DER with this messageDigest, so the
/// old file's separate readings (not DER, not canonical, another digest) all end here, each as a refusal.
fn signed_attributes(wire: &[u8], content: &[u8; 32], signer: &Signer) -> Result<Vec<u8>, Refusal> {
    if wire.first() != Some(&0xA0) {
        return Err(refused("the signed attributes are not [0] IMPLICIT"));
    }
    let mut set = wire.to_vec();
    set[0] = 0x31;
    if set != expected_attributes(content, signer) {
        return Err(refused("the signed attributes are not the three a seal signs over this place"));
    }
    Ok(set)
}

/// Whether `id` names `oid` with no parameters, or NULL ones where `null_allowed`; any other value is refused.
fn is_algorithm(id: &AlgorithmIdentifierOwned, oid: ObjectIdentifier, null_allowed: bool) -> bool {
    id.oid == oid
        && match &id.parameters {
            None => true,
            Some(parameters) => null_allowed && *parameters == Any::null(),
        }
}

fn unhex(hex: &[u8]) -> Option<Vec<u8>> {
    core_pack_api::base::hex::decode_vec_any_case(std::str::from_utf8(hex).ok()?)
}

/// Whether a hole's hex holds one canonical CMS ContentInfo, then zero padding, in the one shape the assembler
/// emits: SignedData v1, detached id-data under SHA-256, exactly the signer's certificate and chain (each once), no
/// revocation set, one SignerInfo v1 naming the signer's issuer and serial, the issued signature over the issued
/// attributes, each algorithm with its parameters (RFC 5754). The signature is read where CMS puts it.
fn holds_issued(hex: &[u8], issued: &Issued, signer: &Signer) -> bool {
    let Some(der) = unhex(hex) else { return false };
    let Ok(mut reader) = SliceReader::new(&der) else { return false };
    let Ok(info) = ContentInfo::decode(&mut reader) else { return false };
    let Ok(used) = usize::try_from(reader.position()) else { return false };
    if der[used..].iter().any(|byte| *byte != 0) || info.to_der().ok().as_deref() != Some(&der[..used]) || info.content_type != ID_SIGNED_DATA {
        return false;
    }
    let Ok(signed) = info.content.decode_as::<SignedData>() else { return false };
    let [signer_info] = signed.signer_infos.0.as_slice() else { return false };
    // RFC 5754 section 3: ECDSA takes no parameters; RSA PKCS#1 v1.5 absent or NULL.
    let (algorithm, null_parameters) = match signer.algorithm {
        Algorithm::EcdsaP256Sha256 => (ID_ECDSA_SHA256, false),
        Algorithm::RsaPkcs1v15Sha256 => (ID_SHA256_WITH_RSA, true),
    };
    let same_signer = match &signer_info.sid {
        SignerIdentifier::IssuerAndSerialNumber(id) => id.issuer.to_der().ok().as_deref() == Some(signer.issuer.as_slice()) && id.serial_number.to_der().ok().as_deref() == Some(signer.serial.as_slice()),
        SignerIdentifier::SubjectKeyIdentifier(_) => false,
    };
    // The set is exactly the signer's certificate and chain, each once: a missing one breaks the path, an added
    // one can poison it.
    let carries_identity = signed.certificates.as_ref().is_some_and(|set| {
        let held: Option<Vec<Vec<u8>>> = set.0.iter().map(|choice| match choice {
            CertificateChoices::Certificate(cert) => cert.to_der().ok(),
            CertificateChoices::Other(_) => None,
        }).collect();
        let expected: BTreeSet<&[u8]> = std::iter::once(&signer.certificate).chain(&signer.chain).map(Vec::as_slice).collect();
        held.is_some_and(|held| {
            let distinct: BTreeSet<&[u8]> = held.iter().map(Vec::as_slice).collect();
            distinct.len() == held.len() && distinct == expected
        })
    });
    matches!((signed.to_der(), info.content.to_der()), (Ok(ours), Ok(theirs)) if ours == theirs)
        && signed.version == CmsVersion::V1
        && signer_info.version == CmsVersion::V1
        && signed.crls.is_none()
        && signed.encap_content_info.econtent_type == ID_DATA
        && signed.encap_content_info.econtent.is_none()
        && signed.digest_algorithms.len() == 1
        && signed.digest_algorithms.iter().all(|alg| is_algorithm(alg, ID_SHA256, true))
        && is_algorithm(&signer_info.digest_alg, ID_SHA256, true)
        && is_algorithm(&signer_info.signature_algorithm, algorithm, null_parameters)
        && same_signer
        && carries_identity
        && signer_info.signed_attrs.as_ref().and_then(|attributes| attributes.to_der().ok()).as_deref() == Some(issued.attributes.as_slice())
        && signer_info.signature.as_bytes() == issued.signature.as_slice()
}

impl<'a> Binding<'a> {
    /// Checks the places before any organ sees them: one or more (one per rung of the reserved size's ladder, or
    /// one larger place written when they held too little; old FIX 6270), each a hole of ASCII zeros after the
    /// frozen bytes that its ByteRange leaves out, and nothing else.
    pub fn new(operation: Id, frozen: &'a [u8], revisions: &'a [Revision], signer: Signer) -> Result<Binding<'a>, Refusal> {
        if revisions.is_empty() || revisions.iter().any(|revision| hole(frozen.len(), revision).is_none()) {
            return Err(refused("a signature place is not a hole of zeros after the frozen bytes"));
        }
        Ok(Binding { operation, frozen, revisions, signer, asked: Vec::new(), issued: Vec::new() })
    }

    /// One signature over the signed attributes of one place, once each. The hash of the place is computed here;
    /// the attributes must be exactly the three a seal signs with that messageDigest and the signer's certificate;
    /// `sign` (Secret, need G5) is handed SHA-256 of their `SET OF` encoding and nothing the organ sent. Refused
    /// before `sign` is called when the ask is for another operation, names no place of this call or another range,
    /// names a place already signed, or carries other attributes. The operation is a fixed-length id, so the old
    /// bounded alias (FIX 6271) has nothing to bound.
    pub fn sign_ask(&mut self, ask: &SignAsk, sign: impl FnOnce(&[u8; 32]) -> Result<Vec<u8>, Refusal>) -> Result<Vec<u8>, Refusal> {
        if ask.operation != self.operation {
            return Err(refused("the operation is not this call's"));
        }
        let index = usize::try_from(ask.revision).unwrap_or(usize::MAX);
        let revision = self.revisions.get(index).ok_or_else(|| refused("no such signature place"))?;
        let (open, close) = hole(self.frozen.len(), revision).ok_or_else(|| refused("no such signature place"))?;
        if ask.byte_range != revision.byte_range {
            return Err(refused("not the place's ByteRange"));
        }
        if self.asked.contains(&index) {
            return Err(refused("the key was asked for this place already"));
        }
        let base = self.frozen.len();
        let content: [u8; 32] = Sha256::new().chain_update(self.frozen).chain_update(&revision.suffix[..open - base]).chain_update(&revision.suffix[close - base..]).finalize().into();
        let attributes = signed_attributes(&ask.signed_attributes_der, &content, &self.signer)?;
        let prehash: [u8; 32] = Sha256::digest(&attributes).into();
        // On record before the key runs (old binding.rs): a key may sign and still fail, and the place is not
        // signed a second time.
        self.asked.push(index);
        let signature = sign(&prehash)?;
        self.issued.push(Issued { revision: index, attributes, signature: signature.clone() });
        Ok(signature)
    }

    /// Admits a sealed output only when it begins with one of this call's places, unchanged but for the inside of
    /// its hole, and that hole holds the CMS of the signature issued for it. Later revisions (validation data, a
    /// document time stamp) may follow only when `suffix` allows them; past the PDF format bound an output is not
    /// one this side could read.
    pub fn admit(&self, output: &[u8], suffix: bool) -> Result<Admitted, Refusal> {
        let unbound = || refused("the sealed output is not bound to a signature of this call");
        if output.len() as u64 > PDF_FORMAT_BYTES {
            return Err(unbound());
        }
        let carried = self.issued.iter().find(|issued| self.carries(output, issued, suffix)).ok_or_else(unbound)?;
        let revision = &self.revisions[carried.revision];
        Ok(Admitted { byte_range: revision.byte_range, byte_end: (self.frozen.len() + revision.suffix.len()) as u64 })
    }

    fn carries(&self, output: &[u8], issued: &Issued, suffix: bool) -> bool {
        let base = self.frozen.len();
        let Some(((open, close), revision)) = self.revisions.get(issued.revision).and_then(|revision| Some((hole(base, revision)?, revision))) else { return false };
        let end = base + revision.suffix.len();
        if output.len() < end || (!suffix && output.len() != end) {
            return false;
        }
        output[..base] == self.frozen[..] && output[base..=open] == revision.suffix[..=open - base] && output[close - 1..end] == revision.suffix[close - 1 - base..] && holds_issued(&output[open + 1..close - 1], issued, &self.signer)
    }
}
