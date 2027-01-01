//! Both `companion` and `make`/`host init --companion` run the caller's own acts.
//! On refusal or hold, the JSON line reports partial progress. Repeating the command
//! resumes from the vault's receipts without issuing a second key or taking over a binding.

#[cfg(test)]
#[path = "door_batch.rs"]
mod door_batch;

use core_gate::company_frame::CompanyFrameRequest;
use core_gate::core_body::part_a::project::{
    DRAFT_REVISION, Nothing, READ_ROOT_LEAD, REVISE, Revised,
};
use core_gate::core_body::part_b::checkin::{self, OwnHeldActSeen, WithdrawArgs, WithdrawReason};
use core_gate::core_body::part_b::people::{self, BindCompanionArgs, WhoIsIn};
use core_gate::core_body::part_b::vault::{RECEIPTS, ReceiptsAsk, ReceiptsPage};
use core_gate::types::{CallAnswer, CallId, ReceiptEnd};
use core_gate::words::CALL_ID_REUSED;
use core_pack_api::ActInput;
use core_pack_api::base::hex;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::people::{InvitationArgs, InviteArgs, Invited, PersonId, PersonKind};
use core_pack_api::rows::scope::{Moment, Place};
use core_pack_api::rows::store::RowKey;
use core_people::words::{INVITATION_CLOSED, INVITATION_RAN_OUT, INVITATION_UNKNOWN};
use core_project::moves::root_id;
use core_project::{ProjectId, Revision, SignedRevision, normalized};
use core_secret::{KeyHandle, Keystore};
use host_node::Host;
use host_node::door::{self, OwnKey};
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use std::collections::BTreeSet;
use std::fmt;
use std::path::Path;
use std::process::ExitCode;
use std::sync::OnceLock;

const USAGE: &str = "companion.usage: oneiron --as <folder> companion \
                     (--name <name> | --agent <person-id>) [--behind <person-id>]";
const MAKING_USAGE: &str = "companion.usage: `make` and `host init` take one `--companion <name>`, \
                            and `make --joining` takes none";
const NO_VAULT_MADE: &str = "companion.usage: this call made no vault, so it named no companion. \
                             `oneiron --as <folder> companion` names one in a vault that stands";

const FLAG: &str = "--companion";
const BEHIND: &str = "--behind";
const WAITS_MS: u64 = 30 * 86_400_000;

pub fn command(args: &[String]) -> Option<ExitCode> {
    let words: Vec<&str> = args.iter().map(String::as_str).collect();
    let ["--as", folder, "companion", rest @ ..] = words.as_slice() else {
        return None;
    };
    let Some((wanted, behind)) = Wanted::read(rest) else {
        eprintln!("{USAGE}");
        return Some(ExitCode::from(2));
    };
    let named = name_companion(Caller::at_the_door(Path::new(folder)), &wanted, behind);
    let code = named.ends();
    if code != 2 {
        println!("{}", named.line());
    }
    Some(ExitCode::from(code))
}

/// The base host never sees `--companion`. Its callback runs while the new vault is open.
pub fn at_the_making(
    args: &[String],
    making: impl FnOnce(&[&str]) -> ExitCode,
) -> Option<ExitCode> {
    static ENDED: OnceLock<u8> = OnceLock::new();
    let mut words: Vec<&str> = args.iter().map(String::as_str).collect();
    if !matches!(words.as_slice(), ["make", _, _, ..] | ["host", "init", ..]) {
        return None;
    }
    let at = words.iter().position(|word| *word == FLAG)?;
    let alone = !words[at + 1..].contains(&FLAG) && !words.contains(&"--joining");
    let Some(&name) = words.get(at + 1).filter(|name| alone && is_a_name(name)) else {
        eprintln!("{MAKING_USAGE}");
        return Some(ExitCode::from(2));
    };
    let name = name.to_owned();
    words.drain(at..=at + 1);
    host_node::program::install_after_making(Box::new(move |host, keys| {
        let named = name_companion(Caller::of_the_made(host, keys), &Wanted::Name(&name), None);
        let _ = ENDED.set(named.ends());
        named.line()
    }));
    let made = making(&words);
    if made != ExitCode::SUCCESS {
        return Some(made);
    }
    let ended = ENDED.get().copied().unwrap_or_else(|| {
        eprintln!("{NO_VAULT_MADE}");
        2
    });
    Some(ExitCode::from(ended))
}

