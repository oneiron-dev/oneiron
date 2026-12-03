// PORTED FROM crates/oneiron/src/store/skill_package/site_folder.rs @ fc850abbb26 (the reader skill_hub/site_folder.rs names)
// PORTED FROM crates/oneiron/src/skill_hub/site.rs @ fc850abbb26 (lines 296-324, 366-385)
// PORTED FROM crates/oneiron-browser/src/site.rs @ fc850abbb26 (lines 23-90)
//! Site skills, a filter of `skills.find` (CUA E10): a skill's `site.json` names its site by exact origins (scheme,
//! host and effective port, as the `url` crate parses them) and path routes; its `traps` and `programs` pass
//! through as knowledge. Only the exact origin matches. The read never refuses a folder: an origin, route or seed
//! that does not read is a note and is left out of what the skill matches. A note names an origin by its place in
//! the list, never its text, which may hold credentials.

use std::collections::BTreeSet;

use serde::Serialize;
use serde_json::Value as JsonValue;

/// The file that makes a folder a site skill.
pub const SITE_FILE: &str = "site.json";
/// The directory a folder's seed programs sit in, one level deep.
pub const PROGRAMS_DIR: &str = "programs/";
const PROGRAM_SUFFIX: &str = ".json";
/// The `site.json` keys that pass through as knowledge, in this order.
const KNOWLEDGE_KEYS: [&str; 2] = ["traps", "programs"];
/// The most notes an import keeps; the last one counts the rest.
pub const MAX_SITE_NOTES: usize = 16;
/// The most bytes one note keeps.
pub const MAX_NOTE_BYTES: usize = 256;

/// The exact origin of an http or https URL: equal only to the same scheme, host and effective port. Credentials,
/// the path, the query and the fragment are no part of it.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct SiteOrigin {
    /// `http` or `https`.
    pub scheme: String,
    /// Lower-cased, an internationalised name in its ASCII form, an IPv6 address in brackets.
    pub host: String,
    /// The port the URL names, else its scheme's default.
    pub port: u16,
}

/// Why a URL has no exact site origin. Its words never hold the URL's credentials, query or fragment.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OriginError {
    /// The URL does not parse, in the parser's words.
    Parse(String),
    /// Its scheme, which is not http or https.
    Scheme(String),
    NoHost,
}

impl std::fmt::Display for OriginError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Parse(words) => write!(f, "the URL does not parse: {words}"),
            Self::Scheme(scheme) => write!(f, "only an http or https URL names a site, not {scheme}"),
            Self::NoHost => f.write_str("the URL names no host"),
        }
    }
}

impl SiteOrigin {
    /// The exact origin of `url`; any other scheme, or a URL that does not parse, is refused by name.
    pub fn parse(url: &str) -> Result<Self, OriginError> {
        Self::of(&url::Url::parse(url).map_err(|error| OriginError::Parse(error.to_string()))?)
    }

    fn of(url: &url::Url) -> Result<Self, OriginError> {
        let scheme = url.scheme();
        if !matches!(scheme, "http" | "https") {
            return Err(OriginError::Scheme(scheme.to_owned()));
        }
        let host = url.host_str().filter(|host| !host.is_empty()).ok_or(OriginError::NoHost)?;
        let port = url.port_or_known_default().ok_or_else(|| OriginError::Scheme(scheme.to_owned()))?;
        Ok(Self { scheme: scheme.to_owned(), host: host.to_owned(), port })
    }
}

/// The page a site-skill search is for: its exact origin and its path, never its query or fragment.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SitePage {
    pub origin: SiteOrigin,
    /// The URL's path as the parser gives it, `/` for none.
    pub path: String,
}

impl SitePage {
    /// The page at `url`.
    pub fn parse(url: &str) -> Result<Self, OriginError> {
        let parsed = url::Url::parse(url).map_err(|error| OriginError::Parse(error.to_string()))?;
        Ok(Self { origin: SiteOrigin::of(&parsed)?, path: parsed.path().to_owned() })
    }
}

