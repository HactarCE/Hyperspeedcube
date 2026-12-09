//! Hyperpuzzle catalog functions.

use std::ops::{Deref, DerefMut};

use ecow::string::ToEcoString;
use hypuz_core::{CatalogBuilder, CatalogId, CatalogIdValue, Component};
use itertools::Itertools;

mod color_systems;
mod generators;
mod migrations;
mod puzzles;
pub mod tags;
mod twist_systems;

use crate::{Builtins, ErrorExt, EvalRequestTx, Map, Result, Span, Str, Value, ValueData};

/// Adds the built-in functions.
pub fn define_in(
    builtins: &mut Builtins<'_>,
    catalog: &CatalogBuilder,
    eval_tx: &EvalRequestTx,
) -> Result<()> {
    color_systems::define_in(builtins, catalog, eval_tx)?;
    migrations::define_in(builtins, catalog, eval_tx)?;
    puzzles::define_in(builtins, catalog, eval_tx)?;
    twist_systems::define_in(builtins, catalog, eval_tx)?;

    builtins.set_fns(hps_fns![
        /// Parses a catalog ID into its parts.
        ///
        /// Returns a map with the following keys:
        ///
        /// - `word` = base ID (e.g., `cube_ft`)
        /// - `version` = version number (e.g., `1`)
        /// - `args` = list of argument values, as numbers or strings
        /// - `subsets` = list of subset parameters as strings
        ///
        /// Throws an error if the ID is invalid.
        ///
        /// Puzzle ID arguments are left unparsed.
        fn parse_catalog_id(ctx: EvalCtx, (id, id_span): Str) -> Map {
            fn catalog_id_value_to_hps_value(value: CatalogIdValue, span: Span) -> ValueData {
                match value {
                    CatalogIdValue::Id(id_string) => id_string.to_string().into(),
                    CatalogIdValue::List(elems) => elems
                        .into_iter()
                        .map(|elem| catalog_id_value_to_hps_value(elem, span).at(span))
                        .collect_vec()
                        .into(),
                    v @ CatalogIdValue::Wildcard | v @ CatalogIdValue::Error => {
                        v.to_eco_string().into()
                    }
                }
            }

            let id = id.parse::<CatalogId>().at(id_span)?;
            let args = id.args.map(|args| {
                catalog_id_value_to_hps_value(CatalogIdValue::List(args), ctx.caller_span)
            });
            let subsets = id
                .subsets
                .into_iter()
                .map(|s| Value::new(&*s, ctx.caller_span))
                .collect_vec();

            Map::from_iter(
                [
                    ("word", ValueData::from(&*id.base.word)),
                    ("version", ValueData::from(id.base.version)),
                    ("args", ValueData::from(args)),
                    ("subsets", ValueData::from(subsets)),
                ]
                .map(|(k, v)| (k.into(), Value::new(v, ctx.caller_span))),
            )
        }
    ])?;

    Ok(())
}

/// Values exported by the Hyperpuzzlescript construction code.
#[derive(Debug, Default, Clone)]
pub struct HpsExports(pub Map);

impl<E> Component<E> for HpsExports {}

impl Deref for HpsExports {
    type Target = Map;

    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

impl DerefMut for HpsExports {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.0
    }
}

impl HpsExports {
    /// Constructs an empty exports map.
    pub fn new() -> Self {
        Self(Map::new())
    }
}
