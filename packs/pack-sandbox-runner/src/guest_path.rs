// PORTED FROM crates/oneiron-store/src/sandbox_path.rs @ fc850abbb26
//! A path a guest names: absolute, under one of the four mounts `/mnt/<mount>`, canonical. The guest frame reader
//! parses every path a frame carries with this one rule.

/// Ceiling on a guest path, in bytes (the guest contract's workspace path bound). Rule 5: a frame may carry up to
/// 8 MiB, so the path a guest chooses is bounded here, not by the frame.
pub const MAX_GUEST_PATH_BYTES: usize = 4096;
/// Ceiling on one component of a guest path, in bytes (the guest contract's bound).
pub const MAX_GUEST_PATH_COMPONENT_BYTES: usize = 255;

/// The four mounts a guest sees under `/mnt`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum GuestMount {
    Workspace,
    Uploads,
    Outputs,
    Skills,
}

impl GuestMount {
    /// The mount named by the component after `/mnt`, if it is one of the four.
    #[must_use]
    pub fn from_name(name: &str) -> Option<Self> {
        match name {
            "workspace" => Some(Self::Workspace),
            "uploads" => Some(Self::Uploads),
            "outputs" => Some(Self::Outputs),
            "skills" => Some(Self::Skills),
            _ => None,
        }
    }

    /// The component after `/mnt` that names this mount.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Workspace => "workspace",
            Self::Uploads => "uploads",
            Self::Outputs => "outputs",
            Self::Skills => "skills",
        }
    }
}

/// A checked guest path. Its text is the input unchanged (a canonical path joins back to itself).
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct GuestPath {
    path: String,
    mount: GuestMount,
}

impl GuestPath {
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.path
    }

    #[must_use]
    pub const fn mount(&self) -> GuestMount {
        self.mount
    }

    /// The path below its mount (`a/b` for `/mnt/workspace/a/b`; empty for the mount itself).
    #[must_use]
    pub fn relative(&self) -> &str {
        let root = "/mnt/".len() + self.mount.name().len();
        self.path.get(root + 1..).unwrap_or("")
    }
}

/// Parses a path a guest named. The refusals and their order are the old file's; the two byte ceilings are new.
///
/// # Errors
/// The reason of the first rule the path breaks.
pub fn parse_guest_path(path: &str) -> Result<GuestPath, &'static str> {
    if path.len() > MAX_GUEST_PATH_BYTES {
        return Err("sandbox virtual path exceeds 4096 bytes");
    }
    let Some(without_root) = path.strip_prefix('/') else {
        return Err("sandbox virtual path must be absolute");
    };
    let mut components = without_root.split('/');
    let first = components.next();
    let second = components.next();
    let (Some("mnt"), Some(mount)) = (first, second) else {
        return Err("sandbox virtual path must start with /mnt");
    };
    let every = || without_root.split('/');
    if every().any(|part| part.is_empty() || part == "." || part == "..") {
        return Err("sandbox virtual path must be canonical");
    }
    if every().any(|part| part.as_bytes().contains(&0)) {
        return Err("sandbox virtual path contains nul byte");
    }
    if every().any(|part| part.contains('\\')) {
        return Err("sandbox virtual path contains host path separator");
    }
    // A colon starts a Windows drive prefix (`C:/x`, `C:x`) or names an alternate data stream; refused on every
    // host so the guest's rules are the same everywhere.
    if every().any(|part| part.contains(':')) {
        return Err("sandbox virtual path contains drive or stream separator");
    }
    if every().any(|part| part.len() > MAX_GUEST_PATH_COMPONENT_BYTES) {
        return Err("sandbox virtual path component exceeds 255 bytes");
    }
    let mount =
        GuestMount::from_name(mount).ok_or("sandbox virtual path targets unknown /mnt mount")?;
    Ok(GuestPath {
        path: path.to_owned(),
        mount,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_canonical_workspace_path_reads_with_its_mount_and_relative_part() {
        let path = parse_guest_path("/mnt/workspace/src/lib.rs").unwrap();
        assert_eq!(path.mount(), GuestMount::Workspace);
        assert_eq!(path.relative(), "src/lib.rs");
        assert_eq!(parse_guest_path("/mnt/outputs").unwrap().relative(), "");
    }

    #[test]
    fn each_rule_of_the_old_parser_refuses_in_its_order() {
        let cases = [
            ("mnt/workspace/a", "sandbox virtual path must be absolute"),
            ("/mnt", "sandbox virtual path must start with /mnt"),
            (
                "/tmp/workspace/a",
                "sandbox virtual path must start with /mnt",
            ),
            (
                "/mnt/workspace//a",
                "sandbox virtual path must be canonical",
            ),
            (
                "/mnt/workspace/../etc",
                "sandbox virtual path must be canonical",
            ),
            (
                "/mnt/workspace/./a",
                "sandbox virtual path must be canonical",
            ),
            (
                "/mnt/workspace/a\0b",
                "sandbox virtual path contains nul byte",
            ),
            (
                "/mnt/workspace/a\\b",
                "sandbox virtual path contains host path separator",
            ),
            (
                "/mnt/workspace/C:x",
                "sandbox virtual path contains drive or stream separator",
            ),
            (
                "/mnt/media/a",
                "sandbox virtual path targets unknown /mnt mount",
            ),
            // A path that breaks two rules is refused for the earlier one.
            ("/mnt/media/../a", "sandbox virtual path must be canonical"),
        ];
        for (path, reason) in cases {
            assert_eq!(parse_guest_path(path), Err(reason), "{path}");
        }
    }

    #[test]
    fn the_byte_ceilings_name_themselves() {
        let long = format!("/mnt/workspace/{}", "a/".repeat(2100));
        assert_eq!(
            parse_guest_path(&long),
            Err("sandbox virtual path exceeds 4096 bytes")
        );
        let wide = format!("/mnt/workspace/{}", "a".repeat(256));
        assert_eq!(
            parse_guest_path(&wide),
            Err("sandbox virtual path component exceeds 255 bytes")
        );
    }
}