/// Whether `path` falls in `routes`: under one of its path prefixes, or anywhere when it names none.
pub fn route_matches(path: &str, routes: &[String]) -> bool {
    routes.is_empty() || routes.iter().any(|route| path.starts_with(route.as_str()))
}

/// What a folder's `site.json` names: the exact origins and routes a page must be on, the knowledge it passes
/// through, and the notes on what did not read.
#[derive(Debug, Clone, PartialEq)]
pub struct SiteFolder {
    origins: Vec<SiteOrigin>,
    /// `None` when `site.json` named routes and none of them reads: the skill then matches no page. Empty is the
    /// whole site.
    routes: Option<Vec<String>>,
    knowledge: Vec<(&'static str, JsonValue)>,
    pub notes: Vec<String>,
}

impl SiteFolder {
    /// The site that `site_json`, the bytes of a folder's [`SITE_FILE`], names. A folder with no such file is no
    /// site skill: the caller does not call this.
    pub fn read(site_json: &[u8]) -> Self {
        let mut folder = Self { origins: Vec::new(), routes: Some(Vec::new()), knowledge: Vec::new(), notes: Vec::new() };
        let site = match serde_json::from_slice::<JsonValue>(site_json) {
            Ok(JsonValue::Object(site)) => site,
            Ok(_) => {
                folder.notes.push("site.json is no JSON object; the skill matches no page".to_owned());
                return folder;
            }
            Err(error) => {
                folder.notes.push(format!("site.json does not parse ({error}); the skill matches no page"));
                return folder;
            }
        };
        folder.read_origins(site.get("origins"));
        folder.read_routes(site.get("routes"));
        for key in KNOWLEDGE_KEYS {
            if let Some(value) = site.get(key).filter(|value| holds_knowledge(value)) {
                folder.knowledge.push((key, value.clone()));
            }
        }
        folder
    }

    /// Each origin canonicalised as [`SiteOrigin::parse`] reads it, once, in the order first named.
    fn read_origins(&mut self, origins: Option<&JsonValue>) {
        let Some(JsonValue::Array(origins)) = origins else {
            self.notes.push("site.json names no list of origins; the skill matches no page".to_owned());
            return;
        };
        let mut seen = BTreeSet::new();
        for (index, origin) in origins.iter().enumerate() {
            match origin.as_str().map(SiteOrigin::parse) {
                Some(Ok(origin)) => {
                    if seen.insert(origin.clone()) {
                        self.origins.push(origin);
                    }
                }
                Some(Err(error)) => self.notes.push(format!("site.json origin {index} is no site origin: {error}")),
                None => self.notes.push(format!("site.json origin {index} is no string")),
            }
        }
        if self.origins.is_empty() {
            self.notes.push("site.json names no site origin; the skill matches no page".to_owned());
        }
    }

    /// The path prefixes the skill holds to, each starting with `/`. None named is the whole site. A route that
    /// does not read is left out, and when every named route is left out the skill matches no page rather than
    /// the whole site.
    fn read_routes(&mut self, routes: Option<&JsonValue>) {
        let routes = match routes {
            None | Some(JsonValue::Null) => return,
            Some(JsonValue::Array(routes)) => routes,
            Some(_) => {
                self.routes = None;
                self.notes.push("site.json routes is no list of paths; the skill matches no page".to_owned());
                return;
            }
        };
        let mut kept = Vec::with_capacity(routes.len());
        for (index, route) in routes.iter().enumerate() {
            match route.as_str() {
                Some(route) if route.starts_with('/') => kept.push(route.to_owned()),
                _ => self.notes.push(format!("site.json route {index} is no path starting with /")),
            }
        }
        if kept.is_empty() && !routes.is_empty() {
            self.routes = None;
            self.notes.push("site.json names no readable route; the skill matches no page".to_owned());
        } else {
            self.routes = Some(kept);
        }
    }

