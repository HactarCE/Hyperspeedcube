//! Utility functions for defining generators for catalog entries.
//!
//! This module does not actually define any HPS API.

use std::sync::Arc;

use hypuz_core::{GeneratorParam, GeneratorParamType, TypedCatalogIdValue, VersionedCatalogWord};
use itertools::Itertools;

use crate::engine::{HpsGenerator, HpsGeneratorFn};
use crate::util::{ListOrVal, pop_map_key};
use crate::{
    Error, ErrorExt, EvalCtx, EvalRequestTx, FnValue, FullDiagnostic, Map, Result, Spanned, Type,
    Value,
};

pub(super) fn hps_generator_from_kwargs(
    ctx: &mut EvalCtx<'_>,
    eval_tx: &EvalRequestTx,
    mut kwargs: Map,
) -> Result<HpsGenerator> {
    pop_kwarg!(kwargs, (id, id_span): String);
    let mut id: VersionedCatalogWord = id.parse().at(id_span)?;
    if id.version.is_none() {
        ctx.warn_at(
            id_span,
            format!("ID `{id}` is missing version; add `@0` if it is not yet stable"),
        );
        id.version = Some(0);
    }

    let names = match kwargs.get("name") {
        Some(v) => v.ref_to::<ListOrVal<&str>>()?.0,
        None => vec![],
    };
    let names = names.into_iter().map(|s| s.to_owned()).collect();

    let gen_fn = if kwargs.contains_key("gen") {
        kwargs.swap_remove("name");
        pop_kwarg!(kwargs, params: Vec<Spanned<Arc<Map>>>);
        pop_kwarg!(kwargs, (r#gen, gen_fn_span): Arc<FnValue>);
        Some(HpsGeneratorFn {
            params: params_from_array(params)?,
            gen_fn: r#gen,
            gen_fn_span,
        })
    } else {
        None
    };

    Ok(HpsGenerator {
        id,
        names,
        kwargs,
        gen_fn,
        eval_tx: eval_tx.clone(),
    })
}

pub(super) fn params_from_array(array: Vec<Spanned<Arc<Map>>>) -> Result<Vec<GeneratorParam>> {
    array.into_iter().map(param_from_map).collect()
}

fn param_from_map((map, map_span): Spanned<Arc<Map>>) -> Result<GeneratorParam> {
    let mut map = Arc::unwrap_or_clone(map);
    let name: String = pop_map_key(&mut map, map_span, "name")?;
    let (ty_value, ty_span) = pop_map_key(&mut map, map_span, "type")?;
    let ty = match ty_value {
        Type::Int => GeneratorParamType::Int {
            min: pop_map_key(&mut map, map_span, "min")?,
            max: pop_map_key(&mut map, map_span, "max")?,
        },
        other => return Err(invalid_generator_param_type_error((other, ty_span))),
    };

    if !map.contains_key("default") {
        return Err(Error::MissingRequiredMapKey {
            key: "default".into(),
        }
        .at(map_span));
    }
    let default = param_value_from_hps(&ty, &name, pop_map_key(&mut map, map_span, "default")?)?
        .into_untyped();

    Ok(GeneratorParam { name, ty, default })
}

pub(super) fn invalid_generator_param_type_error((ty, ty_span): Spanned<Type>) -> FullDiagnostic {
    let allowed_types = &[Type::Int];
    format!("invalid type {ty} for generator parameter; allowed types: {allowed_types:?}")
        .at(ty_span)
}

fn param_value_from_hps(
    ty: &GeneratorParamType,
    name: &str,
    value: Value,
) -> Result<TypedCatalogIdValue> {
    let span = value.span;
    match ty {
        GeneratorParamType::Bool => Ok(TypedCatalogIdValue::Bool(value.to()?)),
        &GeneratorParamType::Int { min, max } => {
            let i = value.to()?;
            if i > max {
                return Err(
                    format!("value {i:?} for parameter {name:?} is greater than {max}").at(span),
                );
            }
            if i < min {
                return Err(
                    format!("value {i:?} for parameter {name:?} is less than {min}").at(span),
                );
            }
            Ok(TypedCatalogIdValue::Int(i))
        }
        GeneratorParamType::Puzzle { .. } | GeneratorParamType::Id { .. } => Ok(
            TypedCatalogIdValue::Id(value.to::<String>()?.parse().at(span)?),
        ),
        GeneratorParamType::List(inner) => Ok(TypedCatalogIdValue::List(
            value
                .to::<Vec<_>>()?
                .into_iter()
                .map(|e| param_value_from_hps(inner, &format!("list element of {name:?}"), e))
                .try_collect()?,
        )),
    }
}
