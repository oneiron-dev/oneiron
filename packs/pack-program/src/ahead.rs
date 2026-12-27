//! THE DECLARED REQUIRED LIST (row lane-land-only-on-matching-proof): what a place requires of every landing in it.
//!
//! The Owner declares it as the Setting [`keys::LAND_REQUIRED`]: a JSON list, one rule a place. A place without a rule
//! requires nothing, and its landings run as they did before the Setting was (a step nobody set is optional). A rule
//! makes an obligation of every step it names, and of every member it names of a compound wall (`<step>/<member>`).
//! `scan`, `guard`, `gitleaks`, `names`, `filenames` and `stamp` are answered in the landing's own turn; any other name
//! (`done`, `build`, `verifier`, `hidden`, a parent's control) is an OUTSIDE check, answered only by a filing of
//! `program.review` in the phase `Ahead` about exactly the commit the landing would push, never by a run here.
//!
//! The landing (land.sh) asks the client the rule names (tools/lane/day_check.py, read-only on the host, outside every
//! worktree, its sha256 in the rule) to recompute the squash, the stamp and every binding on the base as it stands in
//! the turn, before its own checks and once more right before the push. A step that is missing, not installed, not
//! configured, unanswered or rejecting is named in the row's `why` ([`crate::REQUIRED_UNMET`]) and nothing is pushed.

use crate::forms::{HandInProof, LandArgs, LandingSeen, ReceiptRow};
use crate::{keys, words};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::scope::Place;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

/// One place's declared list, and the client its landings ask.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Rule {
    place: Place,
    client: Client,
    steps: Vec<Step>,
}

/// The installed client: its own path and bytes, the door it reads the vault through and the key folder it reads as.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Client {
    path: String,
    sha256: String,
    door: String,
    reader: String,
}

/// One required step: the host's files its answer rests on (each part of the binding), and a wall's members.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Step {
    name: String,
    #[serde(default)]
    inputs: Vec<String>,
    #[serde(default)]
    members: Vec<String>,
}

/// Read-only extension of an in-flight landing. Only IDs are exposed here; reading a verdict
/// still requires program.review_read at the same place.
#[derive(Serialize, Deserialize)]
pub(crate) struct Requests {
    pub requests: Vec<Id>,
}

/// What the client is asked, on its standard input: whose landing it is and what each binding is recomputed from.
#[derive(Serialize)]
struct Asked<'a> {
    work: &'a str,
    branch: &'a str,
    head: String,
    target: &'a str,
    remote: &'a str,
    place: Place,
    /// The task and the try of the acceptance this landing carries; without them no outside verdict can be about it.
    task: Option<Id>,
    attempt: Option<Id>,
    /// The try the work's row names, for the client to see that the row still holds this hand-in.
    kept: Option<Id>,
    /// Who handed in and who holds the try: a verdict of theirs is no outside verdict.
    builders: BTreeSet<Id>,
    /// The caller's names file, in addition to any lists the place requires.
    private: &'a str,
    /// The execution inputs of the selected receipt and the workspace build that uses its pairs.
    done: [&'a str; 2],
    env: &'a [(String, String)],
    fence: Option<&'a str>,
    admitted: Option<&'a str>,
    build: &'a str,
    /// By the step it configures: each Setting and its text at the act. One that changed since is a drift.
    settings: BTreeMap<&'static str, (String, String)>,
    rule: &'a Rule,
}

fn plain(name: &str) -> bool {
    !name.is_empty()
        && name
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}

impl Rule {
    /// The rule in the Setting's text for a landing asked at exactly this place, of a work handed in at `from`; none:
    /// the place declares nothing. A text that does not read is refused, never taken for "nothing declared", and a
    /// work leaves no list behind by being landed from another place than its own.
    pub(crate) fn of(text: &str, place: Place, from: Place) -> Result<Option<Rule>, Refusal> {
        if text.trim().is_empty() {
            return Ok(None);
        }
        let unread = |why: String| {
            Refusal::new(
                words::REQUIRED_LIST_UNREAD,
                format!(
                    "the declared list {} does not read: {why}; nothing was merged or pushed",
                    keys::LAND_REQUIRED
                ),
            )
        };
        let rules: Vec<Rule> =
            serde_json::from_str(text).map_err(|error| unread(error.to_string()))?;
        let declares = |at: Place| rules.iter().any(|rule| rule.place == at);
        if place != from && (declares(place) || declares(from)) {
            return Err(Refusal::new(
                words::NOT_HANDED_IN,
                "handed in at another place, and a declared list holds it there; nothing was merged or pushed",
            ));
        }
        let mut here = rules.into_iter().filter(|rule| rule.place == place);
        let rule = here.next();
        if here.next().is_some() {
            return Err(unread("two rules name this place".to_string()));
        }
        if let Some(fault) = rule.as_ref().and_then(Rule::fault) {
            return Err(unread(fault));
        }
        Ok(rule)
    }

