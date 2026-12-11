//! Engines are used to construct a catalog object from keyword arguments.
//!
//! In the example below, the engine registered with the name `"my_engine"`
//! receives a map containing the keyword arguments `a`, `b`, and `c`.
//!
//! ```hps
//! add_puzzle(
//!     // Certain keys are common for all engines
//!     // so they are handled automatically
//!     id = "my_puzzle",
//!     name = "My Puzzle",
//!     aliases = ["My Example Puzzle"],
//!     version = "0.1.0",
//!     tags = #{ big = true },
//!     engine = "my_engine",
//!
//!     // All other keys are passed to the engine
//!     a = "foo",
//!     b = 36,
//!     c = "baz",
//! )
//! ```

use std::sync::Arc;

use ecow::string::ToEcoString;
use hypuz_core::{
    BuildCtx, CatalogBuilder, CatalogIdValue, CatalogObject, Generator, GeneratorParam,
    GeneratorParamError, GeneratorParamValidation, GeneratorSubsetParam, TwistMigration,
    TypedCatalogIdValue, VersionedCatalogWord,
};
use itertools::Itertools;

use crate::{
    ErrorExt, EvalCtx, EvalRequestTx, FnValue, FullDiagnostic, HpsThreadPanic, Map, Num, Scope,
    Span, Spanned, Type, Value, ValueData,
};

/// Error produced by an HPS engine.
#[derive(Debug)]
pub enum HpsEngineError {
    /// Error originating from HPS code.
    Hps(FullDiagnostic),
    /// Error originating from non-HPS (Rust) engine code.
    Eyre(eyre::Report),
}

impl From<FullDiagnostic> for HpsEngineError {
    fn from(value: FullDiagnostic) -> Self {
        Self::Hps(value)
    }
}

impl From<eyre::Report> for HpsEngineError {
    fn from(value: eyre::Report) -> Self {
        Self::Eyre(value)
    }
}

impl From<HpsThreadPanic> for HpsEngineError {
    fn from(value: HpsThreadPanic) -> Self {
        Self::Eyre(value.into())
    }
}

impl HpsEngineError {
    /// Converts the error to [`eyre::Report`].
    pub fn to_eyre(self, tx: &EvalRequestTx) -> eyre::Report {
        match self {
            HpsEngineError::Hps(full_diagnostic) => tx
                .eval_blocking_raw(|runtime| runtime.report_and_convert_to_eyre(full_diagnostic))
                .unwrap_or_else(HpsThreadPanic::into),
            HpsEngineError::Eyre(report) => report,
        }
    }

    /// Converts the error to [`FullDiagnostic`]
    pub fn to_full_diagnostic(self, span: Span) -> FullDiagnostic {
        match self {
            HpsEngineError::Hps(full_diagnostic) => full_diagnostic,
            HpsEngineError::Eyre(report) => FullDiagnostic::from_eyre(report, span),
        }
    }
}

/// Trait that serves as the primary entry point for custom puzzle engines.
///
/// This may add tags, aliases or other metadata to the provided
/// [`PuzzleListEntry`] for the puzzle generator but must not modify the ID,
/// version, or name. Expensive computation should be deferred to the `Box<dyn
/// Fn() -> Arc<Puzzle>>`.
///
/// See the [module documentation](`self`) for more info.
pub trait HpsEngine: Send + Sync {
    /// Adds catalog entries for an object using [`CatalogBuilder::add`].
    ///
    /// The provided [`EvalRequestTx`] may be used to evaluate HPS functions,
    /// however only in callbacks. **Evaluating HPS functions via
    /// [`EvalRequestTx`] during the runtime of `add_catalog_entries()` _will_
    /// deadlock.** Instead use the provided [`EvalCtx`].
    ///
    /// For a puzzle, this must add a [`Puzzle`] generator and a
    /// [`PuzzleListEntry`] generator. It may add other generators if needed.
    /// When passed an empty parameter list, the [`PuzzleListEntry`] generator
    /// must return the list entry for the generator itself.
    ///
    /// For a twist system, this must add a [`TwistSystem`] generator.
    ///
    /// This function is run for every generator whenever the catalog is loaded
    /// so any expensive computations should be deferred to
    /// [`Generator::generate`].
    fn add_catalog_entries(
        &self,
        catalog: &CatalogBuilder,
        ctx: &mut EvalCtx<'_>,
        hps_gen: HpsGenerator,
    ) -> Result<(), HpsEngineError>;

    /// Adds redirect catalog entries using [`CatalogBuilder::add`].
    ///
    /// The default implementation returns an error.
    fn add_redirects(
        &self,
        _catalog: &CatalogBuilder,
        _hps_redirect: HpsRedirect,
        _make_opt_twist_migration: Option<
            Arc<dyn Send + Sync + Fn(&BuildCtx) -> Option<TwistMigration>>,
        >,
    ) -> Result<(), HpsEngineError> {
        Err(HpsEngineError::Eyre(eyre::eyre!(
            "redirects for {} are not supported",
            std::any::type_name::<Self>()
        )))
    }
}