fn is_a_name(word: &str) -> bool {
    !word.trim().is_empty() && !word.starts_with("--")
}

enum Wanted<'a> {
    Name(&'a str),
    Agent(PersonId),
}

impl<'a> Wanted<'a> {
    fn read(words: &[&'a str]) -> Option<(Wanted<'a>, Option<PersonId>)> {
        let person = |id: &str| serde_json::from_value(json!(id)).ok();
        let (wanted, behind) = match words {
            [wanted @ .., BEHIND, id] | [BEHIND, id, wanted @ ..] => (wanted, Some(person(id)?)),
            wanted => (wanted, None),
        };
        let wanted = match wanted {
            ["--name", name] if is_a_name(name) => Wanted::Name(name),
            ["--agent", id] => Wanted::Agent(person(id)?),
            _ => return None,
        };
        Some((wanted, behind))
    }
}

#[derive(Default, Serialize)]
struct Named {
    companion: Option<PersonId>,
    admitted: bool,
    seated: bool,
    /// The person behind the companion, as the run last read it.
    behind: Option<PersonId>,
    /// This run's own bind stood.
    bound: bool,
    #[serde(skip)]
    stopped: Option<Stop>,
}

impl Named {
    fn line(&self) -> String {
        serde_json::to_string(self).expect("plain data")
    }

    fn ends(&self) -> u8 {
        let Some(stop) = &self.stopped else {
            return 0;
        };
        eprintln!("{stop}");
        if matches!(stop, Stop::Own(_)) { 2 } else { 1 }
    }
}

enum Stop {
    Own(String),
    /// The vault could not be asked, or its answer not read.
    Unasked(String),
    /// The act of this verb waits for a yes. `rows`: what the hold wrote, its ask among them.
    Held {
        verb: Name,
        rows: Vec<RowKey>,
    },
    /// `used`: an earlier run used the call's name, and its act got no yes or was another request.
    Refused {
        refusal: Refusal,
        used: bool,
    },
}

impl fmt::Display for Stop {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Stop::Own(why) | Stop::Unasked(why) => f.write_str(why),
            Stop::Held { verb, .. } => write!(
                f,
                "held: {verb} waits for a yes, and the same command then goes on from there"
            ),
            Stop::Refused { refusal, .. } => write!(f, "{}: {}", refusal.word, refusal.why),
        }
    }
}

fn name_companion(
    caller: Result<Caller<'_>, String>,
    wanted: &Wanted<'_>,
    behind: Option<PersonId>,
) -> Named {
    let mut named = Named::default();
    let step = caller
        .map_err(Stop::Unasked)
        .and_then(|mut caller| caller.names(wanted, behind, &mut named));
    named.stopped = step.err();
    named
}

type Call<'a> = dyn FnMut(&str, &Name, Option<Place>, Vec<u8>) -> Result<Vec<u8>, Stop> + 'a;

struct Caller<'a> {
    call: Box<Call<'a>>,
    root: ProjectId,
    keys: Keystore,
    key: KeyHandle,
}

