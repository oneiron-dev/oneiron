//! The table of outside requests of each wire (handle D10): host, method, path, class. A request leaves only under
//! a row of its own wire's table.
//!
//! The design says "the host of every row is the destination of the binding the offer's provider row names" (need
//! G17): a row cannot say that today. So each wire with a provider's public host declares its rows at that host. A
//! wire whose host is the route's, given at run time (System One, ComfyUI), declares its rows at the marker
//! `RequestShape::BOUND_LOGIN_DESTINATION`: each covers a request that carries the route's kept login, sent to that
//! login's destination, with the method, path and class of its fixed-host twins.
//! The three sessions (Soniox, VoxCPM2, Irodori and MOSS over a socket) build no request frame: need G25.
use crate::Wire;
use core_pack_api::decls::secret::{RequestClass, RequestShape, RequestTable};

/// The public hosts of the providers whose protocols the wires speak.
pub mod hosts {
    pub const OPENAI: &str = "api.openai.com";
    pub const ANTHROPIC: &str = "api.anthropic.com";
    pub const GEMINI: &str = "generativelanguage.googleapis.com";
    pub const OPENROUTER: &str = "openrouter.ai";
    pub const COHERE: &str = "api.cohere.com";
    pub const CARTESIA: &str = "api.cartesia.ai";
    pub const ELEVENLABS: &str = "api.elevenlabs.io";
    /// A host known only at run time: the destination of the kept login the route carries.
    pub const AT_LOGIN: &str = core_pack_api::decls::secret::RequestShape::BOUND_LOGIN_DESTINATION;
    /// MW-1: the Owner's own model server, reached with no key: the host the risky Setting `wire_chat.own_server`
    /// names at the vault. The Gate reads the row with that value as its host; unset, the row covers nothing.
    pub const OWN_SERVER: &str = "@setting:wire_chat.own_server";
}

/// The table of outside requests of one wire. No row is class pay (brief section 2).
pub fn requests(wire: Wire) -> RequestTable {
    use RequestClass::{Destructive, Read, Send};
    use hosts::*;
    let rows: &[(&str, &str, &str, RequestClass)] = match wire {
        Wire::Chat => &[(OPENAI, "POST", "/v1/chat/completions", Send), (OPENROUTER, "POST", "/api/v1/chat/completions", Send), (OPENAI, "GET", "/v1/models", Read), (OWN_SERVER, "POST", "/v1/chat/completions", Send)],
        Wire::Messages => &[(ANTHROPIC, "POST", "/v1/messages", Send), (ANTHROPIC, "POST", "/v1/messages/count_tokens", Read), (ANTHROPIC, "GET", "/v1/models", Read)],
        // CHOICE[G17]: a `*` cannot split Gemini's last segment (`<model>:generateContent` from `<model>:countTokens`):
        // every POST under `/v1beta/models/` is a send until a row can say more.
        Wire::Gemini => &[(GEMINI, "POST", "/v1beta/models/*", Send), (GEMINI, "GET", "/v1beta/models", Read)],
        Wire::Responses => &[(OPENAI, "POST", "/v1/responses", Send)],
        // A provider row has ONE base path for all its codecs: a Cohere row serving the embedding and the rerank
        // builds both under `/v1` or both under `/v2`, so each path has its row at both.
        Wire::Embed => &[(OPENAI, "POST", "/v1/embeddings", Send), (COHERE, "POST", "/v2/embed", Send), (COHERE, "POST", "/v1/embed", Send)],
        Wire::Rerank => &[(COHERE, "POST", "/v1/rerank", Send), (COHERE, "POST", "/v2/rerank", Send)],
        Wire::SpeechHosted => &[
            (OPENAI, "POST", "/v1/audio/transcriptions", Send),
            (OPENAI, "POST", "/v1/audio/speech", Send),
            (CARTESIA, "POST", "/tts/bytes", Send),
            (CARTESIA, "POST", "/voices/clone", Send),
            (CARTESIA, "GET", "/voices", Read),
            (CARTESIA, "GET", "/voices/*", Read),
            (CARTESIA, "DELETE", "/voices/*", Destructive),
            (ELEVENLABS, "POST", "/v1/text-to-speech/*", Send),
            (ELEVENLABS, "POST", "/v1/voices/add", Send),
            (ELEVENLABS, "GET", "/v1/voices", Read),
            (ELEVENLABS, "GET", "/v1/voices/*", Read),
            (ELEVENLABS, "DELETE", "/v1/voices/*", Destructive),
        ],
        Wire::ImageOpenai => &[
            (OPENAI, "POST", "/v1/images/generations", Send),
            (OPENAI, "POST", "/v1/images/edits", Send),
            (OPENAI, "POST", "/v1/videos", Send),
            (OPENAI, "GET", "/v1/videos/*", Read),
            (OPENAI, "GET", "/v1/videos/*/content", Read),
            (OPENAI, "DELETE", "/v1/videos/*", Destructive),
        ],
        Wire::ImageGemini => &[(GEMINI, "POST", "/v1beta/models/*", Send), (GEMINI, "GET", "/v1beta/models/*/operations/*", Read)],
        Wire::ImageOpenrouter => &[(OPENROUTER, "POST", "/api/v1/images", Send)],
        // A host of the owner's own, given at run time: rows at the bound login's destination.
        Wire::SystemOne => &[(AT_LOGIN, "POST", "/systemone", Send)],
        // A reference's upload and the workflow's submit are sends; the job's history and its image are reads.
        Wire::ImageComfyui => &[(AT_LOGIN, "POST", "/upload/image", Send), (AT_LOGIN, "POST", "/prompt", Send), (AT_LOGIN, "GET", "/history/*", Read), (AT_LOGIN, "GET", "/view", Read)],
        // A session held by the broker (need G25): no request frame, so no row.
        Wire::SpeechSoniox | Wire::SpeechVoxcpm2 | Wire::SpeechIrodori => &[],
    };
    let fixed = rows.iter().map(|(host, method, path, class)| RequestShape {
        host: host.to_string(),
        method: method.to_string(),
        path: path.to_string(),
        class: *class,
    });
    // The Gate matches the suffix under the named endpoint's base exactly. Cohere's
    // embedding codec posts to /embed rather than the other three codecs' /embeddings.
    let cohere = (wire == Wire::Embed).then_some(crate::embed::COHERE_PATH);
    let servers = servers_path(wire).into_iter().chain(cohere).map(|path| {
        RequestShape::at_the_host_a_setting_names(&wire.name(SERVERS), "POST", path, Send)
    });
    RequestTable { shapes: fixed.chain(servers).collect() }
}

