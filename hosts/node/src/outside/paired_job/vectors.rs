//! Mechanical projection of oneiron-os spec/phase2-draft/phase2-vectors.json in order:
//! postcard rows id<TAB>type<TAB>hex[<TAB>reason], then frame-find (body_hex, no BE32).
//! The synthetic signatures are codec fixtures only. Exercise actual Engine serde types;
//! refine postcard's collapsed errors from the field boundaries, not the expected reason.

use super::*;
use serde::de::DeserializeOwned;

fn rows() -> impl Iterator<Item = (&'static str, &'static str, Vec<u8>, Option<&'static str>)> {
    include_str!("phase2-vectors.tsv").lines().map(|line| {
        let mut fields = line.split('\t');
        let id = fields.next().unwrap();
        let schema = fields.next().unwrap();
        let raw = core_base::hex::decode_vec(fields.next().unwrap()).unwrap();
        let reason = fields.next();
        assert!(fields.next().is_none());
        (id, schema, raw, reason)
    })
}

type Check<T = ()> = Result<T, &'static str>;

fn strict<T: DeserializeOwned + Serialize>(raw: &[u8]) -> Check<T> {
    use postcard::Error::*;
    let (value, tail) = postcard::take_from_bytes::<T>(raw).map_err(|err| match err {
        DeserializeBadBool => "bad_bool",
        DeserializeBadOption => "bad_option",
        DeserializeBadUtf8 => "bad_utf8",
        DeserializeBadVarint => "varint_overflow",
        DeserializeUnexpectedEnd => "truncated",
        _ => "invalid_value",
    })?;
    if !tail.is_empty() {
        return Err("trailing_bytes");
    }
    if postcard::to_allocvec(&value).unwrap() != raw {
        return Err("nonminimal_varint");
    }
    Ok(value)
}

fn length(raw: &[u8], min_size: usize) -> Check {
    if let Ok((count, rest)) = postcard::take_from_bytes::<u64>(raw)
        && count > (rest.len() / min_size) as u64
    {
        return Err("length_overflow");
    }
    Ok(())
}

fn domain<T: DeserializeOwned + Serialize>(raw: &[u8], expected: &str) -> Check {
    let (seen, _) = strict::<(String, T)>(raw)?;
    if seen != expected {
        return Err("bad_domain");
    }
    Ok(())
}

fn check(schema: &str, raw: &[u8]) -> Check {
    match schema {
        "u64" => {
            strict::<u64>(raw)?;
        }
        "i64" => {
            strict::<i64>(raw)?;
        }
        "bool" => {
            strict::<bool>(raw)?;
        }
        "fixed_array_u8" => {
            strict::<[u8; 4]>(raw)?;
        }
        "string" => {
            length(raw, 1)?;
            strict::<String>(raw)?;
        }
        "bytes" => {
            length(raw, 1)?;
            strict::<Vec<u8>>(raw)?;
        }
        "vec_u64" => {
            length(raw, 1)?;
            strict::<Vec<u64>>(raw)?;
        }
        "option_string" => {
            if raw.first() == Some(&1) {
                length(&raw[1..], 1)?;
            }
            strict::<Option<String>>(raw)?;
        }
        "map_string_u64" => {
            length(raw, 2)?;
            // Wire-identical to a map. A BTreeMap would reorder and collapse duplicates.
            let pairs = strict::<Vec<(String, u64)>>(raw)?;
            let mut last = None;
            for (key, _) in pairs {
                let encoded = postcard::to_allocvec(&key).unwrap();
                if let Some(prev) = last {
                    if prev == encoded {
                        return Err("duplicate_key");
                    }
                    if prev > encoded {
                        return Err("unsorted_key");
                    }
                }
                last = Some(encoded);
            }
        }
        "Id" | "MachineId" | "ContentHash" | "Signature" => {
            length(raw, 1)?;
            let value = match schema {
                "Id" => strict::<Id>(raw).map(drop),
                "MachineId" => strict::<MachineId>(raw).map(drop),
                "ContentHash" => strict::<ContentHash>(raw).map(drop),
                _ => strict::<Signature>(raw).map(drop),
            };
            if value == Err("invalid_value") {
                let bytes = strict::<Vec<u8>>(raw)?;
                if matches!(schema, "Id" | "MachineId") && bytes.len() == 33 && bytes[0] != 1 {
                    return Err("bad_id_rule");
                }
                return Err("bad_bytes_length");
            }
            value?;
        }
        "Resource" => {
            let value = strict::<Resource>(raw);
            if value.is_err() && postcard::take_from_bytes::<u32>(raw).is_ok_and(|(tag, _)| tag > 2)
            {
                return Err("unknown_variant");
            }
            value?;
        }
        "Submit" => {
            strict::<Submit>(raw)?;
        }
        "SignedSubmit" => {
            if let Ok((_, rest)) = postcard::take_from_bytes::<Submit>(raw) {
                length(rest, 1)?;
            }
            strict::<SignedSubmit>(raw)?;
        }
        "Receipt" | "SignedReceipt" => {
            type Prefix = (Submit, u64, Id, (u64, u64), Option<String>, String, bool);
            if let Ok((_, rest)) = postcard::take_from_bytes::<Prefix>(raw) {
                length(rest, 33)?;
            }
            if schema == "Receipt" {
                strict::<Receipt>(raw)?;
            } else {
                strict::<SignedReceipt>(raw)?;
            }
        }
        "SubmitSignedBytes" => domain::<Submit>(raw, SUBMIT_DOMAIN)?,
        "ReceiptSignedBytes" => domain::<Receipt>(raw, RECEIPT_DOMAIN)?,
        other => panic!("unknown postcard type {other}"),
    }
    Ok(())
}

