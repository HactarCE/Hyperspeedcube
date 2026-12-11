//! Euclidean puzzle simulation backend and Hyperpuzzlescript API for
//! Hyperspeedcube.

use std::sync::Arc;

use ecow::eco_format;
use eyre::{OptionExt, Result, bail};
use hypergroup::{CoxeterMatrix, IsometryGroup};
use hypermath::pga::Motor;
use hypermath::prelude::*;
use hyperpuzzlescript::Str;
use hypuz_core::catalog::VersionedCatalogWord;
use hypuz_core::group::GroupElementId;
use hypuz_core::prelude::*;

mod anim;
mod builder;
mod components;
mod cut_distances;
mod geom;
mod geometry;
pub mod hps;
mod layer_map;
mod layers;
mod named_point;
mod placeholder;
mod spec;
mod stabilizer_family;
mod state;
mod twist_key;
mod twist_system;
mod vantage_group;

pub use anim::NdEuclidPuzzleAnimation;
use builder::{ColorSystemDisjointUnion, PuzzleProduct, SurfaceData, TwistSystemProduct};
pub use components::{
    NdEuclidAxisVectors, NdEuclidViewOffset, PgaMotorToNearestTwist, TwistToPgaMotor,
};
pub use cut_distances::CutDistances;
pub use geom::NdEuclidPuzzleGeometry;
use itertools::Itertools;
use layer_map::{IntersectedLayers, LayerMap};
pub use layers::{LayerDepths, PuzzleLayerDepths};
pub use named_point::{NamedPoint, NamedPointSet, PerNamedPoint};
pub use placeholder::PLACEHOLDER_PUZZLE;
pub use spec::*;
pub use stabilizer_family::StabilizerFamily;
pub use state::{NdEuclidPuzzleStateRenderData, ProductPuzzleState};
pub use twist_key::TwistKey;
pub use twist_system::{
    AxisOrbitJumbleData, JumbleStop, JumbleStopInfo, JumbleTransform, PerJumbleStop,
    SymmetricTwistSystemAxisOrbit, SymmetricTwistSystemComponent, UniqueMinimalClockwiseGenerator,
};
pub use vantage_group::{
    NdEuclidRelativeAxis, NdEuclidRelativeTwist, NdEuclidVantageGroup, NdEuclidVantageGroupElement,
    PerReferenceVector, ReferenceVector,
};

/// Prelude of common imports.
pub mod prelude {
    pub use crate::{NdEuclidPuzzleAnimation, NdEuclidPuzzleGeometry};
}

/// Returns the ID of the product puzzle and twist system generators.
pub fn product_base_id() -> VersionedCatalogWord {
    "product@1".parse().expect("bad catalog ID")
}

/// Returns the ID of the disjoint union color system generator.
pub fn disjoint_union_base_id() -> VersionedCatalogWord {
    "sum@1".parse().expect("bad catalog ID")
}

hypuz_util::typed_index_struct! {
    /// ID of an orbit of axes under twist system symmetry.
    pub struct AxisOrbit(u16);
}

/// List containing a value per axis orbit.
pub type PerAxisOrbit<T> = TiVec<AxisOrbit, T>;

fn product_id<'a>(mut factor_ids: impl ExactSizeIterator<Item = &'a CatalogId>) -> CatalogId {
    if factor_ids.len() == 1 {
        return factor_ids.next().expect("bad iterator len").clone();
    }
    CatalogId::new(
        product_base_id(),
        [CatalogIdValue::List(
            factor_ids.map(|id| id.clone().into()).collect(),
        )],
        None,
    )
}

fn disjoint_union_id<'a>(
    mut summand_ids: impl ExactSizeIterator<Item = &'a CatalogId>,
) -> CatalogId {
    if summand_ids.len() == 1 {
        return summand_ids.next().expect("bad iterator len").clone();
    }
    CatalogId::new(
        disjoint_union_base_id(),
        [CatalogIdValue::List(
            summand_ids.map(|id| id.clone().into()).collect(),
        )],
        None,
    )
}

fn product_name<'a>(factor_names: impl IntoIterator<Item = &'a String>) -> String {
    factor_names.into_iter().join(" × ")
}

fn sum_name<'a>(summand_names: impl IntoIterator<Item = &'a String>) -> String {
    summand_names.into_iter().join(" + ")
}

fn make_puzzle_tag_set(ndim: Option<i64>) -> Result<TagSet> {
    let mut tags = TagSet::new();
    tags.insert_named("doctrinaire", true.into())?;
    tags.insert_named("pseudodoctrinaire", true.into())?;
    if let Some(ndim) = ndim {
        tags.insert_named("ndim", ndim.into())?;
    }
    Ok(tags)
}