/// HPS redirect data.
pub struct HpsRedirect {
    /// Generator ID.
    pub id: VersionedCatalogWord,
    /// Generator parameters.
    pub params: Vec<GeneratorParam>,
    /// Function to compute the ID to redirect to.
    pub id_redirect_fn: Spanned<Arc<FnValue>>,
    /// HPS handle.
    pub eval_tx: EvalRequestTx,
}

impl HpsRedirect {
    /// Constructs a [`Generator`] that does not allow missing parameter values.
    pub fn make_generator<T: CatalogObject>(
        &self,
        make_opt_migration: Option<
            Arc<dyn Send + Sync + Fn(&BuildCtx) -> Option<T::MigrationData>>,
        >,
    ) -> Arc<Generator<T>> {
        let params = self.params.clone();
        let (id_redirect_fn, id_redirect_fn_span) = self.id_redirect_fn.clone();
        let tx = self.eval_tx.clone();
        Arc::new(Generator {
            id: self.id.clone(),
            params: params.clone(),
            subset_params: vec![], // TODO: add subset params
            validation: GeneratorParamValidation { allow_empty: false },
            generate: Box::new(move |build_ctx| {
                let mut scope = Scope::default();
                scope.special.id = Some(build_ctx.id().to_eco_string());

                let args =
                    crate::engine::generator_param_values_into_hps(&params, build_ctx.id().args())?;
                let id_redirect_fn = Arc::clone(&id_redirect_fn);
                let destination_id = tx.eval_blocking(Arc::new(scope), move |ctx| {
                    // IIFE to mimic try_block
                    (|| {
                        let (new_id, new_id_span) = id_redirect_fn
                            .call(id_redirect_fn_span, ctx, args, Map::new())?
                            .to::<Spanned<String>>()?;
                        new_id.parse().at(new_id_span)
                    })()
                    .map_err(|e| ctx.runtime.report_and_convert_to_eyre(e))
                })??;

                let mut redirected = build_ctx.build_blocking::<T>(&destination_id)?;

                // Compose the new migration with subsequent ones.
                if let Some(f) = &make_opt_migration
                    && let Some(new_migration) = f(&build_ctx)
                {
                    redirected.migrations.insert(0, new_migration);
                }

                Ok(redirected)
            }),
        })
    }
}

/// HPS generator data.
///
/// This struct is the input passed to implementors of [`HpsEngine`], which
/// construct puzzles, twist systems, etc.
#[derive(Debug, Clone)]
pub struct HpsGenerator {
    /// Generator ID.
    pub id: VersionedCatalogWord,
    /// Name and aliases. This may be empty.
    pub names: Vec<String>,
    /// Keyword arguments from the generator definition.
    pub kwargs: Map,
    /// `gen` function and parameters, or `None` if the generator takes no
    /// parameters.
    pub gen_fn: Option<HpsGeneratorFn>,
    /// HPS handle.
    pub eval_tx: EvalRequestTx,
}

/// HPS generator function.
///
/// See [`HpsEngine`].
#[derive(Debug, Clone)]
pub struct HpsGeneratorFn {
    /// Generator parameters, whose values will be specified via catalog ID.
    pub params: Vec<GeneratorParam>,
    /// HPS function to generate additional keyword arguments or an ID redirect.
    pub gen_fn: Arc<FnValue>,
    /// Span of `gen_fn`, for diagnostics.
    pub gen_fn_span: Span,
}

