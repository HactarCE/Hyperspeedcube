use std::borrow::Cow;
use std::collections::HashMap;
use std::fmt;

use itertools::Itertools;

mod checkboxes;
mod expr;
mod rule;
mod style_mask;

pub use checkboxes::*;
pub use expr::*;
pub use rule::*;
pub use style_mask::*;

use crate::{PieceStyle, PresetRef, PresetTombstone, PresetsList};

#[derive(Debug, Default, Clone, PartialEq, Eq, Hash)]
pub struct FilterPresetName {
    pub seq: Option<String>,
    pub preset: String,
}
impl FilterPresetName {
    pub fn new(preset: String) -> Self {
        Self { seq: None, preset }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct FilterPresetRef {
    pub seq: Option<PresetRef>,
    pub preset: PresetRef,
}
impl fmt::Display for FilterPresetRef {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if let Some(seq) = &self.seq {
            write!(f, "{} ~ ", seq.raw_name())?;
        }
        write!(f, "{}", self.preset.raw_name())?;
        Ok(())
    }
}
impl FilterPresetRef {
    pub fn name(&self) -> FilterPresetName {
        FilterPresetName {
            seq: self.seq.as_ref().map(|r| r.raw_name()),
            preset: self.preset.raw_name(),
        }
    }
}

#[derive(Debug, Default, hyperkdl_derive::NodeContents)]
#[kdl(default, field_default = child)]
pub struct PuzzleFilterPreferences {
    pub presets: PresetsList<FilterPreset>,
    pub sequences: PresetsList<PresetsList<FilterSeqPreset>>,
}
impl PuzzleFilterPreferences {
    pub(crate) fn link_style_refs(&mut self, styles: &PresetsList<PieceStyle>) {
        for p in &mut self.presets.iter_all_values_mut() {
            p.link_style_refs(styles);
        }
        for seq in &mut self.sequences.iter_all_values_mut() {
            for p in seq.iter_all_values_mut() {
                p.inner.link_style_refs(styles);
            }
        }
    }

    /// Returns whether a filter preset exists with the given name.
    pub fn has_preset(&self, name: &FilterPresetName) -> bool {
        match &name.seq {
            Some(seq_name) => self
                .sequences
                .get(seq_name)
                .is_some_and(|seq| seq.value.contains_key(&name.preset)),
            None => self.presets.contains_key(&name.preset),
        }
    }

    /// Removes a filter preset. Empty sequences are kept.
    pub fn remove_preset(&mut self, name: &FilterPresetName) -> Option<FilterSeqPreset> {
        match &name.seq {
            Some(seq_name) => {
                let seq = self.sequences.get_mut(seq_name)?;
                let ret = seq.value.remove(&name.preset);

                // Remove empty sequences
                if seq.value.is_empty() {
                    self.sequences.remove(seq_name);
                }

                ret
            }
            None => self.presets.remove(&name.preset).map(FilterSeqPreset::from),
        }
    }
    /// Saves a filter preset, creating a filter sequence if necessary.
    pub fn save_preset(&mut self, name: &FilterPresetName, value: FilterSeqPreset) {
        match &name.seq {
            Some(seq_name) => {
                if !self.sequences.contains_key(seq_name) {
                    self.sequences.save_preset(seq_name, PresetsList::default());
                }
                let seq = self
                    .sequences
                    .get_mut(seq_name)
                    .expect("filter sequence vanished!");

                seq.value.save_preset(&name.preset, value);
            }
            None => self.presets.save_preset(&name.preset, value.inner),
        }
    }
    /// Renames a filter preset.
    pub fn rename_preset<'a>(
        &mut self,
        old_name: &FilterPresetName,
        new_name: impl Into<Cow<'a, str>>,
    ) {
        match &old_name.seq {
            Some(seq_name) => {
                if let Some(seq) = self.sequences.get_mut(seq_name) {
                    seq.value.rename(&old_name.preset, new_name);
                }
            }
            None => self.presets.rename(&old_name.preset, new_name),
        }
    }

