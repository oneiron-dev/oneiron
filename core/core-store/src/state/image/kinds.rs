//! Stream the variable-length strings and lists of a declaration. Only the
//! fixed-size fields go through the general canonical record encoder.

use super::Image;
use crate::{KindDecl, Travel};
use core_base::fingerprint::canonical_bytes;
use core_base::register::Name;
use std::collections::BTreeMap;
use std::io::{Error, Result};

impl Image<'_> {
    pub(super) fn kinds(&mut self, kinds: Option<&BTreeMap<Name, KindDecl>>) -> Result<()> {
        match kinds {
            Some(map) => self.ordered(map.len(), || map.iter(), super::pages::name, Self::kind),
            None => self.bytes(&[0xc0]),
        }
    }

    fn kind(&mut self, name: &Name, kind: &KindDecl) -> Result<()> {
        self.text(name.as_str())?;
        self.map(field_count(kind))?;
        self.text("name")?;
        self.text(kind.name.as_str())?;
        self.fixed("shape", &kind.shape)?;
        self.text("table")?;
        self.text(kind.table.as_str())?;
        self.text("travel")?;
        self.travel(&kind.travel)?;
        self.fixed("indexed", &kind.indexed)?;
        if !kind.readers.is_undeclared() {
            self.fixed("readers", &kind.readers)?;
        }
        if !kind.goes_with.is_empty() {
            self.names("goes_with", &kind.goes_with)?;
        }
        self.text("open_form")?;
        self.text(kind.open_form.as_str())?;
        self.fixed("over_live", &kind.over_live)?;
        self.names("erased_with", &kind.erased_with)?;
        self.kind_options(kind)
    }

    fn kind_options(&mut self, kind: &KindDecl) -> Result<()> {
        if let Some(keeper) = &kind.keeper_port {
            self.text("keeper_port")?;
            self.map(2)?;
            self.text("port")?;
            self.text(keeper.port.as_str())?;
            self.text("operation")?;
            self.text(keeper.operation.as_str())?;
        }
        if !kind.written_apart.is_default() {
            self.fixed("written_apart", &kind.written_apart)?;
        }
        if let Some(layout) = &kind.document_layout {
            self.fixed("document_layout", layout)?;
        }
        if kind.frozen_versions {
            self.fixed("frozen_versions", &kind.frozen_versions)?;
        }
        self.fixed("from_own_archive", &kind.from_own_archive)?;
        if !kind.writer_admission.is_empty() {
            self.names("writer_admission", &kind.writer_admission)?;
        }
        if let Some(setting) = &kind.personal_export_setting {
            self.text("personal_export_setting")?;
            self.text(setting.as_str())?;
        }
        Ok(())
    }

    fn travel(&mut self, travel: &Travel) -> Result<()> {
        match travel {
            Travel::Travels => self.text("Travels"),
            Travel::StaysOnOneMachine { reason } => {
                self.map(1)?;
                self.text("StaysOnOneMachine")?;
                self.map(1)?;
                self.text("reason")?;
                self.text(reason)
            }
        }
    }

    fn fixed(&mut self, name: &str, value: &impl serde::Serialize) -> Result<()> {
        self.text(name)?;
        self.bytes(&canonical_bytes(value).map_err(Error::other)?)
    }

    fn names(&mut self, field: &str, names: &[Name]) -> Result<()> {
        self.text(field)?;
        self.array(names.len())?;
        for name in names {
            self.text(name.as_str())?;
        }
        Ok(())
    }
}

fn field_count(kind: &KindDecl) -> usize {
    9 + usize::from(!kind.readers.is_undeclared())
        + usize::from(!kind.goes_with.is_empty())
        + usize::from(kind.keeper_port.is_some())
        + usize::from(!kind.written_apart.is_default())
        + usize::from(kind.document_layout.is_some())
        + usize::from(kind.frozen_versions)
        + usize::from(!kind.writer_admission.is_empty())
        + usize::from(kind.personal_export_setting.is_some())
}

#[cfg(test)]
mod written_apart_image_tests {
    use crate::state::State;
    use core_base::register::Name;
    use core_rows::store::{KindDecl, Shape, WrittenApart};
    use std::collections::BTreeMap;

    #[test]
    fn streamed_image_roundtrips_written_apart_canonically() {
        let mut kinds = BTreeMap::new();
        let name = Name::new("test.both");
        kinds.insert(
            name.clone(),
            KindDecl::new(name.clone(), name.clone(), Shape::Table).both_stand(),
        );
        let state = State {
            kinds: Some(std::sync::Arc::new(kinds)),
            ..State::default()
        };
        let mut streamed = Vec::new();
        let len = state.stream_image(Some(&mut streamed)).unwrap();
        assert_eq!(len, streamed.len());
        let read_back = State::from_image(&streamed).unwrap();
        assert_eq!(
            read_back.kinds.as_ref().unwrap()[&name].written_apart,
            WrittenApart::BothStand
        );
    }
}