    /// Whether `page` is on this site: one of its origins exactly, and a path its routes take.
    pub fn matches(&self, page: &SitePage) -> bool {
        self.origins.contains(&page.origin)
            && self.routes.as_deref().is_some_and(|routes| route_matches(&page.path, routes))
    }

    /// The skill's knowledge: its `SKILL.md` text whole, then the traps and program refs `site.json` names, as
    /// JSON, when it names any.
    pub fn knowledge(&self, instructions: &str) -> String {
        if self.knowledge.is_empty() {
            return instructions.to_owned();
        }
        let Ok(site) = serde_json::to_string_pretty(&InOrder(&self.knowledge)) else {
            return instructions.to_owned();
        };
        let mut text = instructions.to_owned();
        if !text.is_empty() && !text.ends_with('\n') {
            text.push('\n');
        }
        text.push_str("\n## site.json\n\n```json\n");
        text.push_str(&site);
        text.push_str("\n```\n");
        text
    }
}

/// An object written with its keys in the order given.
struct InOrder<'a>(&'a [(&'static str, JsonValue)]);

impl Serialize for InOrder<'_> {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_map(self.0.iter().map(|(key, value)| (*key, value)))
    }
}

/// Whether a `site.json` knowledge value says anything: not null, and not an empty list or map.
fn holds_knowledge(value: &JsonValue) -> bool {
    match value {
        JsonValue::Null => false,
        JsonValue::Array(items) => !items.is_empty(),
        JsonValue::Object(entries) => !entries.is_empty(),
        _ => true,
    }
}

/// Whether `path` names a seed: a `.json` file directly in `programs/`.
pub fn is_seed_path(path: &str) -> bool {
    path.strip_prefix(PROGRAMS_DIR)
        .and_then(|name| name.strip_suffix(PROGRAM_SUFFIX))
        .is_some_and(|stem| !stem.is_empty() && !stem.contains('/'))
}

/// The folder's seed paths, in path order.
pub fn seed_paths<'a>(paths: impl IntoIterator<Item = &'a str>) -> Vec<&'a str> {
    let mut seeds: Vec<&str> = paths.into_iter().filter(|path| is_seed_path(path)).collect();
    seeds.sort_unstable();
    seeds
}

/// The notes an import keeps: at most [`MAX_SITE_NOTES`], each cut to [`MAX_NOTE_BYTES`] at a character boundary;
/// past the bound the last note counts the rest.
pub fn bounded_notes(notes: Vec<String>) -> Vec<String> {
    let total = notes.len();
    let room = if total > MAX_SITE_NOTES { MAX_SITE_NOTES - 1 } else { MAX_SITE_NOTES };
    let mut kept: Vec<String> = notes
        .into_iter()
        .take(room)
        .map(|mut note| {
            if note.len() > MAX_NOTE_BYTES {
                let mut cut = MAX_NOTE_BYTES;
                while !note.is_char_boundary(cut) {
                    cut -= 1;
                }
                note.truncate(cut);
            }
            note
        })
        .collect();
    if total > kept.len() {
        kept.push(format!("and {} more site notes", total - kept.len()));
    }
    kept
}

