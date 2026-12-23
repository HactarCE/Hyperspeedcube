//! User preferences.
//!
//! For a list of key names, see `VirtualKeyCode` in this file:
//! <https://github.com/rust-windowing/winit/blob/master/src/event.rs>

#![allow(missing_docs)] // too many things to document

use std::collections::BTreeMap;
use std::hash::Hash;
use std::sync::LazyLock;

use eyre::{OptionExt, eyre};
use hyperkdl::NodeContentsSchemaProxy;
use hypuz_core::notation::Str;
use hypuz_core::{PerColor, PerspectiveDim, Puzzle, Rgb};
use indexmap::IndexMap;

mod animation;
mod colors;
mod filters;
mod image_generator;
mod info;
mod interaction;
mod key;
mod layout;
// mod keybinds;
// mod mousebinds;
pub mod persist;
mod presets;
mod schema;
mod styles;
mod view;

pub use animation::*;
pub use colors::*;
pub use filters::*;
pub use image_generator::*;
pub use info::*;
pub use interaction::*;
pub use key::AnyKey;
pub use layout::*;
pub use presets::*;
pub use styles::*;
pub use view::*;

const DEFAULT_PREFS_STR: &str = include_str!("hsc2-default-prefs.kdl");
static DEFAULT_PREFS_KDL: LazyLock<kdl::KdlDocument> = LazyLock::new(|| {
    DEFAULT_PREFS_STR
        .parse()
        .expect("error parsing default prefs as KDL")
});
pub static DEFAULT_PREFS: LazyLock<Preferences> = LazyLock::new(Preferences::default);

pub const DEFAULT_VIEW_PRESET_NAME: &str = "Normal";
pub const DEFAULT_ANIMATION_PRESET_NAME: &str = "Medium";
pub const DEFAULT_LAYOUT_PRESET_NAME: &str = "Basic";
pub const DEFAULT_CUSTOM_STYLE_NAME: &str = "Hidden";

#[derive(Debug, hyperkdl_derive::Doc)]
#[kdl(default, field_default = child, postprocess = Self::postprocess)]
pub struct Preferences {
    /// Whether preferences have been modified and need to be saved.
    #[kdl(skip)]
    pub needs_save: bool,
    /// Whether preferences have been modified only very slightly and should be
    /// saved at some point.
    ///
    /// This is used for switching presets implicitly by focusing a different
    /// puzzle view.
    #[kdl(skip)]
    pub needs_save_eventually: bool,

    /// Version of the app that most recently saved the preferences.
    #[kdl(default = "unknown".to_string())]
    pub hsc_version: String,

    pub eula: bool,
    #[kdl(default = default_prefs("online_mode"))]
    pub online_mode: bool,
    #[kdl(default = default_prefs("check_for_updates"))]
    pub check_for_updates: bool,

    /// Whether to show experimental puzzles.
    pub show_experimental_puzzles: bool,

    #[kdl(postprocess = add_builtin_presets("layout"))]
    pub layout: PresetsList<UiLayout>,

    #[kdl(default = default_prefs("info"))]
    pub info: InfoPreferences,

    #[kdl(default = default_prefs("image_generator"))]
    pub image_generator: ImageGeneratorPreferences,

    #[kdl(postprocess = add_builtin_presets("animation"))]
    pub animation: PresetsList<AnimationPreferences>,
    #[kdl(default = default_prefs("interaction"))]
    pub interaction: InteractionPreferences,
    #[kdl(default = default_prefs("styles"))]
    pub styles: StylePreferences,
    #[kdl(postprocess = add_builtin_presets("filter_styles"))]
    pub filter_styles: PresetsList<PieceStyle>,

    #[kdl(postprocess = add_builtin_presets("view_2d"))]
    pub view_2d: PresetsList<ViewPreferences>,
    #[kdl(postprocess = add_builtin_presets("view_3d"))]
    pub view_3d: PresetsList<ViewPreferences>,
    #[kdl(postprocess = add_builtin_presets("view_4d"))]
    pub view_4d: PresetsList<ViewPreferences>,

    #[kdl(default = default_prefs("color_palette"))]
    pub color_palette: GlobalColorPalette,
    /// Color scheme preferences for each color system.
    pub color_schemes: ColorSchemePreferences, // defaults defined in HPS

    /// Filter preferences for each puzzle.
    #[kdl(proxy = hyperkdl::ChildrenMap<_>)]
    pub filters: BTreeMap<String, PuzzleFilterPreferences>, // defaults always empty