pub fn add_catalog_entries(catalog: &hypuz_core::CatalogBuilder) -> Result<()> {
    // TODO: redirect when nested; e.g., `product([product(a,b),c])` ->
    // `product([a,b,c])`
    add_puzzles_to_catalog(catalog)?;
    add_twist_systems_to_catalog(catalog)?;
    add_color_systems_to_catalog(catalog)?;
    Ok(())
}

fn add_puzzles_to_catalog(catalog: &hypuz_core::CatalogBuilder) -> Result<()> {
    let mut product_tags = TagSet::new();
    product_tags.insert_named("generator", true.into())?;
    product_tags.insert_named("doctrinaire", true.into())?;
    product_tags.insert_named("pseudodoctrinaire", true.into())?;
    product_tags.insert_named("ndim/generic", true.into())?;

    let params = vec![GeneratorParam {
        name: "Factors".to_string(),
        ty: GeneratorParamType::List(Box::new(GeneratorParamType::Puzzle {
            menu: "euclid".to_string(),
        })),
        default: CatalogIdValue::List(vec![
            "ngon_ft_shallow(5,3)".parse().unwrap(),
            "line(3)".parse().unwrap(),
        ]),
    }];

    // let rot: CatalogWord = ROT_ID.parse().expect("bad subset ID");
    // let refle: CatalogWord = REFLE_ID.parse().expect("bad subset ID");
    // let subset_param = GeneratorSubsetParam {
    //     options: vec![
    //         GeneratorSubsetParamValue {
    //             id: rot.clone(),
    //             name_prefix: ROT_NAME_PREFIX.to_string(),
    //         },
    //         GeneratorSubsetParamValue {
    //             id: refle.clone(),
    //             name_prefix: REFLE_NAME_PREFIX.to_string(),
    //         },
    //     ],
    //     default: Some(rot),
    //     maximal: Some(refle),
    // };

    catalog.add::<PuzzleListEntry>(Arc::new(Generator {
        id: product_base_id(),
        params: params.clone(),
        subset_params: vec![],
        validation: GeneratorParamValidation { allow_empty: true },
        generate: Box::new(move |build_ctx| {
            if build_ctx.id().args().is_empty() {
                Ok(Arc::new(PuzzleListEntry {
                    id: build_ctx.id().clone(),
                    version: None,
                    name: "Product".to_string(),
                    aliases: vec![],
                    tags: product_tags.clone(),
                })
                .into())
            } else {
                let factors = build_ctx
                    .build_list_blocking::<PuzzleListEntry>(&build_ctx.id().args()[0])?
                    .into_iter()
                    .map(|factor| factor.object)
                    .collect_vec();

                Ok(Arc::new(PuzzleListEntry {
                    id: build_ctx.id().clone(),
                    version: None,
                    name: factors.iter().map(|f| &f.name).join(" × "),
                    aliases: vec![],
                    tags: make_puzzle_tag_set(
                        factors.iter().map(|factor| factor.tags.ndim()).sum(),
                    )?,
                })
                .into())
            }
        }),
    }))?;

    catalog.add::<PuzzleProduct>(Arc::new(Generator {
        id: product_base_id(),
        params: params.clone(),
        subset_params: vec![],
        validation: GeneratorParamValidation { allow_empty: false },
        generate: Box::new(|build_ctx| {
            let factors: Vec<_> = build_ctx
                .build_list_blocking::<PuzzleProduct>(&build_ctx.id().args()[0])?
                .into_iter()
                .map(|factor| {
                    if !factor.migrations.is_empty() {
                        bail!(
                            "twist migrations for product puzzle factors are not yet implemented"
                        );
                    } else {
                        Ok(factor.object)
                    }
                })
                .try_collect()?;
            let computed_id = product_id(factors.iter().map(|f| f.id()));
            if computed_id != *build_ctx.id() {
                // Redirect so that the result is saved in the cache entry for
                // the canonical ID.
                return build_ctx.build_blocking(&computed_id);
            }
            factors
                .into_iter()
                .try_fold(PuzzleProduct::direct_product_identity(), |a, b| {
                    a.direct_product(&b)
                })
                .map(|product| Arc::new(product).into())
        }),
    }))?;

    catalog.add::<Puzzle>(Arc::new(Generator {
        id: product_base_id(),
        params: params.clone(),
        subset_params: vec![],
        validation: GeneratorParamValidation { allow_empty: false },
        generate: Box::new(build_product_puzzle_impl),
    }))?;

    catalog.add_to_puzzle_list(&CatalogId::new(product_base_id(), vec![], None));

    Ok(())
}