/// `reference` at its pin, `<ref>@<pin type>:<pin value>`; the bare ref when it is pinned to nothing.
pub fn pinned_ref(reference: &str, pin_type: &str, pin_value: Option<&str>) -> String {
    match pin_value {
        Some(value) if !value.is_empty() => format!("{reference}@{pin_type}:{value}"),
        _ => reference.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn page(url: &str) -> SitePage {
        SitePage::parse(url).unwrap()
    }

    /// Only the exact origin matches: scheme, host and effective port (CALL 1); credentials and query are no part.
    #[test]
    fn only_the_exact_origin_matches() {
        let site = SiteFolder::read(br#"{"origins": ["https://Shop.Example.com", "https://shop.example.com:443/x"]}"#);
        assert!(site.notes.is_empty(), "{:?}", site.notes);
        assert_eq!(site.origins.len(), 1);
        assert!(site.matches(&page("https://user:pw@shop.example.com/cart?q=1#f")));
        assert!(!site.matches(&page("http://shop.example.com/")));
        assert!(!site.matches(&page("https://shop.example.com:8443/")));
        assert!(!site.matches(&page("https://www.shop.example.com/")));
        assert_eq!(SiteOrigin::parse("ftp://example.com"), Err(OriginError::Scheme("ftp".into())));
        assert!(matches!(SiteOrigin::parse("not a url"), Err(OriginError::Parse(_))));
    }

    #[test]
    fn routes_narrow_the_site_and_unreadable_routes_match_nothing() {
        let site = SiteFolder::read(br#"{"origins": ["https://example.com"], "routes": ["/docs", 7]}"#);
        assert!(site.matches(&page("https://example.com/docs/a")));
        assert!(!site.matches(&page("https://example.com/blog")));
        assert_eq!(site.notes, ["site.json route 1 is no path starting with /"]);
        let none = SiteFolder::read(br#"{"origins": ["https://example.com"], "routes": ["docs"]}"#);
        assert!(!none.matches(&page("https://example.com/docs")));
        let whole = SiteFolder::read(br#"{"origins": ["https://example.com"], "routes": []}"#);
        assert!(whole.matches(&page("https://example.com/anything")));
        let wrong = SiteFolder::read(br#"{"origins": ["https://example.com"], "routes": "/docs"}"#);
        assert!(!wrong.matches(&page("https://example.com/docs")));
    }

    /// A note names a bad origin by its place, never its text (which may hold a credential).
    #[test]
    fn a_folder_is_never_refused_and_its_notes_hold_no_origin_text() {
        let site = SiteFolder::read(br#"{"origins": ["mailto:stand-in-token-0001@example.com", 3]}"#);
        assert!(site.notes.iter().all(|note| !note.contains("stand-in-token-0001")), "{:?}", site.notes);
        assert_eq!(site.notes.len(), 3);
        assert!(SiteFolder::read(b"[1]").notes[0].starts_with("site.json is no JSON object"));
        assert!(SiteFolder::read(b"{").notes[0].starts_with("site.json does not parse ("));
    }

    #[test]
    fn knowledge_follows_the_instructions_traps_first() {
        let site = SiteFolder::read(br#"{"origins": ["https://example.com"], "programs": ["p"], "traps": {"a": 1}, "routes": null}"#);
        assert_eq!(
            site.knowledge("Body"),
            "Body\n\n## site.json\n\n```json\n{\n  \"traps\": {\n    \"a\": 1\n  },\n  \"programs\": [\n    \"p\"\n  ]\n}\n```\n"
        );
        let empty = SiteFolder::read(br#"{"origins": ["https://example.com"], "traps": [], "programs": null}"#);
        assert_eq!(empty.knowledge("Body"), "Body");
    }

    #[test]
    fn seeds_are_json_files_directly_in_programs() {
        let paths = ["programs/b.json", "programs/a.json", "programs/.json", "programs/x/y.json", "programs/c.txt", "SKILL.md"];
        assert_eq!(seed_paths(paths), ["programs/a.json", "programs/b.json"]);
    }

    #[test]
    fn notes_are_bounded_and_the_rest_counted() {
        let notes: Vec<String> = (0..20).map(|i| format!("{i}{}", "é".repeat(200))).collect();
        let kept = bounded_notes(notes);
        assert_eq!(kept.len(), MAX_SITE_NOTES);
        assert!(kept[..15].iter().all(|note| note.len() <= MAX_NOTE_BYTES));
        assert_eq!(kept[15], "and 5 more site notes");
        assert_eq!(bounded_notes(vec!["a".into(); 16]).len(), 16);
        assert_eq!(pinned_ref("hub/skill", "tag", Some("v1")), "hub/skill@tag:v1");
        assert_eq!(pinned_ref("hub/skill", "tag", Some("")), "hub/skill");
    }
}
