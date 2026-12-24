//! `oneiron --as <folder> companion (--name <name> | --agent <person-id>) [--behind <person-id>]`: names the vault's
//! companion, the agent that leads its root project, and binds it to the person behind it. `oneiron make` and
//! `oneiron host init` take `--companion <name>`: the vault they make names its companion before the call ends.
//!
//! [`name_companion`] is the one step behind both. It joins acts that stand, each a call of the caller's own, and
//! judges nothing itself. An agent of the vault is taken as it is. Where no agent in has the name, the caller invites
//! one and accepts for it (`people.invite`, `people.accept`): that needs no pack and no saved definition, so a vault
//! just made can do it, and it hands out no key. One revision of the root project, signed by the caller, then seats
//! the agent. Last, `people.bind_companion` puts a person behind it: the one `--behind` names. Without that word an
//! agent bound to nobody is bound to the caller, and one that is bound stays with its person.
//!
//! What a part refuses or holds ends the step with that part's word, and its one line names the parts done. The same
//! command again goes on from there and does nothing twice.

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

/// The flag of a making.
const FLAG: &str = "--companion";

/// The flag that names the person behind the companion. A making has none: its first Owner is that person.
const BEHIND: &str = "--behind";

/// How long an invitation waits for its accept, which may itself wait for a yes: 30 days.
const WAITS_MS: u64 = 30 * 86_400_000;

/// Runs `args` when they are this command's; `None` leaves them to the next one.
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