fn build_product_puzzle_impl(build_ctx: BuildCtx) -> Result<MigratedCatalogObject<Puzzle>> {
    let meta = build_ctx
        .build_blocking::<PuzzleListEntry>(build_ctx.id())?
        .object;

    let MigratedCatalogObject {
        object: puzzle_product,
        migrations,
    } = build_ctx.build_blocking::<PuzzleProduct>(build_ctx.id())?;

    let colors = match puzzle_product.colors_id() {
        Some(colors_id) => build_ctx.build_blocking::<ColorSystem>(&colors_id)?.object,
        None => puzzle_product.build_ad_hoc_color_system()?,
    };
    let twists = match puzzle_product.twists_id() {
        Some(twists_id) => build_ctx.build_blocking::<TwistSystem>(&twists_id)?.object,
        None => TwistSystemProduct::new_empty(puzzle_product.ndim())
            .build(&build_ctx, &mut build_ctx.warn_fn())?
            .into(),
    };
    let puzzle =
        puzzle_product.build(&build_ctx, meta, colors, twists, &mut build_ctx.warn_fn())?;

    Ok(MigratedCatalogObject {
        object: puzzle,
        migrations,
    })
}

fn add_twist_systems_to_catalog(catalog: &hypuz_core::CatalogBuilder) -> Result<()> {
    let params = vec![GeneratorParam {
        name: "Factors".to_string(),
        ty: GeneratorParamType::List(Box::new(GeneratorParamType::Id {
            ty: TwistSystemProduct::catalog_type_name(),
        })),
        default: CatalogIdValue::List(vec![]),
    }];

    catalog.add::<TwistSystemProduct>(Arc::new(Generator {
        id: product_base_id(),
        params: params.clone(),
        subset_params: vec![],
        validation: GeneratorParamValidation { allow_empty: false },
        generate: Box::new(|build_ctx| {
            build_ctx
                .build_list_blocking::<TwistSystemProduct>(&build_ctx.id().args()[0])?
                .into_iter()
                .map(|migrated_obj| migrated_obj.object)
                .try_fold(TwistSystemProduct::direct_product_identity(), |a, b| {
                    a.direct_product(&b)
                })
                .map(|product| Arc::new(product).into())
        }),
    }))?;

    catalog.add::<TwistSystem>(Arc::new(Generator {
        id: product_base_id(),
        params: params.clone(),
        subset_params: vec![],
        validation: GeneratorParamValidation { allow_empty: false },
        generate: Box::new(|build_ctx| {
            Ok(build_ctx
                .build_blocking::<TwistSystemProduct>(build_ctx.id())?
                .object
                .build(&build_ctx, &mut build_ctx.warn_fn())?
                .into())
        }),
    }))?;

    catalog.add::<TwistSystemProduct>(Arc::new(Generator {
        id: "empty@1".parse().expect("bad catalog ID"),
        params: vec![GeneratorParam {
            name: "Dimensions".to_string(),
            ty: GeneratorParamType::Int { min: 1, max: 8 },
            default: "1".parse().expect("bad param default"),
        }],
        subset_params: vec![],
        validation: GeneratorParamValidation { allow_empty: false },
        generate: Box::new(|build_ctx| {
            Ok(Arc::new(TwistSystemProduct::new_factor(
                &FactorTwistSystemSpec {
                    id: build_ctx.id().clone(),
                    name: "Empty".to_string(),
                    ndim: build_ctx.id().args()[0].to_int()?.try_into()?,
                    symmetry: IsometryGroup::trivial(),
                    coxeter_matrix: Some(CoxeterMatrix::trivial()),
                    axis_orbits: vec![],
                    named_point_orbits: vec![],
                    named_point_set_orbits: vec![],
                    stabilizer_twist_orbits: vec![],
                    jumble_moves: vec![],
                    jumble_stops: vec![],
                },
                &mut build_ctx.warn_fn(),
            )?)
            .into())
        }),
    }))?;

    Ok(())
}

fn add_color_systems_to_catalog(catalog: &hypuz_core::CatalogBuilder) -> Result<()> {
    let params = vec![GeneratorParam {
        name: "Terms".to_string(),
        ty: GeneratorParamType::List(Box::new(GeneratorParamType::Id {
            ty: ColorSystem::catalog_type_name(),
        })),
        default: CatalogIdValue::List(vec![]),
    }];

    catalog.add::<ColorSystem>(Arc::new(Generator {
        id: disjoint_union_base_id(),
        params,
        subset_params: vec![],
        validation: GeneratorParamValidation { allow_empty: false },
        generate: Box::new(|build_ctx| {
            Ok(build_ctx
                .build_list_blocking::<ColorSystem>(&build_ctx.id().args()[0])?
                .into_iter()
                .map(|migrated_obj| migrated_obj.object)
                .try_fold(
                    ColorSystemDisjointUnion::disjoint_union_identity(),
                    |a, b| a.disjoint_union(&ColorSystemDisjointUnion::from_factor_color_system(b)),
                )?
                .build()?
                .into())
        }),
    }))?;

    Ok(())
}