#[test]
fn phase2_postcard_golden_vectors() {
    let (mut accepted, mut rejected) = (0, 0);
    for (id, schema, raw, reason) in rows().filter(|r| r.1 != "v2_request") {
        assert_eq!(check(schema, &raw).err(), reason, "{id}");
        if reason.is_some() {
            rejected += 1;
        } else {
            accepted += 1;
        }
    }
    assert_eq!((accepted, rejected), (46, 33));
}

#[test]
fn accept_prefix_truncations_and_trailing_byte_reject() {
    for (id, schema, mut raw, _) in rows().filter(|r| r.1 != "v2_request" && r.3.is_none()) {
        for end in 0..raw.len() {
            assert!(check(schema, &raw[..end]).is_err(), "{id} prefix {end}");
        }
        raw.push(0);
        assert_eq!(check(schema, &raw), Err("trailing_bytes"), "{id}");
    }
}

#[test]
fn frame_find_payload_decodes_and_reserializes() {
    let (_, _, raw, _) = rows().find(|r| r.0 == "frame-find").unwrap();
    let req = v2::Request::decode(&raw).unwrap();
    assert!(matches!(req.body, v2::Body::Find { .. }));
    assert_eq!(postcard::to_allocvec(&req).unwrap(), raw);
}

// Extra codec-only fixtures from the independent Python sample values in
// tests/test_phase2_postcard.py. Not part of the 79 rows; never authenticate them.
#[test]
fn python_v2_submit_ready_and_closed() {
    for row in include_str!("v2-synthetic.tsv").lines() {
        let (name, hex) = row.split_once('\t').unwrap();
        let raw = core_base::hex::decode_vec(hex).unwrap();
        let encoded = if name == "Submit" {
            let req = v2::Request::decode(&raw).unwrap();
            let v2::Body::Submit(job, lease) = &req.body else {
                panic!("not Submit")
            };
            assert_eq!(job.signed_submit.submit.resource, Resource::Cpu);
            assert_eq!(job.plan.intent.maximum_secs, 60);
            assert_eq!(lease.core.fence, 3);
            postcard::to_allocvec(&req).unwrap()
        } else {
            let reply = v2::Response::decode(&raw).unwrap();
            match (&reply.result, name) {
                (
                    v2::Outcome::Ready {
                        operation_nonce, ..
                    },
                    "Ready",
                ) => assert_eq!(operation_nonce, &[0xb2; 32]),
                (v2::Outcome::Closed(e), "Closed") => {
                    assert_eq!(e.event.signed_receipt.receipt.outputs.len(), 1)
                }
                _ => panic!("unexpected response for {name}"),
            }
            postcard::to_allocvec(&reply).unwrap()
        };
        assert_eq!(encoded, raw, "{name}");
    }
}