impl<'a> Caller<'a> {
    fn at_the_door(folder: &Path) -> Result<Caller<'static>, String> {
        let door = door::found_door().ok_or_else(|| {
            let var = door::DOOR_VAR;
            format!("host.no_door: set {var} to a door that `run <data> <keys>` serves")
        })?;
        let own = OwnKey::open(folder)?;
        let first = read_first_person(&door)?;
        Ok(Caller {
            root: root_id(first),
            keys: Keystore::read(folder).map_err(|refusal| refusal.to_string())?,
            key: KeyHandle(own.public().id()),
            call: Box::new(move |name, verb, place, args| {
                let args = hex::encode(&args);
                let call = json!({"call": name, "verb": verb, "place": place, "args_raw": args});
                let (reply, _) = door::call_as(&door, &own, &call.to_string())
                    .map_err(|e| Stop::Unasked(failed(&door, &e)))?;
                answered(verb, &reply)
            }),
        })
    }

    /// The first Owner of the vault that `host` has just made, whose key is in `keys`.
    fn of_the_made(host: &'a mut Host, keys: &Path) -> Result<Caller<'a>, String> {
        let gate = host.gate();
        let root = gate
            .company_frame(CompanyFrameRequest::Root, Moment(0))
            .map_err(|refusal| refusal.to_string())?;
        let kept = Keystore::read(keys).map_err(|refusal| refusal.to_string())?;
        let first = gate.first_person();
        let key = gate
            .speaking_keys()
            .into_iter()
            .filter(|(_, person)| Some(*person) == first)
            .map(|(key, _)| KeyHandle(key.id()))
            .find(|key| kept.holds(key))
            .ok_or_else(|| failed(keys, &"no key here speaks for the first Owner"))?;
        Ok(Caller {
            root: root.project,
            keys: kept,
            key,
            call: Box::new(move |name, verb, place, args| {
                let call = CallId::of(&[name.as_bytes()]);
                let at = place.unwrap_or(root.place);
                let input = ActInput {
                    place,
                    args,
                    ..ActInput::default()
                };
                match host.call_with_this_machines_key(call, verb.clone(), input.encode(), at) {
                    Some(CallAnswer::Done { output, .. }) => Ok(output),
                    Some(CallAnswer::Held { receipt, .. }) => Err(Stop::Held {
                        verb: verb.clone(),
                        rows: receipt.changed,
                    }),
                    Some(CallAnswer::Refused { refusal, .. }) => Err(Stop::Refused {
                        refusal,
                        used: false,
                    }),
                    None => Err(Stop::Unasked(
                        "this machine keeps no key it signs with".into(),
                    )),
                }
            }),
        })
    }

    fn names(
        &mut self,
        wanted: &Wanted<'_>,
        behind: Option<PersonId>,
        named: &mut Named,
    ) -> Result<(), Stop> {
        let me: PersonId = self.reads(&people::READ_OWN, &())?;
        let who: WhoIsIn = self.reads(&people::READ, &())?;
        let agent = match wanted {
            Wanted::Agent(id) if who.people.contains(&(*id, PersonKind::Human)) => {
                return Err(Stop::Own(format!(
                    "{USAGE} ({} is no agent)",
                    id.0.to_hex()
                )));
            }
            Wanted::Agent(id) => *id,
            Wanted::Name(name) => match agents_of(&who, name).as_slice() {
                [] => {
                    let agent = self.admits(me, name)?;
                    named.admitted = true;
                    agent
                }
                [agent] => *agent,
                more => {
                    return Err(Stop::Own(format!(
                        "companion.name_not_one: {} agents in have the name {name:?}; name one of \
                         them with --agent: {}",
                        more.len(),
                        json!(more)
                    )));
                }
            },
        };
        named.companion = Some(agent);
        named.behind = who.companion_of(&agent);
        named.seated = self.seats(me, agent)?;
        self.binds(me, agent, behind, named)
    }

    fn seats(&mut self, me: PersonId, agent: PersonId) -> Result<bool, Stop> {
        let lead: Option<PersonId> = self.reads(&READ_ROOT_LEAD, &Nothing)?;
        if lead == Some(agent) {
            return Ok(false);
        }
        let root = self.root;
        let mut next: Revision = self.reads(&DRAFT_REVISION, &root)?;
        next.seats.lead = Some(agent);
        next.seats.members.push(agent);
        next.seats = normalized(&next.seats);
        let part = json!(["companion", me, "seat", agent]);
        let place = next.place;
        let signed = SignedRevision::sign(next, me, &self.keys, &self.key)
            .ok_or_else(|| Stop::Unasked("the caller's key signs no revision".into()))?;
        self.asks_from(
            &mut 0,
            &part,
            &REVISE,
            Some(place),
            &Revised::Signed(signed),
        )?;
        Ok(true)
    }

    /// Only an explicit `--behind` can replace a binding. A replay returns the first
    /// answer even if the binding has since changed, so re-read before reporting success.
    fn binds(
        &mut self,
        me: PersonId,
        agent: PersonId,
        behind: Option<PersonId>,
        named: &mut Named,
    ) -> Result<(), Stop> {
        let part = json!(["companion", me, "bind", agent]);
        let mut n = 0;
        loop {
            let who: WhoIsIn = self.reads(&people::READ, &())?;
            named.behind = who.companion_of(&agent);
            let behind = behind.or(named.behind).unwrap_or(me);
            if named.behind == Some(behind) {
                named.bound = n > 0;
                return Ok(());
            }
            let bind = BindCompanionArgs { agent, behind };
            self.asks_from(&mut n, &part, &people::BIND_COMPANION, None, &bind)?;
            n += 1;
        }
    }

    /// Expired invitations and accepted agents that have since left need a new invitation.
    fn admits(&mut self, me: PersonId, name: &str) -> Result<PersonId, Stop> {
        const OVER: [Name; 3] = [INVITATION_CLOSED, INVITATION_RAN_OUT, INVITATION_UNKNOWN];
        let invite = InviteArgs {
            kind: PersonKind::Agent,
            label: name.to_string(),
            lasts: WAITS_MS,
            by_link: false,
            asks_account: false,
        };
        let mut n = 0u32;
        loop {
            let part = |act: &str| json!(["companion", me, act, name, n]);
            let invited =
                self.asks_from(&mut 0, &part("invite"), &people::INVITE, None, &invite)?;
            let Invited { invitation, person } = read(&people::INVITE, &invited)?;
            let invitation = InvitationArgs { invitation };
            match self.asks_from(&mut 0, &part("accept"), &people::ACCEPT, None, &invitation) {
                Err(Stop::Refused { refusal, .. }) if !OVER.contains(&refusal.word) => {
                    return Err(self.takes_back(&invitation, refusal));
                }
                Ok(_) | Err(Stop::Refused { .. }) => {}
                Err(stop) => return Err(stop),
            }
            let who: WhoIsIn = self.reads(&people::READ, &())?;
            if who.people.contains(&(person, PersonKind::Agent)) {
                return Ok(person);
            }
            n += 1;
        }
    }

    fn takes_back(&mut self, invitation: &InvitationArgs, mut refusal: Refusal) -> Stop {
        match self.tells(&door::fresh_name(), &people::WITHDRAW, None, invitation) {
            Ok(_) => {}
            Err(Stop::Refused { refusal: over, .. }) if over.word == INVITATION_CLOSED => {}
            Err(stop) => {
                refusal.why += &format!("; its invitation stands until it runs out ({stop})");
            }
        }
        Stop::Refused {
            refusal,
            used: false,
        }
    }

    /// A deterministic name recovers the original answer after approval. Retry a
    /// refused act under the next name. Only withdraw a pending ask of this same
    /// caller and step, and only if the vault permits it.
    fn asks_from(
        &mut self,
        n: &mut u32,
        part: &Value,
        verb: &Name,
        place: Option<Place>,
        args: &impl Serialize,
    ) -> Result<Vec<u8>, Stop> {
        let mut waiting: Vec<OwnHeldActSeen> = self.reads(&checkin::OWN_HELD_ACTS, &())?;
        loop {
            let name = format!("{part}/{n}");
            let told = self.tells(&name, verb, place, args);
            let earlier = match &told {
                Err(Stop::Held { rows, .. }) => waiting.iter().position(|act| {
                    let ask = act.ask.0.to_stored();
                    rows.iter().any(|row| row.key == ask)
                }),
                // A different signature time or bind target can change a replay's arguments.
                Err(Stop::Refused { refusal, .. }) if refusal.word == CALL_ID_REUSED => {
                    self.told_under(&name, verb, place, &waiting)?
                }
                _ => None,
            };
            match (earlier, told) {
                (Some(at), _) => self.asks_no_more(waiting.swap_remove(at))?,
                (None, Err(Stop::Refused { used: true, .. })) => {}
                (None, told) => return told,
            }
            *n += 1;
        }
    }

    /// An absent or ambiguous receipt cannot authorize a withdrawal.
    fn told_under(
        &mut self,
        name: &str,
        verb: &Name,
        place: Option<Place>,
        waiting: &[OwnHeldActSeen],
    ) -> Result<Option<usize>, Stop> {
        let call = CallId::of(&[name.as_bytes()]);
        let mut unsaid = false;
        for (at, act) in waiting.iter().enumerate() {
            if act.verb != *verb || place.is_some_and(|place| act.place != place) {
                continue;
            }
            let then = ReceiptsAsk {
                from: act.since,
                to: act.since,
                after: None,
            };
            let mut held = self.reads::<ReceiptsPage>(&RECEIPTS, &then)?.receipts;
            held.retain(|one| one.end == ReceiptEnd::Held && one.verb == *verb);
            match held.as_slice() {
                [only] if only.call == call => return Ok(Some(at)),
                [] => unsaid = true,
                many => unsaid |= many.iter().any(|one| one.call == call),
            }
        }
        if unsaid {
            return Err(Stop::Held {
                verb: verb.clone(),
                rows: vec![],
            });
        }
        Ok(None)
    }

    fn asks_no_more(&mut self, act: OwnHeldActSeen) -> Result<(), Stop> {
        let back = WithdrawArgs {
            ask: act.ask,
            why: WithdrawReason::RunCancelled,
        };
        match self.tells(&door::fresh_name(), &checkin::WITHDRAW, None, &back) {
            Ok(_) => Ok(()),
            Err(Stop::Unasked(why)) => Err(Stop::Unasked(why)),
            Err(_) => Err(Stop::Held {
                verb: act.verb,
                rows: vec![],
            }),
        }
    }

    fn reads<T: DeserializeOwned>(
        &mut self,
        verb: &Name,
        args: &impl Serialize,
    ) -> Result<T, Stop> {
        let output = self.tells(&door::fresh_name(), verb, None, args)?;
        read(verb, &output)
    }

    fn tells(
        &mut self,
        name: &str,
        verb: &Name,
        place: Option<Place>,
        args: &impl Serialize,
    ) -> Result<Vec<u8>, Stop> {
        let args = postcard::to_allocvec(args).expect("a call encodes");
        (self.call)(name, verb, place, args)
    }
}