    // TODO: remove this when implementing keybinds
    #[kdl(skip)]
    pub keybinds: std::marker::PhantomData<AnyKey>,
}
impl Default for Preferences {
    fn default() -> Self {
        // Ignore warnings
        let (prefs, _warnings) =
            schema::deserialize(&format!("version {}", schema::latest::PREFS_FILE_VERSION))
                .expect("error constructing default prefs");
        prefs
    }
}
impl Preferences {
    /// Loads preferences from `user_config_source`. If loading fails, then an
    /// attempt is made to back up the existing preferences file, and the
    /// default preferences are returned.
    pub fn load() -> Self {
        std::sync::LazyLock::force(&DEFAULT_PREFS);

        (|| {
            let (prefs, warnings) = schema::deserialize(&persist::load()?)?;
            for w in warnings {
                log::warn!("{w}");
            }
            eyre::Ok(prefs)
        })()
        .unwrap_or_else(|e| {
            log::warn!("error loading preferences: {e}");
            persist::backup_prefs_file();
            Self::default()
        })
    }

    pub fn save(&mut self, app_version: Option<&str>) {
        self.needs_save = false;
        self.needs_save_eventually = false;
        self.hsc_version = app_version.unwrap_or("unknown").to_owned();
        self.remove_empty_data();
        let (tx, _join_handle) = &*persist::PREFS_SAVE_THREAD;
        if let Err(e) = tx.send(persist::PrefsSaveCommand::Save(self.serialize())) {
            log::error!("Error saving preferences: {e}");
        }
    }
    pub fn block_on_final_save(&mut self) {
        // IIFE to mimic try_block
        let result = (|| -> eyre::Result<()> {
            let (tx, join_handle) = &*persist::PREFS_SAVE_THREAD;
            tx.send(persist::PrefsSaveCommand::Quit)?;
            let join_handle = join_handle
                .lock()
                .take()
                .ok_or_eyre("no thread join handle")?;
            join_handle.join().map_err(|e| eyre!("{e:?}"))?;
            Ok(())
        })();
        if let Err(e) = result {
            log::error!("Error waiting for preferences saving: {e}");
        }
    }

    pub fn perspective_view_presets(&self, dim: PerspectiveDim) -> &PresetsList<ViewPreferences> {
        match dim {
            PerspectiveDim::Dim2D => &self.view_2d,
            PerspectiveDim::Dim3D => &self.view_3d,
            PerspectiveDim::Dim4D => &self.view_4d,
        }
    }
    pub fn perspective_view_presets_mut(
        &mut self,
        dim: PerspectiveDim,
    ) -> &mut PresetsList<ViewPreferences> {
        match dim {
            PerspectiveDim::Dim2D => &mut self.view_2d,
            PerspectiveDim::Dim3D => &mut self.view_3d,
            PerspectiveDim::Dim4D => &mut self.view_4d,
        }
    }

    pub fn filters_mut(&mut self, puzzle: &Puzzle) -> &mut PuzzleFilterPreferences {
        self.filters.entry(puzzle.meta.id.to_string()).or_default()
    }

    pub fn background_color(&self, dark_mode: bool) -> Rgb {
        match dark_mode {
            true => self.styles.dark_background_color,
            false => self.styles.light_background_color,
        }
    }

    pub fn first_custom_style(&self) -> Option<PresetRef> {
        Some(self.filter_styles.user_presets().next()?.new_ref())
    }
    pub fn base_style(&self, style_ref: &Option<PresetRef>) -> PieceStyle {
        style_ref
            .as_ref()
            .and_then(|p| self.filter_styles.get(&p.name()))
            .map(|preset| preset.value)
            .unwrap_or(self.styles.basic)
    }

    fn postprocess(
        self,
        _span: hyperkdl::miette::SourceSpan,
        _ctx: hyperkdl::DeserCtx<'_>,
    ) -> Option<Self> {
        Some(self.postprocessed())
    }
    fn postprocessed(mut self) -> Self {
        for puzzle_filter_prefs in self.filters.values_mut() {
            puzzle_filter_prefs.link_style_refs(&self.filter_styles);
        }
        self
    }

    fn remove_empty_data(&mut self) {
        self.filters.retain(|_k, v| !v.is_default());
    }

    pub fn color_system_ids(&self) -> impl Iterator<Item = String> {
        self.color_schemes.0.keys().cloned()
    }

    pub fn puzzle_ids(&self) -> impl Iterator<Item = String> {
        self.filters.keys().cloned()
    }

