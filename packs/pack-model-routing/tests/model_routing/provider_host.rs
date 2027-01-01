//! A refused provider credential must stay out of the error and the vault.
use super::{fillers::*, model};
use pack_model_routing::forms::Provider;
use pack_model_routing::{kinds, verbs, words};
use proofs_host::refused;

const MARKER: &str = "stand-in-token-0001";

fn provider_at(host: &str, base_path: &str) -> Provider {
    Provider { name: "a-provider".into(), base_path: base_path.into(), ..model::provider("filler-a", Some(host)) }
}

#[test]
fn a_provider_put_whose_host_holds_user_info_a_query_or_a_fragment_or_whose_base_path_holds_a_query_or_a_fragment_is_refused_with_model_row_invalid_and_its_text_and_every_stored_row_and_kept_answer_hold_no_part_of_the_token()
 {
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
    model::put(&mut vault, home(), verbs::PROVIDER_PUT, &provider_at("api.example.com:8443", "/v1"));
    assert_eq!(
        vault.tables_holding(MARKER.as_bytes()),
        Vec::<String>::new(),
        "no stored row and no kept answer holds the token"
    );
    vault.reopen();
    let hosts: Vec<Option<String>> =
        rows_in_form::<Provider>(&mut vault, &kinds::PROVIDER).into_iter().map(|row| row.host).collect();
    assert_eq!(hosts.len(), 2, "the fixture's provider and the one with a port: {hosts:?}");
    assert!(hosts.contains(&Some("api.example.com:8443".to_string())), "{hosts:?}");
}