    /// Returns a filter preset.
    pub fn get(&self, name: &FilterPresetName) -> Option<FilterSeqPreset> {
        match &name.seq {
            Some(seq_name) => {
                let seq = &self.sequences.get(seq_name)?.value;
                Some(seq.get(&name.preset)?.value.clone())
            }
            None => Some(FilterSeqPreset::from(
                self.presets.get(&name.preset)?.value.clone(),
            )),
        }
    }
    /// Returns a reference to a filter preset with the given name, even if one
    /// does not exist.
    pub fn new_ref(&self, name: &FilterPresetName) -> FilterPresetRef {
        match &name.seq {
            Some(seq_name) => match self.sequences.get(seq_name) {
                Some(seq) => FilterPresetRef {
                    seq: Some(seq.new_ref()),
                    preset: seq.value.new_ref(&name.preset),
                },
                None => {
                    let seq_ref = PresetRef::new_linked(seq_name);
                    let preset_ref = PresetRef::new_linked(&name.preset);

                    self.sequences.add_tombstone(
                        seq_name.to_owned(),
                        PresetTombstone {
                            dead_refs: vec![seq_ref.clone()],
                            value_tombstone: HashMap::from_iter([(
                                preset_ref.name(),
                                PresetTombstone {
                                    dead_refs: vec![preset_ref.clone()],
                                    value_tombstone: (),
                                },
                            )]),
                        },
                    );

                    FilterPresetRef {
                        seq: Some(seq_ref),
                        preset: preset_ref,
                    }
                }
            },
            None => FilterPresetRef {
                seq: None,
                preset: self.presets.new_ref(&name.preset),
            },
        }
    }

    /// Returns the fallbacks for a filter preset, as a single combined preset.
    ///
    /// Returns `None` if the preset is not in a sequence or if there are no
    /// fallback presets.
    pub fn combined_fallback_preset(&self, name: &FilterPresetName) -> Option<FilterPreset> {
        let seq = &self.sequences.get(name.seq.as_ref()?)?.value;
        let index = seq.get_index_of(&name.preset)?;
        let mut fallback_presets = (0..=index)
            .rev()
            .map_while(|i| seq.nth_user_preset(i))
            .map(|(_name, preset)| &preset.value)
            .take_while_inclusive(|p| p.include_previous)
            .map(|p| &p.inner)
            .skip(1);
        let mut ret = fallback_presets.next()?.clone();
        for p in fallback_presets {
            ret.rules.extend_from_slice(&p.rules);
            ret.fallback_style = p.fallback_style.clone();
        }
        Some(ret)
    }
    /// Returns the previous preset in the sequence, if there is one.
    pub fn prev_preset_in_seq(&self, name: &FilterPresetName) -> Option<FilterPresetRef> {
        let seq = &self.sequences.get(name.seq.as_ref()?)?;
        let index = seq.value.get_index_of(&name.preset)?;
        let (_, preset) = seq.value.nth_user_preset(index.checked_sub(1)?)?;
        Some(FilterPresetRef {
            seq: Some(seq.new_ref()),
            preset: preset.new_ref(),
        })
    }
    /// Returns the next preset in the sequence, if there is one.
    pub fn next_preset_in_seq(&self, name: &FilterPresetName) -> Option<FilterPresetRef> {
        let seq = &self.sequences.get(name.seq.as_ref()?)?;
        let index = seq.value.get_index_of(&name.preset)?;
        let (_, preset) = seq.value.nth_user_preset(index.checked_add(1)?)?;
        Some(FilterPresetRef {
            seq: Some(seq.new_ref()),
            preset: preset.new_ref(),
        })
    }

    /// Returns whether the filter preferences are empty and so do not need to
    /// be saved.
    pub(crate) fn is_default(&self) -> bool {
        let Self { presets, sequences } = self;
        presets.is_default() && sequences.is_default()
    }
}

/// Filter preset in a sequence.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct FilterSeqPreset {
    pub include_previous: bool,
    pub skip: bool,
    pub inner: FilterPreset,
}
impl hyperkdl::NodeContentsSchema for FilterSeqPreset {
    fn from_kdl_node_contents(node: &kdl::KdlNode, ctx: hyperkdl::DeserCtx<'_>) -> Option<Self> {
        KdlFilterPreset::from_kdl_node_contents(node, ctx).map(Self::from_schema)
    }

    fn to_kdl_node_with_name(&self, node_name: &str) -> kdl::KdlNode {
        self.to_schema().to_kdl_node_with_name(node_name)
    }
}
impl From<FilterPreset> for FilterSeqPreset {
    fn from(inner: FilterPreset) -> Self {
        Self {
            include_previous: false,
            skip: false,
            inner,
        }
    }
}
impl FilterSeqPreset {
    pub fn new_empty() -> Self {
        FilterPreset::new_empty().into()
    }
    pub fn new_with_single_rule(fallback_style: Option<PresetRef>) -> Self {
        FilterPreset::new_with_single_rule(fallback_style).into()
    }

