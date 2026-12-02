//! A test platform: a pack that fills `channels.platform` and writes to rows of its own. Its table of sends is the
//! far side: ONE ROW FOR EACH REQUEST the service took, keyed by the act of the entry that made it, so that a
//! second request under the same send's key is a second row and a count sees it. It keeps no word of a message.
//!
//! The words it carries and their facts are those of the old Telegram manifest (old
//! `crates/oneiron/src/outbound/manifests/channels.rs`, `telegram_manifest`). The id it answers for a message is
//! `<pack>:<conversation>:<number>`: that service's `sendMessage` answers a `message_id` that names a message only
//! together with its chat, so a platform pack's id of a message HOLDS THE CONVERSATION'S ID (the old Slack adapter's
//! does too: channel and `ts`). Its look-up has the two shapes the old code
//! names (old `crates/oneiron/src/outbound/send_lookup.rs`): a service that keeps an id of the sender's own
//! finds the message by the send's key or proves it holds none; one that keeps none cannot tell.

use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::checkin::classes;
use core_pack_api::rows::store::{Batch, Draft, KindDecl, RowKey, Shape, View};
use core_pack_api::{ActContext, ActInput, Answer, BodyForm, CompiledBody, CoreCalls, Declaration, EffectDecl, HookOutcome, HookPoint, Pin, Undo, VerbDecl, Version};
use pack_channels::forms::{AfterSend, Described, EncodeRequest, Encoded, LookedUp, LookupRequest, Repeat, WordCarried, names as form};
use pack_channels::port;
use serde::{Deserialize, Serialize};

/// How the service at the far side behaves for a send.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Service {
    /// It takes the message and answers with its id of it.
    Answers,
    /// It takes the message and its answer is lost: the platform pack cannot say what became of the send.
    TakesAndGivesNoAnswer,
    /// It takes the message, its answer is lost, and it keeps no id of the sender's own: its look-up cannot tell
    /// (the old code says so of the chat services whose words this platform carries).
    TakesAndCannotTell,
    /// It refuses the message.
    Refuses,
    /// It takes the message, its answer is lost, and the platform pack's own act waits for a person's answer: its
    /// look-up says so.
    TakesAndWaitsForAPerson,
    /// Its platform pack describes the word `send` as one that costs money for each send.
    MetersItsSend,
    /// It takes the message, and the platform pack's entry, done, answers bytes that are not the port's form.
    TakesAndAnswersWhatDoesNotRead,
}

/// One send the service took: the far side's own row.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Taken {
    /// The send's key the request came under.
    pub key: Id,
    pub word: String,
    pub conversation: String,
    pub from: String,
    pub text_bytes: u64,
    pub about: Option<String>,
    pub mark: Option<String>,
    pub service_id: String,
}

pub struct Platform {
    declaration: Declaration,
    service: Service,
}