fn agents_of(who: &WhoIsIn, name: &str) -> Vec<PersonId> {
    let found = who.find_name(name);
    let agents: BTreeSet<_> = who
        .people
        .iter()
        .filter_map(|(id, kind)| (*kind == PersonKind::Agent).then_some(*id))
        .collect();
    found
        .resolved()
        .into_iter()
        .chain(found.candidates().iter().copied())
        .filter(|id| agents.contains(id))
        .collect()
}

fn read_first_person(path: &Path) -> Result<PersonId, String> {
    let batch = [json!({"jsonrpc": "2.0", "id": 1, "method": "status", "params": {}})];
    let replies = door::ask_batch(path, &batch).map_err(|e| failed(path, &e))?;
    let status = replies
        .first()
        .ok_or_else(|| failed(path, &"empty status batch reply"))?;
    serde_json::from_value(status["result"]["first_person"].clone())
        .map_err(|_| failed(path, &"the vault names no first person"))
}

fn read<T: DeserializeOwned>(verb: &Name, output: &[u8]) -> Result<T, Stop> {
    postcard::from_bytes(output)
        .map_err(|_| Stop::Unasked(format!("the vault's answer to {verb} does not read here")))
}

fn answered(verb: &Name, reply: &Value) -> Result<Vec<u8>, Stop> {
    let (result, refused) = (&reply["result"], &reply["error"]["data"]);
    if let Ok(refusal) = serde_json::from_value::<Refusal>(refused.clone()) {
        let used = refused["receipt"]["end"] == "Dropped" || refusal.word == CALL_ID_REUSED;
        return Err(Stop::Refused { refusal, used });
    }
    if result["answer"] == "held" {
        let rows = serde_json::from_value(result["receipt"]["changed"].clone());
        return Err(Stop::Held {
            verb: verb.clone(),
            rows: rows.unwrap_or_default(),
        });
    }
    let output = result["output_raw"].as_str().and_then(hex::decode_vec);
    output.ok_or_else(|| Stop::Unasked(format!("the door answers {verb} with {reply}")))
}

fn failed(at: &Path, why: &dyn fmt::Display) -> String {
    format!("{}: {why}", at.display())
}