    fn fault(&self) -> Option<String> {
        let digest = &self.client.sha256;
        if digest.len() != 64 || !digest.bytes().all(|b| b"0123456789abcdef".contains(&b)) {
            return Some("the client's sha256 is not 64 lowercase hex digits".to_string());
        }
        let host = [&self.client.path, &self.client.door, &self.client.reader];
        let inputs = self.steps.iter().flat_map(|step| &step.inputs);
        if let Some(path) = host.into_iter().chain(inputs).find(|p| !p.starts_with('/')) {
            return Some(format!("{path:?} is no absolute path of this host"));
        }
        if self.steps.is_empty() {
            return Some("the rule names no step".to_string());
        }
        let parts = self
            .steps
            .iter()
            .flat_map(|step| step.members.iter().chain([&step.name]));
        if let Some(name) = parts.into_iter().find(|name| !plain(name)) {
            return Some(format!("{name:?} is no name of a step"));
        }
        if self.inputs("names").iter().any(|path| path.contains('\n')) {
            return Some("a names list path must fit on one line".to_string());
        }
        let mut seen = BTreeSet::new();
        let named = self.obligations();
        let twice = named.iter().find(|name| !seen.insert(*name));
        twice.map(|name| format!("{name} is named twice"))
    }

    /// Every obligation by its name: each step, and after it each of its members.
    fn obligations(&self) -> Vec<String> {
        self.steps
            .iter()
            .flat_map(|step| {
                let member = |member: &String| format!("{}/{member}", step.name);
                std::iter::once(step.name.clone()).chain(step.members.iter().map(member))
            })
            .collect()
    }

    fn inputs(&self, name: &str) -> &[String] {
        self.steps
            .iter()
            .find(|step| step.name == name)
            .map_or(&[], |step| &step.inputs)
    }

    /// The environment pairs that hold the landing program to this list. A place without a rule gets none of them.
    pub(crate) fn pairs(
        &self,
        landing: &LandingSeen,
        proof: Option<&HandInProof>,
        onto: &LandArgs,
        receipt: &ReceiptRow,
        set: impl Fn(&Name) -> String,
    ) -> Vec<(String, String)> {
        let head = landing.head.trim().to_ascii_lowercase();
        let stamp = self
            .inputs("stamp")
            .first()
            .map_or_else(String::new, |folder| format!("{folder}/{head}.diff"));
        let done = &receipt.run.asked;
        let mut settings = BTreeMap::new();
        for (step, key) in [
            ("policy", keys::LAND_REQUIRED),
            ("scan", keys::LAND_SCAN),
            ("guard", keys::LAND_GUARD),
        ] {
            if step == "policy" || self.steps.iter().any(|declared| declared.name == step) {
                settings.insert(step, (key.to_string(), set(&key)));
            }
        }
        let asked = Asked {
            work: &landing.work,
            branch: &landing.branch,
            head,
            target: &onto.target,
            remote: &onto.remote,
            place: self.place,
            task: proof.map(|proof| proof.task),
            attempt: proof.map(|proof| proof.attempt),
            kept: landing.attempt,
            builders: proof
                .map(|proof| proof.holder)
                .into_iter()
                .chain([landing.handed_in_by])
                .collect(),
            private: &onto.private,
            done: [&done.command, &done.expect],
            env: &done.env,
            fence: receipt.fence.as_deref(),
            admitted: receipt.admitted.as_deref(),
            build: crate::body::BUILD_FLAGS,
            settings,
            rule: self,
        };
        [
            ("LAND_STEPS", self.obligations().join(" ")),
            ("LAND_CLIENT", self.client.path.clone()),
            ("LAND_CLIENT_SHA256", self.client.sha256.clone()),
            ("LAND_NAMES", self.inputs("names").join("\n")),
            (
                "LAND_GITLEAKS",
                self.inputs("gitleaks").first().cloned().unwrap_or_default(),
            ),
            ("LAND_STAMP", stamp),
            (
                "LAND_ASKED",
                serde_json::to_string(&asked).expect("plain data"),
            ),
        ]
        .map(|(name, value)| (name.to_string(), value))
        .to_vec()
    }
}