impl HpsGenerator {
    /// Constructs a [`Generator`] with custom parameter validation.
    ///
    /// See [`Self::make_generator()`] for details.
    fn make_generator_with_validation<T: CatalogObject>(
        &self,
        validation: GeneratorParamValidation,
        subset_params: Vec<GeneratorSubsetParam>,
        generate: impl 'static
        + Send
        + Sync
        + Fn(BuildCtx, &EvalRequestTx, Map) -> Result<Arc<T>, HpsEngineError>,
    ) -> Arc<Generator<T>> {
        let g = self.gen_fn.clone();
        let tx = self.eval_tx.clone();
        let self_kwargs = Arc::new(self.kwargs.clone());
        let generate = Arc::new(generate);
        let special_case_for_empty_args = validation.allow_empty;
        Arc::new(Generator {
            id: self.id.clone(),
            params: g.as_ref().map(|g| g.params.clone()).unwrap_or(vec![]),
            subset_params,
            validation,
            generate: Box::new(move |build_ctx| {
                let do_empty_args_special_case =
                    special_case_for_empty_args && build_ctx.id().args().is_empty();
                if let Some(g) = &g
                    && !do_empty_args_special_case
                {
                    let args = generator_param_values_into_hps(&g.params, build_ctx.id().args())?;

                    let gen_fn = Arc::clone(&g.gen_fn);
                    let gen_fn_span = g.gen_fn_span;
                    let self_kwargs = Arc::clone(&self_kwargs);

                    let mut scope = Scope::default();
                    scope.special.id = Some(build_ctx.id().to_eco_string());
                    tx.eval_blocking(Arc::new(scope), move |ctx| {
                        let mut return_value = gen_fn.call(gen_fn_span, ctx, args, Map::new())?;
                        if let Ok(m) = return_value.as_map_mut(crate::BUILTIN_SPAN) {
                            for (k, v) in &*self_kwargs {
                                match m.entry(k.clone()) {
                                    indexmap::map::Entry::Occupied(_) => ctx.warn_at(
                                        v.span,
                                        format!("map key {k:?} is overwritten by generator output"),
                                    ),
                                    indexmap::map::Entry::Vacant(e) => {
                                        e.insert(v.clone());
                                    }
                                }
                            }
                        }
                        Ok(return_value)
                    })
                    .unwrap_or_else(|e: HpsThreadPanic| Err(e.into()))
                    .map_err(HpsEngineError::Hps)
                    .and_then(|val| {
                        // `generate` must be called outside of the HPS thread
                        // because it may request other catalog objects, which
                        // may want to use the HPS thread.
                        if val.is::<str>() {
                            Ok(build_ctx.build_str_blocking(val.as_ref()?)?)
                        } else if val.is::<Map>() {
                            Ok(generate(build_ctx, &tx, val.unwrap_or_clone_arc()?)?.into())
                        } else {
                            Err(val.type_error(Type::Str | Type::Map))?
                        }
                    })
                } else {
                    generate(build_ctx, &tx, (*self_kwargs).clone()).map(|obj| obj.into())
                }
                .map_err(|e| e.to_eyre(&tx))
            }),
        })
    }

    /// Constructs a [`Generator`] that calls `generate` when parameter values
    /// are supplied or no parameters are required, and returns `default` when
    /// required parameter values are required but missing.
    ///
    /// See [`Self::make_generator()`] for details.
    pub fn make_generator_with_empty<T: CatalogObject>(
        &self,
        default: Arc<T>,
        generate: impl 'static
        + Send
        + Sync
        + Fn(BuildCtx, &EvalRequestTx, Map) -> Result<Arc<T>, HpsEngineError>,
    ) -> Arc<Generator<T>> {
        self.make_generator_with_validation(
            GeneratorParamValidation { allow_empty: true },
            vec![], // TODO: add subset params
            move |build_ctx, tx, kwargs| {
                if build_ctx.id().args().is_empty() {
                    Ok(Arc::clone(&default))
                } else {
                    generate(build_ctx, tx, kwargs)
                }
            },
        )
    }

    /// Constructs a [`Generator`] that does not allow missing parameter values.
    ///
    /// The `generate` function takes three arguments:
    /// - [`BuildCtx`], which contains the ID, and thus the parameters
    /// - [`EvalRequestTx`], which is the same as the provided `EvalRequestTx`
    ///   for convenience
    /// - [`Map`] returned by the user-provided `gen` function, or `self.kwargs`
    ///   if there is no `gen` function.
    pub fn make_generator<T: CatalogObject>(
        &self,
        generate: impl 'static
        + Send
        + Sync
        + Fn(BuildCtx, &EvalRequestTx, Map) -> Result<Arc<T>, HpsEngineError>,
    ) -> Arc<Generator<T>> {
        self.make_generator_with_validation(
            GeneratorParamValidation { allow_empty: false },
            vec![], // TODO: add subset params
            generate,
        )
    }
}

pub(crate) fn generator_param_values_into_hps(
    params: &[GeneratorParam],
    param_values: &[CatalogIdValue],
) -> Result<Vec<Value>, Box<GeneratorParamError>> {
    std::iter::zip(params, param_values)
        .map(|(param, arg)| param.typed_value(arg.clone()))
        .map_ok(|v| generator_param_value_into_hps(&v))
        .collect()
}

fn generator_param_value_into_hps(value: &TypedCatalogIdValue) -> Value {
    match value {
        TypedCatalogIdValue::Id(id) => ValueData::Str(id.to_eco_string()),
        TypedCatalogIdValue::Bool(b) => ValueData::Bool(*b),
        TypedCatalogIdValue::Int(i) => ValueData::Num(*i as Num),
        TypedCatalogIdValue::List(l) => ValueData::List(Arc::new(
            l.iter().map(generator_param_value_into_hps).collect(),
        )),
    }
    .at(crate::BUILTIN_SPAN)
}
