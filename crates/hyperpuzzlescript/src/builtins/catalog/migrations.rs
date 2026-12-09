use std::sync::Arc;

use ecow::string::ToEcoString;
use eyre::eyre;
use hypuz_core::{
    CatalogBuilder, CatalogId, GeneratorParam, GeneratorParamType, PuzzleMigration,
    TwistMigrationFn, TypedCatalogIdValue, VersionedCatalogWord,
};
use itertools::Itertools;

use crate::engine::HpsEngineError;
use crate::{
    BUILTIN_SPAN, Builtins, ErrorExt, EvalCtx, EvalRequestTx, FnValue, Map, Result, Scope, Spanned,
    Type, ValueData,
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
            // TODO: add subset params
            migrate_move_fn: Option<Spanned<Arc<FnValue>>>,
        )]
        fn add_puzzle_migration(
            ctx: EvalCtx,
            id: Spanned<String>,
            param_types: Vec<Spanned<Type>>,
            migrate_id_fn: Spanned<Arc<FnValue>>,
        ) -> () {
            add_puzzle_migration(
                &cat,
                &tx,
                ctx,
                id,
                param_types,
                migrate_id_fn,
                migrate_move_fn,
            )
            .map_err(|e| e.to_full_diagnostic(ctx.caller_span))?;
        }
    ])?;

    Ok(())
}

fn add_puzzle_migration(
    cat: &CatalogBuilder,
    tx: &EvalRequestTx,
    ctx: &mut EvalCtx<'_>,
    (id, id_span): Spanned<String>,
    param_types: Vec<Spanned<Type>>,
    (migrate_id_fn, migrate_id_fn_span): Spanned<Arc<FnValue>>,
    opt_migrate_move_fn: Option<Spanned<Arc<FnValue>>>,
) -> Result<(), HpsEngineError> {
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

    let tx = tx.clone();
    cat.add::<PuzzleMigration>(Arc::new(hypuz_core::Generator {
        id,
        params: params.clone(),
        subset_params: vec![], // TODO: add subset params
        validation: hypuz_core::GeneratorParamValidation { allow_empty: false },
        generate: Box::new(move |build_ctx| {
            let args =
                crate::engine::generator_param_values_into_hps(&params, build_ctx.id().args())?;

            let migrate_id_fn = Arc::clone(&migrate_id_fn);

            let mut scope = Scope::default();
            scope.special.id = Some(build_ctx.id().to_eco_string());
            let scope = Arc::new(scope);
            let migrated_id: CatalogId = tx.eval_blocking(Arc::clone(&scope), move |ctx| {
                // IIFE to mimic try_block
                (|| {
                    let (new_id, new_id_span) = migrate_id_fn
                        .call(migrate_id_fn_span, ctx, args, Map::new())?
                        .to::<Spanned<String>>()?;
                    new_id.parse().at(new_id_span)
                })()
                .map_err(|e| ctx.runtime.report_and_convert_to_eyre(e))
            })??;

            let tx = tx.clone();
            let opt_twist_migration: Option<TwistMigrationFn> = opt_migrate_move_fn.clone().map(
                move |(twist_migration_fn, twist_migration_fn_span)| -> TwistMigrationFn {
                    Arc::new(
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

                                PuzzleMigration::try_migrate_notation_by_leaf(
                                    &twist_notation_string,
                                    migrate_node,
                                )
                                .map_err(|e| {
                                    ctx.runtime.report_diagnostic(e);
                                    eyre!("error executing twist migration; see HPS logs")
                                })
                            })?
                        },
                    )
                },
            );

            let mut twist_migrations = Vec::from_iter(opt_twist_migration);

            // Compose this migration with subsequent ones. The recursion ends
            // at the `PuzzleMigration` fallback generator, which requests the
            // final `Puzzle`.
            let remaining_migration = build_ctx.build_blocking::<PuzzleMigration>(&migrated_id)?;
            let puzzle = remaining_migration.puzzle.clone();
            twist_migrations.extend(remaining_migration.twist_migrations.iter().cloned());

            Ok(Arc::new(PuzzleMigration {
                original_id: build_ctx.id().clone(),
                puzzle,
                twist_migrations,
            }))
        }),
    }))
    .at(ctx.caller_span)?;

    Ok(())
}
