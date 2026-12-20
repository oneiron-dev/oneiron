//! A frozen return belongs to one accepted intent and one consumer answer id.
//! It is not a source of work: only a verified Finished lookup can cause a send.
use super::{Binding, Id, Outcome, Profile, projection};
use core_base::Purpose;
use core_rows::conversation::{ConversationId, MessageId, TurnId, message_key, turn_key};
use serde::{Deserialize, Serialize};
use serde_json::json;

const CARRY: &str = "talk.turn.carry_answer";

#[derive(Serialize, Deserialize, PartialEq, Eq)]
pub(super) struct Frame {
    pub answer: Id,
    pub home: Id,
    call: String,
    args: CarryArgs,
}

#[derive(Serialize, Deserialize, PartialEq, Eq)]
struct CarryArgs {
    room: Id,
    ask: Id,
    text: String,
}

#[derive(Serialize, Deserialize, PartialEq, Eq)]
enum End {
    Complete,
    Incomplete,
}

#[derive(Serialize, Deserialize)]
struct Posted {
    turn: Id,
    messages: Vec<Id>,
    session: Id,
    head: Option<Id>,
    head_moved: bool,
    end: End,
}

#[derive(Serialize, Deserialize)]
pub(super) struct Carry {
    pub frame: Frame,
    evidence: Evidence,
}

#[derive(Serialize, Deserialize)]
enum Evidence {
    Unknown,
    Posted { receipt: Id, post: Posted },
    Applied { receipt: Id, turn: Id },
}

impl Frame {
    pub fn new(home: Id, o: &Outcome) -> Self {
        let b = &o.accepted.binding;
        let k = &b.key;
        let call = format!(
            "carry-answer/{}/{}/{}/{}",
            k.vault.to_hex(),
            k.room.to_hex(),
            k.item.to_hex(),
            o.answer.to_hex()
        );
        let text = format!(
            "from {} for {} {} [{:?}] {}\n{}",
            b.handler.to_hex(),
            k.kind,
            k.item.to_hex(),
            o.status,
            o.answer.to_hex(),
            o.text
        );
        Self {
            home,
            call,
            answer: o.answer,
            args: CarryArgs {
                room: k.room,
                ask: k.item,
                text,
            },
        }
    }

    fn post(&self, p: &Profile) -> Option<Evidence> {
        let reply = p
            .call(&p.carrier_key, CARRY, json!(self.args), &self.call)
            .ok()?;
        let r = projection::receipt(p, &p.carrier, CARRY, &self.call, &reply)?;
        let result = &reply["result"];
        let post: Posted = serde_json::from_value(result["output"].clone()).ok()?;
        let raw = postcard::to_allocvec(&post).ok()?;
        let conversation = ConversationId(Id::of(
            Purpose::new("talk.conversation"),
            &[&self.args.room.to_stored()],
        ));
        let turn = TurnId(post.turn);
        if r.machine != self.home
            || r.id.id() == post.turn
            || post.end != End::Complete
            || result["output_raw"] != core_base::hex::encode(&raw)
            || post.messages.is_empty()
            || !r.changed.contains(&turn_key(conversation, turn))
            || !post.messages.iter().all(|&m| {
                r.changed
                    .contains(&message_key(conversation, turn, MessageId(m)))
            })
        {
            return None;
        }
        Some(Evidence::Posted {
            receipt: r.id.id(),
            post,
        })
    }

    fn kept(&self, p: &Profile, b: &Binding, post: &Posted) -> Option<()> {
        let result = projection::read(
            p,
            &p.lead_key,
            &p.lead,
            "talk.read.turn",
            json!({"room":self.args.room,"turn":post.turn}),
        )?;
        let t = &result["output"]["turn"];
        let row = &t["row"];
        let messages = t["messages"].as_array()?;
        if result["receipt"]["machine"] != json!(self.home)
            || t["turn"] != json!(post.turn)
            || t["end"] != "Complete"
            || row["session"] != json!(post.session)
            || row["room"] != p.room
            || row["author"] != p.carrier
            || row["mark"] != "Carried"
            || row["addressed_to"] != json!([p.lead])
            || row["answers"] != json!(b.messages.last())
            || messages.len() != post.messages.len()
        {
            return None;
        }
        let mut body = String::new();
        for (m, id) in messages.iter().zip(&post.messages) {
            if m["message"] != json!(id) || m["row"]["turn"] != json!(post.turn) {
                return None;
            }
            body.push_str(m["text"].as_str()?);
        }
        let subject = if b.key.kind == "ask" {
            "ask"
        } else {
            "request"
        };
        let summary: String = self
            .args
            .text
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
            .chars()
            .take(120)
            .collect();
        let expected = format!(
            "answer to {subject} {} ({}, carried, not signed by the Owner): {summary}\n\n{}",
            b.key.item.to_hex(),
            b.key.kind,
            self.args.text
        );
        (body == expected).then_some(())
    }
}

impl Carry {
    pub fn frozen(frame: Frame) -> Self {
        Self {
            frame,
            evidence: Evidence::Unknown,
        }
    }
    pub fn applied(&self) -> bool {
        matches!(self.evidence, Evidence::Applied { .. })
    }
    pub fn send(&mut self, p: &Profile, b: &Binding, stop: &str, allow_closed: bool) -> bool {
        if matches!(self.evidence, Evidence::Unknown)
            && projection::returning(p, b, self.frame.home, stop, allow_closed).is_some()
            && let Some(evidence) = self.frame.post(p)
        {
            self.evidence = evidence;
            return true;
        }
        false
    }
    pub fn confirm(&mut self, p: &Profile, b: &Binding) -> bool {
        if let Evidence::Posted { receipt, post } = &self.evidence
            && self.frame.kept(p, b, post).is_some()
        {
            self.evidence = Evidence::Applied {
                receipt: *receipt,
                turn: post.turn,
            };
            return true;
        }
        false
    }
}
