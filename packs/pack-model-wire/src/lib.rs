//! The **model wires**: how one wire protocol of a remote model provider is spoken.
//!
//! The one decision it hides: the bytes of one protocol. A wire shapes one request of its protocol, reads the
//! answer and names the class of its failure. It opens no connection and holds no key: the base host sends the
//! declared request through the broker, and the walk of `model-routing` acts on the class.
//!
//! One crate, one declaration for each protocol ([`Wire`]): each is a pack of its own name (`wire_chat`,
//! `wire_messages`, ...) that fills the port `model.slot` with two entries, `serve` and `describe`. The hosted
//! speech wire also fills `agentvoice.cloner` (make, look, delete). Vendors are rows of `model.provider`, not code.
//!
//! Where to look: [`Wire`], [`kinds`], [`keys`], [`ports`] and [`words`] are every name the packs declare;
//! `declaration.rs` is the declarations item by item; `requests.rs` the table of outside requests; `forms.rs` the
//! forms of the two ports filled (the slot port's are its publisher's own types); `body.rs` the entries; the codec
//! modules (`messages`, `chat`, `gemini`, ...) are values in, values out.
//
// CHOICE[families]: the owner's three family crates (text, media, speech) are three module trees of this one crate.

mod body;
mod declaration;
pub mod forms;
mod requests;

// The check before a request is built, which the text codecs call.
pub mod capabilities;
// What every wire shares: the limit reading, the parameters, the one stream assembly.
pub mod wire_common;
// The codecs: values in, values out. Text:
pub mod chat;
pub mod embed;
pub mod gemini;
pub mod messages;
pub mod rerank;
pub mod responses;
pub mod socket_offers;
pub mod system_one;
// Media:
pub mod comfyui;
pub mod image_request;
pub mod media;
// The one writer of a multipart form (a clone, a transcription, an image edit):
pub mod multipart;
// Speech:
pub mod irodori;
pub mod soniox;
pub mod speech_hosted;
pub mod voxcpm2;

#[cfg(test)]
#[path = "../../test_slot.rs"]
pub mod test_slot;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod tests_entries;

pub use body::{WireBody, body, bounded, codecs, kinds as call_kinds};
pub use declaration::{declaration, declarations};
pub use requests::{awaits_answer, requests};

/// Every form any wire's declaration names, once each, with its Rust type (the FormWalker seam): [`forms::walk`].
pub fn forms<W: core_pack_api::FormWalker>(w: &mut W) {
    forms::walk(w)
}

pub use forms::walk_wire as wire_forms;

use core_pack_api::base::register::Name;

/// One wire protocol: one declaration, one pack name, one module of codecs.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Wire {
    /// OpenAI chat completions and every provider that speaks it.
    Chat,
    /// Anthropic Messages.
    Messages,
    /// Gemini `generateContent`.
    Gemini,
    /// OpenAI Responses, with an API key only (rulings (c) and (d)).
    Responses,
    /// System One: many typed questions in one native request, on the owner's own server.
    SystemOne,
    /// Embeddings (OpenAI and Cohere shapes).
    Embed,
    /// Rerank.
    Rerank,
    /// Hosted speech in and out, and the clone of a voice at the provider.
    SpeechHosted,
    /// Soniox transcription.
    SpeechSoniox,
    /// VoxCPM2 duplex speech on the owner's own server.
    SpeechVoxcpm2,
    /// Irodori and MOSS speech on the owner's own server.
    SpeechIrodori,
    /// OpenAI images and videos.
    ImageOpenai,
    /// Gemini images and Veo videos.
    ImageGemini,
    /// OpenRouter images.
    ImageOpenrouter,
    /// ComfyUI on the owner's own server.
    ImageComfyui,
}

impl Wire {
    /// Every wire, in the order of the brief's section 2.
    pub const ALL: [Wire; 15] = [
        Wire::Chat,
        Wire::Messages,
        Wire::Gemini,
        Wire::Responses,
        Wire::SystemOne,
        Wire::Embed,
        Wire::Rerank,
        Wire::SpeechHosted,
        Wire::SpeechSoniox,
        Wire::SpeechVoxcpm2,
        Wire::SpeechIrodori,
        Wire::ImageOpenai,
        Wire::ImageGemini,
        Wire::ImageOpenrouter,
        Wire::ImageComfyui,
    ];

