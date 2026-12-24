use std::sync::Arc;

use ecow::string::ToEcoString;
use eyre::eyre;
use hypuz_core::{
    BuildCtx, CatalogBuilder, ColorMigration, ColorSystem, GeneratorParam, GeneratorParamType,
    TwistMigration, TypedCatalogIdValue, VersionedCatalogWord,
};
use itertools::Itertools;

use crate::engine::HpsRedirect;
use crate::{
    BUILTIN_SPAN, Builtins, ErrorExt, EvalRequestTx, FnValue, Map, Result, Scope, Spanned, Type,
    Value, ValueData,
};

/// Adds the built-in functions.
pub fn define_in(
    builtins: &mut Builtins<'_>,
    catalog: &CatalogBuilder,
    eval_tx: &EvalRequestTx,
) -> Result<()> {
    let cat = catalog.clone();
    let tx = eval_tx.clone();
    builtins.set_fns(hps_fns![
        /// Adds a migration from an old puzzle ID to a new puzzle ID.
        ///
        /// The ID pattern is like a catalog ID, except that `*` wildcards match
        /// any ID value. For example, `product([ngon(*),*])` matches any
        /// product of an `ngon` with another color system.
        ///
        /// `migrate_id_fn` is a function that takes the parameter values as
        /// arguments and returns the new ID as a string.
        ///
        /// ## Move migration
        ///
        /// `migrate_move_fn` is a function that takes a map as an argument. The
        /// map has the following keys:
        ///
        /// - `rotation` — `bool` indicating whether the move is a rotation
        ///   (`@`)
        /// - `invert_layers` — `bool` indicating whether the layers mask is
        ///   inverted using `~` (always `false` for a rotation)
        /// - `layers` — `Null | List[List[Int]]` of layer ranges, where each
        ///   layer
        ///   range is represented as a list of two integers (always `null` for
        ///   a rotation; sometimes `null` for a twist)
        /// - `family` — `Str`, which may be empty for a rotation
        /// - `constraints` — `Null | List[List[Str]]` of constraints, where
        ///   each constraint is represented as a list of one or three strings
        ///   (see example below)
        /// - `multiplier` — `Int`
        ///
        /// The function must return a map in the same format, but for the
        /// migrated puzzle.
        ///
        /// ### Examples
        ///
        /// The twist `IUR` is represented as the following map:
        ///
        /// ```hps
        /// #{
        ///     rotation: false,
        ///     invert_layers: false,
        ///     layers: null,
        ///     family: "IUR",
        ///     constraints: null,
        /// }
        /// ```
        ///
        /// The twist `~{1,3..-2}A{B->C,D<>E,F}3'` is represented as the
        /// following map:
        ///
        /// ```hps
        /// #{
        ///     rotation: false,
        ///     invert_layers: true,
        ///     layers: [[1, 1], [3, -2]],
        ///     family: "A",
        ///     constraints: [
        ///         ["B", "->", "C"],
        ///         ["D", "<>", "E"],
        ///         ["F"],
        ///     ],
        ///     multiplier: -3,
        /// }
        /// ```
        #[kwargs(
            (engine, engine_span): String,
            // TODO: add subset params
            migrate_move_fn: Option<Spanned<Arc<FnValue>>>,
        )]
        fn add_puzzle_migration(
            ctx: EvalCtx,
            id: Spanned<String>,
            param_types: Vec<Spanned<Type>>,
            migrate_id_fn: Spanned<Arc<FnValue>>,
        ) -> () {
            let engine = ctx.runtime.puzzle_engine_callback(&engine, engine_span)?;
            let hps_redirect = hps_redirect_from_args(&tx, id, param_types, migrate_id_fn)?;

            let tx = tx.clone();
            let make_opt_twist_migration = move |build_ctx: &BuildCtx| -> Option<TwistMigration> {
                let (twist_migration_fn, twist_migration_fn_span) = migrate_move_fn.clone()?;
                let tx = tx.clone();

                let mut scope = Scope::default();
                scope.special.id = Some(build_ctx.id().to_eco_string());
                let scope = Arc::new(scope);

                let migrate_notation_str =
                    move |twist_notation_string: String| -> eyre::Result<String> {
                        let twist_migration_fn = Arc::clone(&twist_migration_fn);
                        tx.eval_blocking(Arc::clone(&scope), move |ctx| {
                            let mut call_hps_migration_fn = |input: ValueData| {
                                twist_migration_fn.call(
                                    twist_migration_fn_span,
                                    ctx,
                                    vec![input.at(BUILTIN_SPAN)],
                                    Map::new(),
                                )
                            };

                            let migrate_node = |node: hypuz_notation::Node| match node {
                                hypuz_notation::Node::Rotation(rot) => Ok(Some(
                                    call_hps_migration_fn(rot.into())?
                                        .to::<hypuz_notation::Rotation>()?
                                        .to_string(),
                                )),
                                hypuz_notation::Node::Move(mv) => Ok(Some(
                                    call_hps_migration_fn(mv.into())?
                                        .to::<hypuz_notation::Move>()?
                                        .to_string(),
                                )),
                                _ => Ok(None),
                            };

                            TwistMigration::try_migrate_notation_by_leaf(
                                &twist_notation_string,
                                migrate_node,
                            )
                            .map_err(|e| {
                                ctx.runtime.report_diagnostic(e);
                                eyre!("error executing twist migration; see HPS logs")
                            })
                        })?
                    };
                Some(TwistMigration {
                    migrate_notation_str: Arc::new(migrate_notation_str),
                })
            };

            engine
                .add_redirects(&cat, hps_redirect, Some(Arc::new(make_opt_twist_migration)))
                .map_err(|e| e.to_full_diagnostic(ctx.caller_span))?;
        }
    ])?;

    let cat = catalog.clone();
    let tx = eval_tx.clone();
    builtins.set_fns(hps_fns![
        /// Adds a migration from an old color system ID to a new color system
        /// ID.
        ///
        /// The ID pattern is like a catalog ID, except that `*` wildcards match
        /// any ID value. For example, `product([ngon(*),*])` matches any
        /// product of an `ngon` with another color system.
        ///
        /// `migrate_id_fn` is a function that takes the parameter values as
        /// arguments and returns the new ID as a string.
        ///
        /// ## Color migration
        ///
        /// `migrate_color_fn` is a function that takes a string (color name) as
        /// an argument and returns a string representing the same color for the
        /// migrated puzzle.
        #[kwargs(
            migrate_color_fn: Option<Spanned<Arc<FnValue>>>,
        )]
        fn add_color_system_migration(
            ctx: EvalCtx,
            id: Spanned<String>,
            param_types: Vec<Spanned<Type>>,
            migrate_id_fn: Spanned<Arc<FnValue>>,
        ) -> () {
            let hps_redirect = hps_redirect_from_args(&tx, id, param_types, migrate_id_fn)?;

            let tx = tx.clone();
            let make_opt_color_migration = move |build_ctx: &BuildCtx| -> Option<ColorMigration> {
                let (color_migration_fn, color_migration_fn_span) = migrate_color_fn.clone()?;
                let tx = tx.clone();

                let mut scope = Scope::default();
                scope.special.id = Some(build_ctx.id().to_eco_string());
                let scope = Arc::new(scope);

                let migrate_color = move |color_name: String| -> eyre::Result<String> {
                    let color_migration_fn = Arc::clone(&color_migration_fn);
                    tx.eval_blocking(Arc::clone(&scope), move |ctx| {
                        // IIFE to mimic try_block
                        (|| {
                            color_migration_fn
                                .call(
                                    color_migration_fn_span,
                                    ctx,
                                    vec![Value::new(color_name, BUILTIN_SPAN)],
                                    Map::new(),
                                )?
                                .to::<String>()
                        })()
                        .map_err(|e| {
                            ctx.runtime.report_diagnostic(e);
                            eyre!("error executing color migration; see HPS logs")
                        })
                    })?
                };
                Some(ColorMigration {
                    migrate_color: Arc::new(migrate_color),
                })
            };

            cat.add::<ColorSystem>(
                hps_redirect.make_generator(Some(Arc::new(make_opt_color_migration))),
            )
            .at(ctx.caller_span)?;
        }
    ])?;

    Ok(())
}

fn hps_redirect_from_args(
    eval_tx: &EvalRequestTx,
    (id, id_span): Spanned<String>,
    param_types: Vec<Spanned<Type>>,
    id_redirect_fn: Spanned<Arc<FnValue>>,
) -> Result<HpsRedirect> {
    let id = id.parse::<VersionedCatalogWord>().at(id_span)?;

    let params: Vec<GeneratorParam> = param_types
        .into_iter()
        .enumerate()
        .map(|(i, (ty_value, ty_span))| {
            let name = hypuz_notation::family::SequentialUppercaseName(i as _).to_string();
            let ty;
            let default;
            match ty_value {
                Type::Int => {
                    ty = GeneratorParamType::Int {
                        min: i64::MIN,
                        max: i64::MAX,
                    };
                    default = TypedCatalogIdValue::Int(0).into();
                }
                other => {
                    return Err(super::generators::invalid_generator_param_type_error((
                        other, ty_span,
                    )));
                }
            };
            Ok(GeneratorParam { name, ty, default })
        })
        .try_collect()?;

    Ok(HpsRedirect {
        id,
        params,
        id_redirect_fn,
        eval_tx: eval_tx.clone(),
    })
}