    /// Migrates catalog IDs throughout the preferences.
    ///
    /// - `migrate_puzzle_id` takes an old puzzle ID and returns the new puzzle
    ///   ID.
    /// - `migrate_color_system_id` takes an old color system ID and returns the
    ///   new color system ID.
    /// - `migrate_color_name_from_puzzle` takes an old puzzle ID and a color
    ///   name and returns the new color name.
    /// - `migrate_color_name_from_color_system` takes an old color system ID
    ///   and a color name and returns the new color name.
    /// - `migrate_piece_type_name_in_puzzle` takes an old puzzle ID and a piece
    ///   type name and returns the new piece type name.
    ///
    /// Color and piece type names are only migrated if the ID changed. This
    /// should happen because changing the color or piece type names should
    /// trigger a version bump.
    ///
    /// All callbacks may return `None` in case of error.
    pub fn migrate_ids<'a>(
        &mut self,
        migrate_puzzle_id: impl Fn(&str) -> Option<String>,
        migrate_color_system_id: impl Fn(&str) -> Option<String>,
        color_names_in_color_system: impl Fn(&str) -> Option<&'a PerColor<Str>>,
        migrate_color_name_from_puzzle: impl Fn(&str, &str) -> Option<Str>,
        migrate_color_name_from_color_system: impl Fn(&str, &str) -> Option<Str>,
        migrate_piece_type_name_in_puzzle: impl Fn(&str, &str) -> Option<Str>,
    ) {
        // Migrate color schemes.
        self.color_schemes.0 = std::mem::take(&mut self.color_schemes.0)
            .into_iter()
            .map(|(old_id, mut color_system_prefs)| {
                let Some(new_id) = migrate_color_system_id(&old_id) else {
                    return (old_id, color_system_prefs);
                };
                if new_id != old_id {
                    let new_color_names = color_names_in_color_system(&new_id);
                    color_system_prefs.migrate(new_color_names, |c| {
                        migrate_color_name_from_color_system(&old_id, &c)
                    });
                }
                (new_id, color_system_prefs)
            })
            .collect();

        // Migrate filter presets.
        self.filters = std::mem::take(&mut self.filters)
            .into_iter()
            .map(|(old_id, mut filter_prefs)| {
                let Some(new_id) = migrate_puzzle_id(&old_id) else {
                    return (old_id, filter_prefs);
                };
                let presets = std::iter::chain(
                    filter_prefs
                        .presets
                        .user_presets_mut()
                        .map(|preset| &mut preset.value),
                    filter_prefs
                        .sequences
                        .user_presets_mut()
                        .flat_map(|seq| seq.value.user_presets_mut())
                        .map(|seq_preset| &mut seq_preset.value.inner),
                );
                for preset in presets {
                    for rule in &mut preset.rules {
                        rule.expr = FilterExpr::migrate(
                            &rule.expr,
                            |c| migrate_color_name_from_puzzle(&old_id, c),
                            |t| migrate_piece_type_name_in_puzzle(&old_id, t),
                        );
                    }
                }
                (new_id, filter_prefs)
            })
            .collect();

        self.needs_save = true;
    }
}

/// Modifies `map` to ensure that it contains exactly the keys in
/// `expected_keys`, in the same order.
///
/// Entries are reordered, deleted, or added (using `V::default()`) as
/// needed.
///
/// Returns `true` if `map` was modified.
pub fn enforce_map_keys<'a, K, V, Q>(
    map: &mut IndexMap<K, V>,
    expected_keys: impl Clone + IntoIterator<Item = &'a Q>,
) -> bool
where
    K: Hash + Eq + Clone + PartialEq<Q>,
    Q: 'a + Clone + Into<K>,
    V: Default,
{
    enforce_map_keys_with(map, expected_keys, |_key| V::default())
}

/// Same as [`enforce_map_keys()`], but using a custom function instead of
/// `V::default()`.
pub fn enforce_map_keys_with<'a, K, V, Q>(
    map: &mut IndexMap<K, V>,
    expected_keys: impl Clone + IntoIterator<Item = &'a Q>,
    mut default: impl FnMut(&K) -> V,
) -> bool
where
    K: Hash + Eq + Clone + PartialEq<Q>,
    Q: 'a + Clone + Into<K>,
{
    if !itertools::equal(map.keys(), expected_keys.clone()) {
        *map = expected_keys
            .into_iter()
            .map(|q| {
                let key: K = q.clone().into();
                let value = map.swap_remove(&key).unwrap_or_else(|| default(&key));
                (key, value)
            })
            .collect();
        true
    } else {
        false
    }
}

/// Returns the value at the given `.`-separated path from the default
/// preferences.
///
/// Panics if unable to deserialize the default prefs to the target type.
fn default_prefs<T: Default + hyperkdl::NodeContentsSchema>(kdl_path: &str) -> T {
    default_prefs_with_proxy::<T, hyperkdl::TrivialProxy>(kdl_path)
}