    /// The pack's own name: every name its declaration holds sits under it. A `model.provider` row names it as
    /// its `filler`.
    pub const fn pack(self) -> Name {
        Name::new(match self {
            Wire::Chat => "wire_chat",
            Wire::Messages => "wire_messages",
            Wire::Gemini => "wire_gemini",
            Wire::Responses => "wire_responses",
            Wire::SystemOne => "wire_system_one",
            Wire::Embed => "wire_embed",
            Wire::Rerank => "wire_rerank",
            Wire::SpeechHosted => "wire_speech_hosted",
            Wire::SpeechSoniox => "wire_speech_soniox",
            Wire::SpeechVoxcpm2 => "wire_speech_voxcpm2",
            Wire::SpeechIrodori => "wire_speech_irodori",
            Wire::ImageOpenai => "wire_image_openai",
            Wire::ImageGemini => "wire_image_gemini",
            Wire::ImageOpenrouter => "wire_image_openrouter",
            Wire::ImageComfyui => "wire_image_comfyui",
        })
    }

    /// The wire whose pack is `pack`.
    pub fn of_pack(pack: &Name) -> Option<Wire> {
        Wire::ALL.into_iter().find(|wire| &wire.pack() == pack)
    }

    /// A name under this wire's pack: `<pack>.<last>`.
    pub fn name(self, last: &str) -> Name {
        Name::parse(&format!("{}.{last}", self.pack().as_str()))
            .expect("a name under the pack's own")
    }

    /// The entry that fills `model.slot.serve`: a write (it sends outside), its answer not kept.
    pub fn serve(self) -> Name {
        self.name("serve")
    }

    /// The entry that fills `model.slot.describe`: a read.
    pub fn describe(self) -> Name {
        self.name("describe")
    }

    /// The port its requests to the provider leave through (offered by this pack, filled by the base host).
    pub fn provider_port(self) -> Name {
        self.name("provider")
    }

    /// The effect of a request that left for the provider.
    pub fn request_effect(self) -> Name {
        self.name("provider_request")
    }

    /// The entry that fills `agentvoice.cloner.make`, `.look` or `.delete` (`last`: `clone_make`, `clone_look`, `clone_delete`).
    pub fn clone_entry(self, last: &str) -> Name {
        self.name(last)
    }

    /// The entry only the core calls with the end of the cloner entry `last` (`clone_make`, `clone_delete`).
    pub fn clone_end_entry(self, last: &str) -> Name {
        self.name(&format!("{last}_end"))
    }

    /// True for the wire that also fills `agentvoice.cloner`.
    pub fn fills_cloner(self) -> bool {
        self == Wire::SpeechHosted
    }
}

/// The ports this crate fills (offered by other packs) and the operations of each wire's own outside port.
pub mod ports {
    use core_pack_api::base::register::Name;

    // NAMES[model-routing]: the port `model.slot` and its two operations.
    pub const SLOT: Name = Name::new("model.slot");
    pub const SERVE: Name = Name::new("model.slot.serve");
    pub const DESCRIBE: Name = Name::new("model.slot.describe");

    // NAMES[agent-voices]: the port `agentvoice.cloner` and its three operations.
    pub const CLONER: Name = Name::new("agentvoice.cloner");
    pub const CLONE_MAKE: Name = Name::new("agentvoice.cloner.make");
    pub const CLONE_LOOK: Name = Name::new("agentvoice.cloner.look");
    pub const CLONE_DELETE: Name = Name::new("agentvoice.cloner.delete");
    /// The fourth operation, filled by the offerer itself: this wire calls it from its make's and its delete's
    /// outcome entries with the end the core told.
    pub const CLONE_TOLD: Name = Name::new("agentvoice.cloner.told");
    /// The pack that fills `agentvoice.cloner.told`.
    pub const CLONE_TOLD_FILLER: Name = Name::new("agentvoice");

    /// The last segment of each operation of a wire's own outside port (`<pack>.provider.<last>`).
    pub const OP_READ: &str = "read";
    pub const OP_SEND: &str = "send";
    pub const OP_CLONE_MAKE: &str = "clone_make";
    pub const OP_DELETE: &str = "delete";
}

/// The kinds of row. Only `wire_responses` keeps one.
pub mod kinds {
    use core_pack_api::base::register::Name;
    /// The chain of one run at one provider: the provider's id of the earlier answer and its time. No content.
    pub const RESPONSES_CHAIN: Name = Name::new("wire_responses.chain");
    pub const TABLE_RESPONSES_CHAIN: Name = Name::new("wire_responses.chain");
    /// The effect of a write of the chain row.
    pub const RESPONSES_CHAIN_ROWS: Name = Name::new("wire_responses.chain_rows");
    /// The offerer's act id of a cloner's make or delete journalled to leave at the commit, keyed by the request key
    /// the core tells its end under; the outcome entry reads it, tells the offerer, and deletes it. No content.
    pub const CLONE_SENT: Name = Name::new("wire_speech_hosted.clone_sent");
    /// The effect of a write of that table.
    pub const CLONE_SENT_ROWS: Name = Name::new("wire_speech_hosted.clone_sent_rows");
}

