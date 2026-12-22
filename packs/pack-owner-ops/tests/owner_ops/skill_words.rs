//! A skill names the core's verb through which the Owner acts, and promises nothing the engine does not do: every
//! verb a file of this pack names is a verb in force, and every Setting it names is a key `setting.list` answers,
//! in a vault with the core alone.


/// The names in backticks with a dot (`grant.give`), each with whether the word "Setting" stands just before it.
fn named(text: &str) -> Vec<(String, bool)> {
    let parts: Vec<&str> = text.split('`').collect();
    (1..parts.len())
        .step_by(2)
        .filter(|&i| parts[i].contains('.') && parts[i].bytes().all(|b| b.is_ascii_lowercase() || b"._-".contains(&b)))
        .map(|i| (parts[i].to_string(), parts[i - 1].trim_end().ends_with("Setting")))
        .collect()
}