/// Runs `args` when they are `make` or `host init` told `--companion <name>`; `None` leaves them to the next one. The
/// base host knows no such flag: `making` runs it on the other words, and the vault it makes names its companion while
/// it is still open.
pub fn at_the_making(
    args: &[String],
    making: impl FnOnce(&[&str]) -> ExitCode,
) -> Option<ExitCode> {
    /// How the step ended in the vault this process made.
    static ENDED: OnceLock<u8> = OnceLock::new();
    let mut words: Vec<&str> = args.iter().map(String::as_str).collect();
    if !matches!(words.as_slice(), ["make", _, _, ..] | ["host", "init", ..]) {
        return None;
    }
    let at = words.iter().position(|word| *word == FLAG)?;
    words.remove(at);
    let name = (at < words.len()).then(|| words.remove(at).to_string());
    let alone = !words.contains(&FLAG) && !words.contains(&"--joining");
    let Some(name) = name.filter(|name| alone && is_a_name(name)) else {
        eprintln!("{MAKING_USAGE}");
        return Some(ExitCode::from(2));
    };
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

/// A blank word is no name, and a flag in the place of one says that the name was left out.
fn is_a_name(word: &str) -> bool {
    !word.trim().is_empty() && !word.starts_with("--")
}

/// Whom the caller wants as the companion.
pub enum Wanted<'a> {
    /// The agent in who has this name, or else a new one.
    Name(&'a str),
    Agent(PersonId),
}

impl<'a> Wanted<'a> {
    /// The words after `companion`: exactly one of the two, and the person to stand behind it where they name one.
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

/// What one run of the step did: the line it prints.
#[derive(Serialize)]
pub struct Named {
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

    /// Tells the standard error what stopped the step, if something did: the exit code.
    fn ends(&self) -> u8 {
        let Some(stop) = &self.stopped else {
            return 0;
        };
        eprintln!("{stop}");
        if matches!(stop, Stop::Own(_)) { 2 } else { 1 }
    }
}

/// Why the step went no further.
enum Stop {
    /// A word of the command's own.
    Own(String),
    /// The vault could not be asked, or its answer not read.
    Unasked(String),
    /// The act of this verb waits for a yes. `rows`: what the hold wrote, its ask among them.
    Held { verb: Name, rows: Vec<RowKey> },
    /// `used`: an earlier run used the call's name, and its act got no yes or was another request.
    Refused { refusal: Refusal, used: bool },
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

/// THE STEP. The agent that `wanted` names is the vault's companion once every part here is done: it is in the vault,
/// it has the lead's seat of the root project and a member's, and a person is behind it: `behind`, where the call
/// names one. `caller` is who asks for each part, or why nobody can.
pub fn name_companion(
    caller: Result<Caller<'_>, String>,
    wanted: &Wanted<'_>,
    behind: Option<PersonId>,
) -> Named {
    let mut named = Named {
        companion: None,
        admitted: false,
        seated: false,
        behind: None,
        bound: false,
        stopped: None,
    };
    let step = caller
        .map_err(Stop::Unasked)
        .and_then(|mut caller| caller.names(wanted, behind, &mut named));
    named.stopped = step.err();
    named
}

/// One call as the caller: its name, its verb, the place of an act that states one, its arguments.
type Call<'a> = dyn FnMut(&str, &Name, Option<Place>, Vec<u8>) -> Result<Vec<u8>, Stop> + 'a;

/// Who names the companion: how the vault is asked as them, and the key that signs their revision.
pub struct Caller<'a> {
    call: Box<Call<'a>>,
    root: ProjectId,
    keys: Keystore,
    key: KeyHandle,
}

impl<'a> Caller<'a> {
    /// The one whose key stands in `folder`, at the door of a served vault.
    fn at_the_door(folder: &Path) -> Result<Caller<'static>, String> {
        let door = door::found_door().ok_or_else(|| {
            let var = door::DOOR_VAR;
            format!("host.no_door: set {var} to a door that `run <data> <keys>` serves")
        })?;
        let own = OwnKey::open(folder)?;
        let status = door::ask(&door, "status", &json!({})).map_err(|e| failed(&door, &e))?;
        let first = status["result"]["first_person"].clone();
        let first: PersonId = serde_json::from_value(first)
            .map_err(|_| failed(&door, &"the vault names no first person"))?;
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

    /// The parts of the step, in their order. `named` holds each as soon as it is done.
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
            Wanted::Name(name) => match agents_of(who.clone(), name).as_slice() {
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

    /// The agent leads the root project and is a member of it: whether it took a revision of this run's.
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
        self.asks(&part, &REVISE, Some(place), &Revised::Signed(signed))?;
        Ok(true)
    }

    /// The agent has its person behind it: whom the call names, or else whoever is there, or else the caller. So a
    /// call that names nobody takes no companion from anyone. What an earlier run bound may be changed since, and its
    /// call, told again, has its first answer and does nothing: the bind is then told anew, under the next name.
    fn binds(
        &mut self,
        me: PersonId,
        agent: PersonId,
        behind: Option<PersonId>,
        named: &mut Named,
    ) -> Result<(), Stop> {
        let part = json!(["companion", me, "bind", agent]);
        let (mut n, mut told) = (0, false);
        loop {
            let who: WhoIsIn = self.reads(&people::READ, &())?;
            named.behind = who.companion_of(&agent);
            let behind = behind.or(named.behind).unwrap_or(me);
            if named.behind == Some(behind) {
                named.bound = told;
                return Ok(());
            }
            let bind = BindCompanionArgs { agent, behind };
            self.asks_from(&mut n, &part, &people::BIND_COMPANION, None, &bind)?;
            (n, told) = (n + 1, true);
        }
    }

    /// A new agent of this name: the caller's invitation, and its accept. An invitation that is over, and one whose
    /// agent has gone since, gives way to the next.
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
            let invited = self.asks(&part("invite"), &people::INVITE, None, &invite)?;
            let Invited { invitation, person } = read(&people::INVITE, &invited)?;
            let invitation = InvitationArgs { invitation };
            match self.asks(&part("accept"), &people::ACCEPT, None, &invitation) {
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

    /// The end of the step where the vault refuses the caller the accept: the invitation is taken back, unless an
    /// earlier run did so, and nothing half done is left.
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

    /// A part the vault may hold, told under a name made of what it is. A run after a yes so tells the same call and
    /// is given its answer; an act that got no yes is told anew, under the next name. So is an Owner's act that still
    /// waits since an earlier run, once its ask is taken back: nobody may be there to answer it, and the rules in
    /// force now judge the new one. One ask stands at a time. Nobody else may take an ask back: theirs waits on for
    /// an answer. Only an act told under a name of this part is taken back: every other act of the caller's stands.
    fn asks(
        &mut self,
        part: &Value,
        verb: &Name,
        place: Option<Place>,
        args: &impl Serialize,
    ) -> Result<Vec<u8>, Stop> {
        self.asks_from(&mut 0, part, verb, place, args)
    }

    /// The same from the part's `n`th name on: `n` ends at the name that has the answer.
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
                // A revision holds the moment it was signed at, and a bind the person its run named, so a later run may
                // not tell the same call. An act that ended without a yes waits no more.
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

    /// Which of the waiting acts an earlier run told under `name`: the vault's record has the call of each act it
    /// held. Where the record does not say, as to a caller who may not read it, the step still waits: nothing is taken
    /// back, and nothing asked anew.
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
            let calls: Vec<CallId> = held.iter().map(|one| one.call).collect();
            if calls == [call] {
                return Ok(Some(at));
            }
            unsaid |= calls.is_empty() || calls.contains(&call);
        }
        if unsaid {
            return Err(Stop::Held {
                verb: verb.clone(),
                rows: vec![],
            });
        }
        Ok(None)
    }

    /// The ask of an earlier run is taken back. Where the vault refuses the caller that, its act waits on.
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

    /// What the vault lets the caller read now.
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

/// The agents in of this name, one they have or had.
fn agents_of(mut who: WhoIsIn, name: &str) -> Vec<PersonId> {
    who.people.retain(|(_, kind)| *kind == PersonKind::Agent);
    let agents: BTreeSet<PersonId> = who.people.iter().map(|(id, _)| *id).collect();
    who.labels.retain(|(id, _)| agents.contains(id));
    who.aliases.retain(|(id, _)| agents.contains(id));
    let found = who.find_name(name);
    let many = found.candidates().iter().copied();
    found.resolved().into_iter().chain(many).collect()
}

fn read<T: DeserializeOwned>(verb: &Name, output: &[u8]) -> Result<T, Stop> {
    postcard::from_bytes(output)
        .map_err(|_| Stop::Unasked(format!("the vault's answer to {verb} does not read here")))
}

/// The door's reply to a call of `verb`.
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