/// The Setting keys, each with today's value as its default (`declaration.rs`). All NORMAL (ruling (a)) but
/// `wire_chat.own_server`, which is RISKY (MW-1).
pub mod keys {
    use core_pack_api::base::register::Name;
    pub const RESPONSES_SOCKET: Name = Name::new("wire_responses.socket");
    pub const RESPONSES_STORE_AT_PROVIDER: Name = Name::new("wire_responses.store_at_provider");
    pub const CHAT_REFUSAL_MESSAGE_MAX_BYTES: Name =
        Name::new("wire_chat.refusal_message_max_bytes");
    /// MW-1: the host of the Owner's own model server, which the chat wire reaches with no key; empty by default
    /// (no such server). RISKY: the Owner sets it, or one who holds an Owner's Grant of `setting.key.wire_chat.own_server`,
    /// so no body and no row names where a request may go.
    pub const CHAT_OWN_SERVER: Name = Name::new("wire_chat.own_server");
    pub const MESSAGES_MAX_OUTPUT_TOKENS: Name = Name::new("wire_messages.max_output_tokens");
    pub const SYSTEM_ONE_RESPONSE_MAX_BYTES: Name = Name::new("wire_system_one.response_max_bytes");
    pub const SYSTEM_ONE_IMAGE_EDGE_MAX: Name = Name::new("wire_system_one.image_edge_max");
    pub const RERANK_BATCH_DOCUMENTS: Name = Name::new("wire_rerank.batch_documents");
    /// The pages of the account's own voices a cloner's look reads before it answers that it cannot tell. Not set:
    /// it reads until the list ends.
    pub const CLONE_LOOK_PAGES_MAX: Name = Name::new("wire_speech_hosted.clone_look_pages_max");
    pub const COMFYUI_POLLS_MAX: Name = Name::new("wire_image_comfyui.polls_max");
    pub const COMFYUI_POLL_EVERY_SECS: Name = Name::new("wire_image_comfyui.poll_every_secs");
    pub const COMFYUI_IMAGE_MAX_BYTES: Name = Name::new("wire_image_comfyui.image_max_bytes");
    pub const IRODORI_TEXT_MAX_BYTES: Name = Name::new("wire_speech_irodori.text_max_bytes");
    pub const IRODORI_VOICE_MAX_BYTES: Name = Name::new("wire_speech_irodori.voice_max_bytes");
    pub const IRODORI_PENDING_MAX: Name = Name::new("wire_speech_irodori.pending_max");
    // CHOICE[R1-KEYS]: the three numbers of the live speech wires the reconciler placed (brief section 9).
    pub const VOXCPM2_FRAME_MAX_BYTES: Name = Name::new("wire_speech_voxcpm2.frame_max_bytes");
    pub const SONIOX_KEEP_ALIVE_SECS: Name = Name::new("wire_speech_soniox.keep_alive_secs");
    pub const SONIOX_CONNECT_WAIT_MAX_SECS: Name =
        Name::new("wire_speech_soniox.connect_wait_max_secs");
}

/// The words of a refusal of a wire's entry, under each wire's pack: `<pack>.<last>`.
pub mod words {
    /// The request does not read as the port's form.
    pub const UNREADABLE: &str = "unreadable";
    /// The request asks what this wire does not carry (a kind of call, a codec, a mask).
    pub const NOT_CARRIED: &str = "not_carried";
    /// The provider's answer to a request that left is not handed back inside the act (need MW-1).
    pub const ANSWER_NOT_AT_HAND: &str = "answer_not_at_hand";
    /// A cloner's request whose route names no host, a host no row of the wire's table covers, or no login: the
    /// cloner's forms have no failure to hand on, so the entry refuses and nothing is sent. (Not the failure class
    /// `route_refused` that `serve` answers and hands on: one name, one concept.)
    pub const CLONE_ROUTE_REFUSED: &str = "clone_route_refused";
    /// The provider answered a cloner's make or delete with a status of no success.
    pub const PROVIDER_REFUSED: &str = "provider_refused";
    /// Every last segment, in the order each wire declares them. A host with no row of the wire's table is no
    /// refusal of `serve`: the entry answers the failure `route_refused`, which hands on.
    pub const ALL: [&str; 5] = [
        UNREADABLE,
        NOT_CARRIED,
        ANSWER_NOT_AT_HAND,
        CLONE_ROUTE_REFUSED,
        PROVIDER_REFUSED,
    ];
}
