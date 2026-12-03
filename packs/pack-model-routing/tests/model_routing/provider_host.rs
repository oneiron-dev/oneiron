//! The doors of `model.provider.put` for where a provider is reached: a key is never stored in a row of
//! `model.provider`. The rule is `model_facts::check_endpoint` (its own test holds every spelling); here each of
//! the three places a key rides in a URL is refused through the base host, by a provider's row that HAS a codec
//! (a row with none is refused earlier, for another reason).

use super::fillers::*;
use core_pack_api::base::register::Name;
use pack_model_routing::forms::{CacheWindows, CallKind, Locality, Provider};
use pack_model_routing::{kinds, verbs, words};
use proofs_host::refused;
use std::collections::BTreeMap;

/// A made-up login no other row of a test holds.
const MARKER: &str = "stand-in-token-0001";

fn provider_at(host: &str, base_path: &str) -> Provider {
    Provider {
        name: "a-provider".to_string(),
        filler: Name::new("filler-a"),
        locality: Locality::ThirdParty,
        host: Some(host.to_string()),
        base_path: base_path.to_string(),
        login: None,
        codecs: BTreeMap::from([(CallKind::Generate, "openai.chat".to_string())]),
        requests_a_minute: 0,
        cache: CacheWindows::default(),
        prepaid: false,
        sends_output_cap: false,
        max_output_tokens: 0,
    }
}

#[test]
fn a_provider_put_whose_host_holds_user_info_a_query_or_a_fragment_or_whose_base_path_holds_a_query_or_a_fragment_is_refused_with_model_row_invalid_and_its_text_and_every_stored_row_and_kept_answer_hold_no_part_of_the_token() {
    let mut vault = vault_with(&[offered("filler-a", serves)]);
    let with_a_key = [
        (format!("user:{MARKER}@api.example.com"), "/v1".to_string()),
        (format!("api.example.com?key={MARKER}"), "/v1".to_string()),
        (format!("api.example.com#{MARKER}"), "/v1".to_string()),
        ("api.example.com".to_string(), format!("/v1?key={MARKER}")),
        ("api.example.com".to_string(), format!("/v1#{MARKER}")),
        // A base path that does not start at a `/` would make the host above it user info once the two are joined.
        ("api.example.com".to_string(), format!(":{MARKER}@other.example.com/v1")),
    ];
    for (host, base_path) in &with_a_key {
        let refusal = refused(vault.owner_answer(verbs::PROVIDER_PUT, &provider_at(host, base_path), home()));
        assert_eq!(refusal.word, words::ROW_INVALID, "{host} {base_path}");
        assert!(!format!("{refusal} {refusal:?}").contains(MARKER), "the refusal echoes nothing of the refused value");
    }
    // The same row with a bare host and a port is put: the rule refuses the key's places and nothing else.
    let _: pack_model_routing::forms::RowsChanged = vault.owner(verbs::PROVIDER_PUT, &provider_at("api.example.com:8443", "/v1"), home());
    assert_eq!(vault.tables_holding(MARKER.as_bytes()), Vec::<String>::new(), "no stored row and no kept answer holds the token");
    let hosts: Vec<Option<String>> = rows_in_form::<Provider>(&mut vault, &kinds::PROVIDER).into_iter().map(|row| row.host).collect();
    assert_eq!(hosts.len(), 2, "the fixture's provider and the one with a port: {hosts:?}");
    assert!(hosts.contains(&Some("api.example.com:8443".to_string())), "{hosts:?}");
}
