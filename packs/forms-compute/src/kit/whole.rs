//! Texts from outside, taken whole or not at all.

/// The longest path of a mount inside the guest.
const PATH_MAX: usize = 255;

/// The text when it has 1 to `max` bytes and no control character.
pub fn text(text: &str, max: usize) -> Option<&str> {
    let fits = !text.is_empty() && text.len() <= max && !text.chars().any(char::is_control);
    fits.then_some(text)
}

/// An id a provider gave, safe as one segment of a path of a request: nothing in it is read as anything but itself.
pub fn resource_id(id: &str, max: usize) -> Option<&str> {
    let plain = |b: u8| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.');
    let fits = !id.is_empty() && id.len() <= max && id.bytes().all(plain);
    (fits && id.bytes().any(|b| b != b'.')).then_some(id)
}

/// The mount path when it is absolute, in its one spelling, in plain letters, and not a place the guest's system
/// keeps for itself.
pub fn guest_path(path: &str) -> Option<&str> {
    const KEPT: [&str; 12] = [
        "bin", "boot", "dev", "etc", "lib", "lib64", "proc", "root", "run", "sbin", "sys", "usr",
    ];
    let rest = path.strip_prefix('/')?;
    let plain = |b: u8| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.');
    let mut parts = rest.split('/');
    let whole = path.len() <= PATH_MAX
        && parts
            .all(|part| !part.is_empty() && !matches!(part, "." | "..") && part.bytes().all(plain));
    let first = rest.split('/').next()?;
    (whole && !KEPT.contains(&first)).then_some(path)
}

/// Whether two mounts would stand one inside the other.
pub fn paths_overlap(one: &str, other: &str) -> bool {
    let inside = |inner: &str, outer: &str| {
        inner
            .strip_prefix(outer)
            .is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
    };
    inside(one, other) || inside(other, one)
}