thread_local! {
    /// EVERY call of an entry of a test platform made on this test's thread, in order: the pack and the entry's
    /// last name (`describe`, `encode`, `lookup`). A read entry writes no row, and a refusing service takes no
    /// send: this is where "it was not called" and "it was asked once" are counted, refused calls included.
    static CALLS: std::cell::RefCell<Vec<(String, &'static str)>> = const { std::cell::RefCell::new(Vec::new()) };
}

/// How often the entry `entry` of the platform `pack` was called in this test so far.
pub fn calls(pack: &str, entry: &str) -> usize {
    CALLS.with(|calls| calls.borrow().iter().filter(|(called, at)| called == pack && *at == entry).count())
}

pub fn name_under(pack: &str, last: &str) -> Name {
    Name::parse(&format!("{pack}.{last}")).expect("a name under the pack's own")
}

/// The table of the sends the service took.
pub fn table_taken(pack: &str) -> Name {
    name_under(pack, "taken")
}

/// One word with its payload: `message` is a word that carries the turn's text and creates a message of its own;
/// `about` is a word about an earlier message.
fn word(word: &str, platform_call: &str, interrupts: bool, after: AfterSend, repeat: Repeat, (text, about, creates): (bool, bool, bool)) -> WordCarried {
    WordCarried { word: word.to_string(), platform_call: platform_call.to_string(), interrupts, after, repeat, carries_text: text, about_a_message: about, creates_a_message: creates, terms: None, metered: false }
}

/// What every test platform carries: the four words of the old Telegram manifest.
pub fn carried(pack: &str) -> Described {
    Described {
        platform: Name::parse(pack).expect("a pack's name"),
        pushes: false,
        words: vec![
            word("send", "sendMessage", true, AfterSend::FireAndForget, Repeat::IdempotentEmulated, (true, false, true)),
            word("send_media", "sendPhoto", true, AfterSend::FireAndForget, Repeat::IdempotentEmulated, (true, false, true)),
            word("react", "setMessageReaction", false, AfterSend::ReactionTarget, Repeat::IdempotentNative, (false, true, false)),
            word("edit", "editMessageText", false, AfterSend::Editable, Repeat::ReplaceIdempotent, (true, true, false)),
        ],
    }
}

/// The declaration and the body of the platform `pack`: hand both to `Build::with_pack`.
pub fn platform(pack: &'static str, service: Service) -> (Declaration, Platform) {
    let (describe, encode, lookup, effect) = (name_under(pack, "describe"), name_under(pack, "encode"), name_under(pack, "lookup"), name_under(pack, "taken_rows"));
    let mut d = Declaration::new(Name::new(pack), Version::new(0, 1, 0));
    d.body = BodyForm::Compiled;
    d.kinds = vec![KindDecl::new(table_taken(pack), table_taken(pack), Shape::Table)];
    d.effects = vec![EffectDecl { name: effect.clone(), guarded: false }];
    d.verbs = vec![
        VerbDecl::read(describe.clone(), form::NOTHING, form::DESCRIBED).filling(port::PLATFORM, port::DESCRIBE),
        // The entry that fills `encode` is the send at the platform: a write of the class of a send, one-way. ITS
        // ANSWER IS NOT KEPT (the port's rule for a platform pack): it holds the platform's id of the message, and
        // an answer the Gate keeps for a repeat is not taken by the erase of the thread. A repeat of the fill is
        // told "done, not at hand", and `channels.send` then looks the send up; nothing is sent twice.
        VerbDecl { answer_not_kept: true, ..VerbDecl::write(encode.clone(), form::ENCODE_REQUEST, form::ENCODED, classes::OUTBOUND_SEND, Undo::OneWay, &[effect]).filling(port::PLATFORM, port::ENCODE) },
        VerbDecl::read(lookup.clone(), form::LOOKUP_REQUEST, form::LOOKED_UP).filling(port::PLATFORM, port::LOOKUP),
    ];
    d.ports_filled = vec![port::PLATFORM];
    d.grant_asked.powers = [describe, encode, lookup].into_iter().collect();
    d.words.error_words = vec![name_under(pack, "unreadable")];
    (d.clone(), Platform { declaration: d, service })
}

impl CompiledBody for Platform {
    fn pin(&self) -> Pin {
        self.declaration.pin()
    }

    fn call(&self, name: &Name, cx: &ActContext, view: &dyn View, input: &[u8], _core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let pack = self.declaration.name.as_str().to_string();
        let unreadable = || Refusal::new(name_under(&pack, "unreadable"), format!("the request of {name} does not read as the port's form"));
        let request = postcard::from_bytes::<ActInput>(input).map_err(|_| unreadable())?.args;
        let answer = |output: Vec<u8>, batch: Batch| Ok(Answer { output, batch, ..Answer::default() });
        let entry = ["describe", "lookup", "encode"].into_iter().find(|entry| name == &name_under(&pack, entry)).unwrap_or("encode");
        CALLS.with(|calls| calls.borrow_mut().push((pack.clone(), entry)));
        if name == &name_under(&pack, "describe") {
            let mut described = carried(&pack);
            described.words.iter_mut().for_each(|word| word.metered = self.service == Service::MetersItsSend && word.word == "send");
            return answer(postcard::to_allocvec(&described).expect("plain data"), Batch::new());
        }
        if name == &name_under(&pack, "lookup") {
            let LookupRequest { key, .. } = postcard::from_bytes(&request).map_err(|_| unreadable())?;
            // The service documents that a message it holds is found by the key it was sent under.
            let taken = view.scan(&table_taken(&pack), &[]).into_iter().filter_map(|(_, row)| row.read::<Taken>()).find(|taken| taken.key == key);
            let looked_up = match taken {
                _ if self.service == Service::TakesAndCannotTell => LookedUp::CannotTell,
                _ if self.service == Service::TakesAndWaitsForAPerson => LookedUp::WaitsForAPerson,
                Some(taken) => LookedUp::Taken { service_id: taken.service_id },
                None => LookedUp::NotThere,
            };
            return answer(postcard::to_allocvec(&looked_up).expect("plain data"), Batch::new());
        }
        let send: EncodeRequest = postcard::from_bytes(&request).map_err(|_| unreadable())?;
        if self.service == Service::Refuses {
            return answer(postcard::to_allocvec(&Encoded::Failed { reason: "chat_not_found".to_string() }).expect("plain data"), Batch::new());
        }
        // The id of the message: the conversation and a number made from the send's key, so that the same rows give
        // the same id.
        let service_id = format!("{pack}:{}:{}", send.thread, u32::from_be_bytes(send.key.as_bytes()[..4].try_into().expect("four bytes")));
        let taken = Taken { key: send.key, word: send.word, conversation: send.thread, from: send.from, text_bytes: send.text.len() as u64, about: send.about, mark: send.mark, service_id: service_id.clone() };
        let batch = Batch::new().put(Draft::of(RowKey::by_id(table_taken(&pack), cx.act), table_taken(&pack), cx.place, &taken));
        if self.service == Service::TakesAndAnswersWhatDoesNotRead {
            return answer(vec![0xff; 12], batch);
        }
        let encoded = if matches!(self.service, Service::Answers | Service::MetersItsSend) { Encoded::Delivered { service_id } } else { Encoded::Unknown };
        answer(postcard::to_allocvec(&encoded).expect("plain data"), batch)
    }

    fn hook(&self, _hook: &Name, _cx: &ActContext, _view: &dyn View, _point: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}