#[derive(Debug, Clone)]
struct Attitude {
    jumble_offset: Option<Motor>,
    element: GroupElementId,
}

impl Default for Attitude {
    fn default() -> Self {
        Self::from(GroupElementId::IDENTITY)
    }
}

impl From<GroupElementId> for Attitude {
    fn from(value: GroupElementId) -> Self {
        Self {
            jumble_offset: None,
            element: value,
        }
    }
}

impl Attitude {
    fn compose(&self, other: &Self, group: &hypergroup::IsometryGroup) -> Self {
        let j1 = self.jumble_offset.as_ref();
        let j2 = other.jumble_offset.as_ref();

        // j1 e1 j2 e2
        // = (j1 (e1 j2 e1')) (e1 e2)
        let mut jumble_offset = hypermath::util::merge_options(
            j1.cloned(),
            j2.map(|j| group.motor(self.element).transform(j)),
            |a, b| a * b,
        );
        let mut element = group.compose(self.element, other.element);
        if let Some(j) = &jumble_offset
            && let Some(unjumbled) = group.element_from_motor(j)
        {
            // simplify!
            jumble_offset = None;
            element = group.compose(unjumbled, element);
        }
        Self {
            jumble_offset,
            element,
        }
    }

    fn motor(&self, group: &hypergroup::IsometryGroup) -> Motor {
        match &self.jumble_offset {
            Some(j) => j * group.motor(self.element),
            None => group.motor(self.element),
        }
    }

    fn inverse(&self, group: &hypergroup::IsometryGroup) -> Self {
        // (j1 e1)'
        // = e1' j1'
        // = (e1' j1' e1) e1'
        Self {
            jumble_offset: self
                .jumble_offset
                .as_ref()
                .map(|j| group.motor(self.element).reverse().transform(&j.reverse())),
            element: group.inverse(self.element),
        }
    }
}

fn named_point_autonames() -> impl Iterator<Item = Str> {
    (0..)
        .map(hypuz_notation::family::SequentialUppercaseName)
        .map(|name| eco_format!("ZZ{name}"))
}

fn lift_vector_by_ndim<V: FromIterator<Float>>(
    v: impl VectorRef,
    ndim_below: u8,
    v_ndim: u8,
    ndim_above: u8,
) -> V {
    let below = std::iter::repeat_n(0.0, ndim_below as usize);
    let above = std::iter::repeat_n(0.0, ndim_above as usize);
    itertools::chain!(below.clone(), v.iter_ndim(v_ndim), above.clone()).collect()
}

fn lift_hyperplane_by_ndim(
    h: &Hyperplane,
    ndim_below: u8,
    h_ndim: u8,
    ndim_above: u8,
) -> Result<Hyperplane> {
    let normal: Vector = lift_vector_by_ndim(h.normal(), ndim_below, h_ndim, ndim_above);
    Hyperplane::new(normal, h.distance()).ok_or_eyre("error lifting hyperplane")
}

fn shuffle_group_generators(
    group: &hypergroup::IsometryGroup,
    mut rng: impl rand::Rng,
) -> Result<hypergroup::IsometryGroup> {
    use rand::RngExt;

    const SHUFFLE_ITERATIONS: usize = 100;

    if group.generators().len() < 2 {
        return Ok(group.clone());
    }

    // TODO: use motors from original group for better numerical stability
    // TODO: add more generators, especially for polygons
    let mut generators = group.generator_motors().to_vec();
    for _ in 0..SHUFFLE_ITERATIONS {
        let i = rng.random_range(0..generators.len());
        let mut j = rng.random_range(0..generators.len() - 1);
        if j >= i {
            j += 1;
        }
        generators[i] = (&generators[i] * &generators[j])
            .canonicalize()
            .ok_or_eyre("error canonicalizing motor")?;
    }
    Ok(hypergroup::IsometryGroup::from_generators(
        group.abstract_group().label(),
        hypergroup::PerGenerator::from(generators),
    )?)
}

fn chain_cloned<'a, T: 'a + Clone, B: FromIterator<T>>(
    a: impl IntoIterator<Item = &'a T>,
    b: impl IntoIterator<Item = &'a T>,
) -> B {
    std::iter::chain(a, b).cloned().collect()
}