#[cfg(test)]
mod tests {
    use super::Rule;
    use crate::words::{NOT_HANDED_IN, REQUIRED_LIST_UNREAD};
    use core_pack_api::base::fingerprint::{Id, Purpose};
    use core_pack_api::rows::scope::Place;
    use serde_json::{Value, json};

    fn place(name: &str) -> Place {
        Place::whole_world(Id::of(Purpose::new("test.place"), &[name.as_bytes()]))
    }

    fn rule(steps: Value) -> Value {
        let client = json!({
            "path":"/kit/day_check.py", "sha256":"0".repeat(64), "door":"/seats", "reader":"/key"
        });
        json!({"place":place("here"), "client":client, "steps":steps})
    }

    #[test]
    fn only_the_exact_place_that_declares_a_list_has_obligations() {
        let text = json!([rule(
            json!([{"name":"guard","members":["a","b"]},{"name":"done"}])
        )]);
        let text = text.to_string();
        let (here, elsewhere) = (place("here"), place("elsewhere"));
        let rule = Rule::of(&text, here, here).unwrap().unwrap();
        assert_eq!(rule.obligations(), ["guard", "guard/a", "guard/b", "done"]);
        assert_eq!(Rule::of(&text, elsewhere, elsewhere).unwrap(), None);
        for (asked, from) in [(here, elsewhere), (elsewhere, here)] {
            let refusal = Rule::of(&text, asked, from).unwrap_err();
            assert_eq!(refusal.word, NOT_HANDED_IN);
            assert_eq!(Rule::of("[]", asked, from).unwrap(), None);
        }
        for empty in ["", " \n", "[]"] {
            assert_eq!(Rule::of(empty, here, here).unwrap(), None);
        }
    }

    #[test]
    fn a_list_that_does_not_read_is_refused_and_never_taken_for_none() {
        let good = rule(json!([{"name":"done"}]));
        let mut unknown = good.clone();
        unknown["optional"] = json!(true);
        let mut relative = good.clone();
        relative["client"]["path"] = json!("day_check.py");
        let mut digest = good.clone();
        digest["client"]["sha256"] = json!("0".repeat(63));
        let texts = [
            json!([good, good]).to_string(),
            json!([unknown]).to_string(),
            json!([relative]).to_string(),
            json!([digest]).to_string(),
            json!([rule(json!([]))]).to_string(),
            json!([rule(json!([{"name":"done"},{"name":"done"}]))]).to_string(),
            json!([rule(json!([{"name":"guard","members":["a","a"]}]))]).to_string(),
            json!([rule(json!([{"name":"two words"}]))]).to_string(),
            json!([rule(json!([{"name":"names","inputs":["list"]}]))]).to_string(),
            "none".to_string(),
        ];
        for text in texts {
            let refusal = Rule::of(&text, place("here"), place("here")).unwrap_err();
            assert_eq!(refusal.word, REQUIRED_LIST_UNREAD, "{text}");
        }
    }

    #[test]
    fn a_rule_faults_on_a_bad_digest_relative_paths_and_unplain_member_names() {
        let good = rule(json!([{"name":"done"}]));
        let mut texts = Vec::new();
        for digest in ["A".repeat(64), "g".repeat(64), "0".repeat(65)] {
            let mut bad = good.clone();
            bad["client"]["sha256"] = json!(digest);
            texts.push(json!([bad]).to_string());
        }
        for field in ["path", "door", "reader"] {
            let mut bad = good.clone();
            bad["client"][field] = json!("relative");
            texts.push(json!([bad]).to_string());
        }
        let mut newline = good.clone();
        newline["steps"] = json!([{"name":"names","inputs":["/names\nlist"]}]);
        texts.push(json!([newline]).to_string());
        let mut relative_input = good.clone();
        relative_input["steps"] = json!([{"name":"done","inputs":["relative"]}]);
        texts.push(json!([relative_input]).to_string());
        for member in ["", "Two", "a/b", "a b"] {
            let bad = rule(json!([{"name":"guard","members":[member]}]));
            texts.push(json!([bad]).to_string());
        }
        texts.push(json!([rule(json!([{"name":""}]))]).to_string());
        for text in &texts {
            let refusal = Rule::of(text, place("here"), place("here")).unwrap_err();
            assert_eq!(refusal.word, REQUIRED_LIST_UNREAD, "{text}");
        }
    }
}