/// Same as [`default_prefs()`] but with a custom proxy type.
///
/// Panics if unable to deserialize the default prefs to the target type.
fn default_prefs_with_proxy<T: Default, P: NodeContentsSchemaProxy<T>>(kdl_path: &str) -> T {
    let mut keys = kdl_path.split('.');
    if let Some(init) = DEFAULT_PREFS_KDL.get(keys.next().unwrap_or(""))
        && let Some(node) = keys.try_fold(init, |node, key| node.children()?.get(key))
    {
        let mut warnings = vec![];
        let ret = P::proxy_from_kdl_node_contents(node, hyperkdl::DeserCtx::new(&mut warnings));
        if !warnings.is_empty() {
            for w in warnings {
                log::warn!("{w}");
            }
            panic!("got warnings while deserializing {kdl_path:?} in default prefs");
        }
        ret.unwrap_or_else(|| panic!("error deserializing {kdl_path:?} in default prefs"))
    } else {
        panic!("missing path {kdl_path:?} in default prefs");
    }
}

fn add_builtin_presets<T: Clone + PresetData + hyperkdl::NodeContentsSchema>(
    kdl_path: &str,
) -> impl Fn(
    PresetsList<T>,
    hyperkdl::miette::SourceSpan,
    hyperkdl::DeserCtx<'_>,
) -> Option<PresetsList<T>> {
    move |mut presets_list, _span, _ctx| {
        presets_list.set_builtin_presets_from_default_prefs(kdl_path);
        Some(presets_list)
    }
}

fn enforce_builtin_map_keys<V: Clone, VP>(map: &mut IndexMap<String, V>, kdl_path: &str)
where
    VP: hyperkdl::NodeContentsSchemaProxy<V>,
{
    let mut ret = default_prefs_with_proxy::<
        IndexMap<String, V>,
        hyperkdl::ChildrenMap<IndexMap<String, V>, VP>,
    >(kdl_path);
    for (k, v) in std::mem::take(map) {
        if let indexmap::map::Entry::Occupied(mut entry) = ret.entry(k) {
            entry.insert(v);
        }
    }
    *map = ret;
}

fn postprocess_enforce_builtin_map_keys_with_proxy<V: Clone, VP>(
    kdl_path: &str,
) -> impl Fn(
    IndexMap<String, V>,
    hyperkdl::miette::SourceSpan,
    hyperkdl::DeserCtx<'_>,
) -> Option<IndexMap<String, V>>
where
    VP: hyperkdl::NodeContentsSchemaProxy<V>,
{
    move |mut map, _span, _ctx| {
        enforce_builtin_map_keys::<V, VP>(&mut map, kdl_path);
        Some(map)
    }
}

fn postprocess_enforce_builtin_map_keys<V: Clone + hyperkdl::NodeContentsSchema>(
    kdl_path: &str,
) -> impl Fn(
    IndexMap<String, V>,
    hyperkdl::miette::SourceSpan,
    hyperkdl::DeserCtx<'_>,
) -> Option<IndexMap<String, V>> {
    postprocess_enforce_builtin_map_keys_with_proxy::<V, hyperkdl::TrivialProxy>(kdl_path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_enforce_map_keys() {
        type Map = IndexMap<&'static str, i32>;

        let a = ("a", 10);
        let b = ("b", 20);
        let c = ("c", 30);
        let d = ("d", 40);
        let e = ("e", 50);

        let mut map = Map::from_iter([a, b, c, d, e]);

        assert!(!enforce_map_keys(&mut map, &["a", "b", "c", "d", "e"]));
        assert_eq!(map, Map::from_iter([a, b, c, d, e]));

        assert!(enforce_map_keys(&mut map, &["b", "d", "z", "c"]));
        assert_eq!(map, Map::from_iter([b, d, ("z", 0), c]));

        assert!(enforce_map_keys(&mut map, &["b", "z", "d", "c"]));
        assert_eq!(map, Map::from_iter([b, ("z", 0), d, c]));

        let empty: [&str; 0] = [];
        assert!(enforce_map_keys(&mut map, &empty));
        assert_eq!(map, Map::new());

        assert!(!enforce_map_keys(&mut map, &empty));
        assert_eq!(map, Map::new());
    }

    #[test]
    fn test_prefs_deserialize_from_defaults() {
        let prefs = Preferences::default();
        assert!(prefs.color_palette.has(&hypuz_core::PaletteColor::Single {
            name: "White".to_owned(),
        }));
    }
}
