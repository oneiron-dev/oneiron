//! One-shot output adapter. Only the hash crosses the Gate (including held calls,
//! receipts and replay). A replay cannot reveal the previous clear text.
use super::{CallAnswer, Name};
use core_gate::core_body::part_b::oauth::{CODE, Issued, Selection};
use zeroize::Zeroizing;

pub(super) struct Consent {
    clear: Zeroizing<String>,
    digest: String,
}

impl Consent {
    pub(super) fn prepare(verb: &Name, input: &mut Vec<u8>) -> Option<Self> {
        if *verb != CODE {
            return None;
        }
        let mut frame: core_pack_api::ActInput = postcard::from_bytes(input).ok()?;
        let selection: Selection = postcard::from_bytes(&frame.args).ok()?;
        let clear = Zeroizing::new(host_door_client::fresh_name());
        let hash = ring::digest::digest(&ring::digest::SHA256, clear.as_bytes());
        let digest = core_base::hex::encode(hash.as_ref());
        frame.args = postcard::to_allocvec(&(selection, &digest)).ok()?;
        *input = frame.encode();
        Some(Self { clear, digest })
    }

    pub(super) fn deliver(self, mut answer: CallAnswer) -> CallAnswer {
        if let CallAnswer::Done { output, .. } = &mut answer {
            let Ok(mut issued) = postcard::from_bytes::<Issued>(output) else {
                return answer;
            };
            if issued.code != self.digest {
                return CallAnswer::Refused {
                    refusal: core_base::register::Refusal::new(
                        core_gate::core_body::part_b::words::ROW_MISSING,
                        "consent code already delivered; request a new code",
                    ),
                    receipt: None,
                };
            }
            issued.code = self.clear.to_string();
            *output = postcard::to_allocvec(&issued).expect("consent result encodes");
        }
        answer
    }
}
