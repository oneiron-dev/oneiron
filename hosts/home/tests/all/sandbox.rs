use core_pack_api::base::register::Name;
use core_pack_api::{
    BodyForm, ContentHash, Declaration, FieldDecl, FormDecl, FormShape, VerbDecl, Version,
};

pub(crate) fn pack(
    name: Name,
    source: &[u8],
    verbs: Vec<VerbDecl>,
    forms: Vec<FormDecl>,
) -> Declaration {
    let mut pack = Declaration::new(name, Version::new(1, 0, 0));
    pack.body = BodyForm::Sandboxed {
        code: ContentHash::of(source),
    };
    pack.verbs = verbs;
    pack.forms = forms;
    pack
}

pub(crate) fn field(name: &str, shape: FormShape) -> FieldDecl {
    FieldDecl {
        name: name.into(),
        shape,
    }
}

pub(crate) fn record(name: Name, fields: Vec<FieldDecl>) -> FormDecl {
    FormDecl {
        name,
        shape: FormShape::Record(fields),
    }
}