/// The last segment of the risky Setting `<pack>.servers` of a wire with a [`servers_path`]:
/// the Owner's own servers, a map, empty by default (no such server). The Gate puts a text alone
/// in as a row's host, so the row at the host this Setting names covers nothing while it is a map.
pub const SERVERS: &str = "servers";

/// The primary request path of a wire that can use the Owner's map of servers.
pub fn servers_path(wire: Wire) -> Option<&'static str> {
    match wire {
        Wire::Embed => Some(crate::embed::OPENAI_PATH),
        _ => generation_path(wire),
    }
}

/// The path a wire's codec builds a generation at, below the route's base path (the codec's own
/// `PATH`), for the three wires whose generation a server the Owner names may serve: Chat,
/// Responses and Messages. `None` for the others.
pub fn generation_path(wire: Wire) -> Option<&'static str> {
    match wire {
        Wire::Chat => Some(crate::chat::PATH),
        Wire::Responses => Some(crate::responses::PATH),
        Wire::Messages => Some(crate::messages::PATH),
        _ => None,
    }
}

/// The classes of a wire's table that need an operation of each reach: a READ row leaves through the read
/// operation, a SEND row through the send operation, a DESTRUCTIVE row through the delete operation.
pub fn has_class(wire: Wire, class: RequestClass) -> bool {
    requests(wire).shapes.iter().any(|shape| shape.class == class)
}

/// An awaited send keeps the act waiting and runs it again with the far side's answer.
/// One hold covers one HTTP request, which can be a whole batch of texts for Embed.
pub fn awaits_answer(wire: Wire) -> bool {
    matches!(
        wire,
        Wire::Chat
            | Wire::Responses
            | Wire::Embed
            | Wire::Gemini
            | Wire::Rerank
            | Wire::SpeechHosted
            | Wire::ImageOpenai
            | Wire::ImageGemini
            | Wire::ImageOpenrouter
            | Wire::SystemOne
            | Wire::ImageComfyui
    )
}