    fn to_schema(&self) -> KdlFilterPreset {
        KdlFilterPreset {
            include_previous: Some(self.include_previous),
            skip: Some(self.skip),
            ..self.inner.to_schema()
        }
    }
    fn from_schema(value: KdlFilterPreset) -> Self {
        Self {
            include_previous: value.include_previous.unwrap_or(false),
            skip: value.skip.unwrap_or(false),
            inner: FilterPreset::from_schema(value),
        }
    }
}

/// Filter preset (standalone; not in a sequence).
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct FilterPreset {
    /// Filter rules, in order from highest priority to lowest priority.
    pub rules: Vec<FilterRule>,
    /// Style to apply to pieces not covered by any rule.
    pub fallback_style: Option<PresetRef>,
}
impl hyperkdl::NodeContentsSchema for FilterPreset {
    fn from_kdl_node_contents(node: &kdl::KdlNode, ctx: hyperkdl::DeserCtx<'_>) -> Option<Self> {
        KdlFilterPreset::from_kdl_node_contents(node, ctx).map(Self::from_schema)
    }

    fn to_kdl_node_with_name(&self, node_name: &str) -> kdl::KdlNode {
        self.to_schema().to_kdl_node_with_name(node_name)
    }
}
impl FilterPreset {
    pub fn new_empty() -> Self {
        Self::default()
    }
    pub fn new_with_single_rule(fallback_style: Option<PresetRef>) -> Self {
        Self {
            rules: vec![FilterRule::new()],
            fallback_style,
        }
    }

    fn to_schema(&self) -> KdlFilterPreset {
        KdlFilterPreset {
            include_previous: None,
            skip: None,
            fallback_style: self
                .fallback_style
                .as_ref()
                .map(|preset_ref| preset_ref.name()),
            rules: self.rules.iter().map(FilterRule::to_schema).collect(),
        }
    }
    fn from_schema(value: KdlFilterPreset) -> Self {
        Self {
            rules: value
                .rules
                .into_iter()
                .map(FilterRule::from_schema)
                .collect(),
            fallback_style: value.fallback_style.as_deref().map(PresetRef::new_unlinked),
        }
    }

    pub(crate) fn link_style_refs(&mut self, styles: &PresetsList<PieceStyle>) {
        for rule in &mut self.rules {
            if let Some(style_ref) = &mut rule.style {
                style_ref.link(styles);
            }
        }
    }
}

/// Struct used to serialize/deserialize [`FilterPreset`] and
/// [`FilterSeqPreset`].
#[derive(Debug, Default, hyperkdl_derive::NodeContents)]
#[kdl(field_default = property)]
pub(crate) struct KdlFilterPreset {
    /// Only used for [`FilterSeqPreset`].
    #[kdl(optional)]
    pub include_previous: Option<bool>,

    /// Only used for [`FilterSeqPreset`].
    #[kdl(optional)]
    pub skip: Option<bool>,

    #[kdl(optional)]
    pub fallback_style: Option<String>,

    #[kdl(children)]
    pub rules: Vec<KdlFilterRule>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_filter_preset_renaming() {
        let mut p = PuzzleFilterPreferences::default();
        let ab = p.new_ref(&FilterPresetName {
            seq: Some("a".to_owned()),
            preset: "b".to_owned(),
        });

        assert!(p.sequences.is_empty());
        assert!(p.presets.is_empty());
        p.save_preset(
            &FilterPresetName::new("a".to_owned()),
            FilterSeqPreset::default(),
        );
        p.rename_preset(&FilterPresetName::new("a".to_owned()), "b");
        p.rename_preset(&FilterPresetName::new("b".to_owned()), "c");
        assert_eq!(ab.seq.clone().unwrap(), "a");
        assert_eq!(ab.preset, "b");

        p.save_preset(&ab.name(), FilterSeqPreset::default());
        p.rename_preset(
            &FilterPresetName {
                seq: Some("a".to_owned()),
                preset: "b".to_owned(),
            },
            "y",
        );
        p.sequences.rename("a", "x");
        p.rename_preset(
            &FilterPresetName {
                seq: Some("x".to_owned()),
                preset: "y".to_owned(),
            },
            "z",
        );
        assert_eq!(
            ab.name(),
            FilterPresetName {
                seq: Some("x".to_owned()),
                preset: "z".to_owned()
            }
        );
    }
}
