//! The bounds of the parsers, as one value the caller hands in. The spine reads them from the Setting
//! `tools.parse.bounds` (its Map entries); `Default` holds today's numbers, which are the key's defaults. The
//! fields the key does not name yet are marked; their numbers are the old code's constants.

/// Every size, depth and count a parser of this pack stops at. Past one, the parser refuses and names the bound.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ParseBounds {
    /// `document_bytes`: the largest API document the translator reads.
    pub document_bytes: usize,
    /// `schema_bytes`: the largest literal schema of one tool, input or output.
    pub schema_bytes: usize,
    /// `manifest_bytes`: the largest listing of one server, all its tools together.
    pub manifest_bytes: usize,
    /// `reply_bytes`: the largest reply read from a server.
    pub reply_bytes: usize,
    /// `schema_depth`: the deepest nesting the schema resolver walks.
    pub schema_depth: usize,
    /// `ref_depth`: the most references a Discovery schema inlines along one path.
    pub ref_depth: usize,
    /// `nodes`: the most schema nodes one expansion builds.
    pub nodes: usize,
    /// Not a key entry yet: how deep an OpenAPI schema or a chain of `$ref`s may go.
    pub document_depth: usize,
    /// Not a key entry yet: the deepest nesting a translated Discovery schema reaches.
    pub signature_nesting: usize,
    /// Not a key entry yet: how deep a Discovery document's `resources` may nest.
    pub resource_depth: usize,
    /// `typescript_bytes`: the longest TypeScript rendering served; a longer one is its fallback.
    pub typescript_bytes: usize,
    /// `typescript_depth`: object nesting past this renders `unknown`.
    pub typescript_depth: usize,
    /// Not a key entry yet: the most compiled size of one reserved place's pattern.
    pub pattern_bytes: usize,
    /// Not a key entry yet: the resolver's projection may expand `$ref`s to this many times the schema's own
    /// node count.
    pub ref_expansion_factor: usize,
    /// Not a key entry yet: the projection's expansion allowance however small the schema is.
    pub min_expansion: usize,
    /// Not a key entry yet: the longest text the screen reads in one piece (a name, a description, a literal).
    pub screen_text_bytes: usize,
    /// Not a key entry yet: the deepest nesting the merged-schema resolver (the compare's) walks.
    pub merge_depth: usize,
    /// Not a key entry yet: the most variants one `allOf`, `anyOf`, `oneOf` or `prefixItems` list may hold there.
    pub variants: usize,
    /// Not a key entry yet: the longest tool name, permission or trigger of a declaration, in bytes.
    pub name_bytes: usize,
    /// Not a key entry yet: the most of a protected-resource metadata reply read; a longer one is not read.
    pub metadata_bytes: usize,
}

impl Default for ParseBounds {
    fn default() -> Self {
        Self {
            document_bytes: 16 * 1024 * 1024,
            schema_bytes: 65_536,
            manifest_bytes: 4_194_304,
            reply_bytes: 16 * 1024 * 1024,
            schema_depth: 128,
            ref_depth: 8,
            nodes: 20_000,
            document_depth: 24,
            signature_nesting: 20,
            resource_depth: 16,
            typescript_bytes: 16 * 1024,
            typescript_depth: 32,
            pattern_bytes: 1 << 20,
            ref_expansion_factor: 64,
            min_expansion: 8192,
            screen_text_bytes: 16384,
            merge_depth: 24,
            variants: 64,
            name_bytes: 256,
            metadata_bytes: 64 * 1024,
        }
    }
}

impl ParseBounds {
    /// The bounds the Setting `tools.parse.bounds` names, by entry: ONE list, read by the declaration for the
    /// key's default and by the body for the value in force.
    pub fn entries(&mut self) -> [(&'static str, &mut usize); 9] {
        [
            ("document_bytes", &mut self.document_bytes),
            ("schema_bytes", &mut self.schema_bytes),
            ("manifest_bytes", &mut self.manifest_bytes),
            ("reply_bytes", &mut self.reply_bytes),
            ("schema_depth", &mut self.schema_depth),
            ("ref_depth", &mut self.ref_depth),
            ("nodes", &mut self.nodes),
            ("typescript_bytes", &mut self.typescript_bytes),
            ("typescript_depth", &mut self.typescript_depth),
        ]
    }
}
