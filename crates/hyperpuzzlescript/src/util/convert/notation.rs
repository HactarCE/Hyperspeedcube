//! Conversions between [`hypuz_notation`] types and HPS values.

use std::sync::Arc;

use hypuz_notation::{
    Constraint, ConstraintSet, Layer, LayerPrefix, LayerPrefixContents, LayerRange, LayerSet,
    LayerSetElement, Move, Multiplier, Rotation, SignedLayer, Transform,
};

use crate::util::{expect_end_of_map, pop_map_key};
use crate::{BUILTIN_SPAN, Error, FromValue, Result, Str, Type, Value, ValueData};

impl_ty!(Move = Type::Map);
impl_ty!(Rotation = Type::Map);
impl_ty!(Constraint = Type::List(Some(Box::new(Type::Str))));
impl_ty!(ConstraintSet = Type::List(Some(Box::new(Type::List(Some(Box::new(Type::Str)))))));
impl_ty!(Layer = Type::Nat);
impl_ty!(SignedLayer = Type::Int);
impl_ty!(Multiplier = Type::Int);
impl_ty!(LayerRange = Type::List(Some(Box::new(Type::Int))));
impl_ty!(LayerSetElement = Type::List(Some(Box::new(Type::Int))));
impl_ty!(LayerSet = Type::List(Some(Box::new(Type::List(Some(Box::new(Type::Int)))))));
impl_ty!(LayerPrefixContents = Type::List(Some(Box::new(Type::List(Some(Box::new(Type::Int)))))));

fn hps_value(data: impl Into<ValueData>) -> Value {
    Value::new(data, BUILTIN_SPAN)
}

fn layer_from_i64(i: i64, span: crate::Span) -> Result<Layer> {
    u16::try_from(i).ok().and_then(Layer::new).ok_or_else(|| {
        Error::bad_arg(i, Some("layer number must be in the range 1..=32767")).at(span)
    })
}

fn signed_layer_from_i64(i: i64, span: crate::Span) -> Result<SignedLayer> {
    i16::try_from(i)
        .ok()
        .and_then(SignedLayer::new)
        .ok_or_else(|| {
            Error::bad_arg(
                i,
                Some("layer number must be in the range -32767..=-1 or 1..=32767"),
            )
            .at(span)
        })
}

fn layer_prefix_contents_from_elements(elements: Vec<LayerSetElement>) -> LayerPrefixContents {
    LayerPrefixContents::Set(LayerSet { elements }).simplify_naive()
}

// `Constraint`
impl FromValue for Constraint {
    fn from_value(value: Value) -> Result<Self> {
        let span = value.span;
        let parts = Vec::<Str>::from_value(value)?;
        match parts.as_slice() {
            [a] => Ok(Self::Fix(a.clone())),
            [a, op, b] => match op.as_str() {
                "->" => Ok(Self::FromTo([a.clone(), b.clone()])),
                "<>" => Ok(Self::Swap([a.clone(), b.clone()])),
                _ => Err(Error::bad_arg(op.as_str(), Some("expected \"->\" or \"<>\"")).at(span)),
            },
            _ => Err(Error::ListLengthError {
                expected: 3,
                got: parts.len(),
            }
            .at(span)),
        }
    }
}
impl From<Constraint> for ValueData {
    fn from(value: Constraint) -> Self {
        let parts = match value {
            Constraint::FromTo([a, b]) => vec![hps_value(a), hps_value("->"), hps_value(b)],
            Constraint::Swap([a, b]) => vec![hps_value(a), hps_value("<>"), hps_value(b)],
            Constraint::Fix(a) => vec![hps_value(a)],
        };
        Self::List(Arc::new(parts))
    }
}

// `ConstraintSet`
impl FromValue for ConstraintSet {
    fn from_value(value: Value) -> Result<Self> {
        Ok(Self {
            constraints: Vec::<Constraint>::from_value(value)?.into_boxed_slice(),
        })
    }
}
impl From<ConstraintSet> for ValueData {
    fn from(value: ConstraintSet) -> Self {
        Self::List(Arc::new(
            value
                .constraints
                .into_iter()
                .map(|constraint| hps_value(constraint))
                .collect(),
        ))
    }
}

// `Layer`
impl FromValue for Layer {
    fn from_value(value: Value) -> Result<Self> {
        let span = value.span;
        layer_from_i64(i64::from_value(value)?, span)
    }
}
impl From<Layer> for ValueData {
    fn from(value: Layer) -> Self {
        Self::Num(f64::from(value.to_i16()))
    }
}

// `SignedLayer`
impl FromValue for SignedLayer {
    fn from_value(value: Value) -> Result<Self> {
        let span = value.span;
        signed_layer_from_i64(i64::from_value(value)?, span)
    }
}
impl From<SignedLayer> for ValueData {
    fn from(value: SignedLayer) -> Self {
        Self::Num(f64::from(value.to_i16()))
    }
}

// `Multiplier`
impl FromValue for Multiplier {
    fn from_value(value: Value) -> Result<Self> {
        let span = value.span;
        let i = i64::from_value(value)?;
        i32::try_from(i)
            .map(Self)
            .map_err(|_| Error::bad_arg(i, Some("multiplier is out of range")).at(span))
    }
}
impl From<Multiplier> for ValueData {
    fn from(value: Multiplier) -> Self {
        Self::Num(f64::from(value.0))
    }
}

// `LayerRange`
impl FromValue for LayerRange {
    fn from_value(value: Value) -> Result<Self> {
        let span = value.span;
        let [a, b] = <[i64; 2]>::from_value(value)?;
        Ok(Self::new(
            layer_from_i64(a, span)?,
            layer_from_i64(b, span)?,
        ))
    }
}
impl From<LayerRange> for ValueData {
    fn from(value: LayerRange) -> Self {
        Self::List(Arc::new(vec![
            hps_value(i64::from(value.start().to_i16())),
            hps_value(i64::from(value.end().to_i16())),
        ]))
    }
}

// `LayerSetElement`
impl FromValue for LayerSetElement {
    fn from_value(value: Value) -> Result<Self> {
        let span = value.span;
        let [a, b] = <[i64; 2]>::from_value(value)?;
        let a = signed_layer_from_i64(a, span)?;
        let b = signed_layer_from_i64(b, span)?;
        Ok(if a == b {
            Self::Single(a)
        } else {
            Self::Range([a, b])
        })
    }
}
impl From<LayerSetElement> for ValueData {
    fn from(value: LayerSetElement) -> Self {
        let [a, b] = match value {
            LayerSetElement::Single(l) => [l, l],
            LayerSetElement::Range(pair) => pair,
        };
        Self::List(Arc::new(vec![
            hps_value(i64::from(a.to_i16())),
            hps_value(i64::from(b.to_i16())),
        ]))
    }
}

// `LayerSet`
impl FromValue for LayerSet {
    fn from_value(value: Value) -> Result<Self> {
        Ok(Self {
            elements: Vec::<LayerSetElement>::from_value(value)?,
        })
    }
}
impl From<LayerSet> for ValueData {
    fn from(value: LayerSet) -> Self {
        Self::List(Arc::new(
            value
                .elements
                .into_iter()
                .map(|element| hps_value(element))
                .collect(),
        ))
    }
}

// `LayerPrefixContents`
impl FromValue for LayerPrefixContents {
    fn from_value(value: Value) -> Result<Self> {
        Ok(layer_prefix_contents_from_elements(
            Vec::<LayerSetElement>::from_value(value)?,
        ))
    }
}
impl From<LayerPrefixContents> for ValueData {
    fn from(value: LayerPrefixContents) -> Self {
        let pairs: Vec<[i16; 2]> = match value {
            LayerPrefixContents::Single(l) => vec![[l.to_i16(); 2]],
            LayerPrefixContents::Range(range) => {
                vec![[range.start().to_i16(), range.end().to_i16()]]
            }
            LayerPrefixContents::Set(layer_set) => layer_set
                .elements
                .into_iter()
                .map(|elem| match elem {
                    LayerSetElement::Single(l) => [l.to_i16(); 2],
                    LayerSetElement::Range(pair) => pair.map(SignedLayer::to_i16),
                })
                .collect(),
        };
        Self::List(Arc::new(
            pairs
                .into_iter()
                .map(|[a, b]| hps_value(vec![hps_value(i64::from(a)), hps_value(i64::from(b))]))
                .collect(),
        ))
    }
}

// `Move`
impl FromValue for Move {
    fn from_value(value: Value) -> Result<Self> {
        let span = value.span;
        let mut map = value.unwrap_or_clone_arc::<crate::Map>()?;

        let rotation = pop_map_key::<bool>(&mut map, span, "rotation")?;
        if rotation {
            return Err(Error::bad_arg(rotation, Some("expected false for a move")).at(span));
        }
        let invert = pop_map_key::<bool>(&mut map, span, "invert_layers")?;
        let contents = pop_map_key::<Option<LayerPrefixContents>>(&mut map, span, "layers")?;
        let family = pop_map_key::<Str>(&mut map, span, "family")?;
        let constraints = pop_map_key::<Option<ConstraintSet>>(&mut map, span, "constraints")?;
        let multiplier = pop_map_key::<Multiplier>(&mut map, span, "multiplier")?;
        expect_end_of_map(map, span)?;

        Ok(Self {
            layers: LayerPrefix { invert, contents },
            transform: Transform {
                family,
                constraints,
            },
            multiplier,
        })
    }
}
impl From<Move> for ValueData {
    fn from(value: Move) -> Self {
        Self::Map(Arc::new(crate::Map::from_iter([
            ("rotation".into(), hps_value(false)),
            ("invert_layers".into(), hps_value(value.layers.invert)),
            ("layers".into(), hps_value(value.layers.contents)),
            ("family".into(), hps_value(value.transform.family)),
            ("constraints".into(), hps_value(value.transform.constraints)),
            ("multiplier".into(), hps_value(value.multiplier)),
        ])))
    }
}

// `Rotation`
impl FromValue for Rotation {
    fn from_value(value: Value) -> Result<Self> {
        let span = value.span;
        let mut map = value.unwrap_or_clone_arc::<crate::Map>()?;

        let rotation = pop_map_key::<bool>(&mut map, span, "rotation")?;
        if !rotation {
            return Err(Error::bad_arg(rotation, Some("expected true for a rotation")).at(span));
        }
        let invert = pop_map_key::<bool>(&mut map, span, "invert_layers")?;
        if invert {
            return Err(Error::bad_arg(invert, Some("rotations cannot invert layers")).at(span));
        }
        let layers = pop_map_key::<Option<LayerPrefixContents>>(&mut map, span, "layers")?;
        if layers.is_some() {
            return Err(Error::bad_arg("layers", Some("rotations cannot have layers")).at(span));
        }
        let family = pop_map_key::<Str>(&mut map, span, "family")?;
        let constraints = pop_map_key::<Option<ConstraintSet>>(&mut map, span, "constraints")?;
        let multiplier = pop_map_key::<Multiplier>(&mut map, span, "multiplier")?;
        expect_end_of_map(map, span)?;

        Ok(Self {
            transform: Transform {
                family,
                constraints,
            },
            multiplier,
        })
    }
}
impl From<Rotation> for ValueData {
    fn from(value: Rotation) -> Self {
        Self::Map(Arc::new(crate::Map::from_iter([
            ("rotation".into(), hps_value(true)),
            ("invert_layers".into(), hps_value(false)),
            ("layers".into(), hps_value(())),
            ("family".into(), hps_value(value.transform.family)),
            ("constraints".into(), hps_value(value.transform.constraints)),
            ("multiplier".into(), hps_value(value.multiplier)),
        ])))
    }
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::*;

    fn arb_layer() -> impl Strategy<Value = Layer> {
        (1u16..=Layer::MAX.to_u16()).prop_map(|i| Layer::new(i).unwrap())
    }

    fn arb_signed_layer() -> impl Strategy<Value = SignedLayer> {
        prop_oneof![
            (1i16..=i16::MAX).prop_map(|i| SignedLayer::new(i).unwrap()),
            (-i16::MAX..=-1i16).prop_map(|i| SignedLayer::new(i).unwrap()),
        ]
    }

    fn arb_layer_range() -> impl Strategy<Value = LayerRange> {
        (arb_layer(), arb_layer()).prop_map(|(a, b)| LayerRange::new(a, b))
    }

    fn arb_layer_set_element() -> impl Strategy<Value = LayerSetElement> {
        prop_oneof![
            arb_signed_layer().prop_map(LayerSetElement::Single),
            (arb_signed_layer(), arb_signed_layer())
                .prop_map(|(a, b)| LayerSetElement::Range([a, b])),
        ]
    }

    fn arb_layer_set() -> impl Strategy<Value = LayerSet> {
        prop::collection::vec(arb_layer_set_element(), 0..4)
            .prop_map(|elements| LayerSet { elements })
    }

    fn arb_layer_prefix_contents() -> impl Strategy<Value = LayerPrefixContents> {
        prop_oneof![
            arb_layer().prop_map(LayerPrefixContents::Single),
            arb_layer_range().prop_map(LayerPrefixContents::Range),
            arb_layer_set().prop_map(LayerPrefixContents::Set),
        ]
        .prop_map(LayerPrefixContents::simplify_naive)
    }

    fn arb_layer_prefix() -> impl Strategy<Value = LayerPrefix> {
        (
            any::<bool>(),
            prop_oneof![Just(None), arb_layer_prefix_contents().prop_map(Some)],
        )
            .prop_map(|(invert, contents)| LayerPrefix { invert, contents })
    }

    fn arb_str() -> impl Strategy<Value = Str> {
        "[A-Za-z0-9_]{0,8}".prop_map(Into::into)
    }

    fn arb_constraint() -> impl Strategy<Value = Constraint> {
        prop_oneof![
            (arb_str(), arb_str()).prop_map(|(a, b)| Constraint::FromTo([a, b])),
            (arb_str(), arb_str()).prop_map(|(a, b)| Constraint::Swap([a, b])),
            arb_str().prop_map(Constraint::Fix),
        ]
    }

    fn arb_constraint_set() -> impl Strategy<Value = Option<ConstraintSet>> {
        prop_oneof![
            Just(None),
            prop::collection::vec(arb_constraint(), 0..4).prop_map(|constraints| {
                Some(ConstraintSet {
                    constraints: constraints.into_boxed_slice(),
                })
            }),
        ]
    }

    fn arb_transform() -> impl Strategy<Value = Transform> {
        (arb_str(), arb_constraint_set()).prop_map(|(family, constraints)| Transform {
            family,
            constraints,
        })
    }

    fn arb_multiplier() -> impl Strategy<Value = Multiplier> {
        any::<i32>().prop_map(Multiplier)
    }

    proptest! {
        #[test]
        fn move_round_trip(mv in (arb_layer_prefix(), arb_transform(), arb_multiplier())
            .prop_map(|(layers, transform, multiplier)| Move { layers, transform, multiplier }))
        {
            let back = Move::from_value(Value::new(mv.clone(), BUILTIN_SPAN)).unwrap();
            // Layer variants with the same notation are intentionally canonicalized.
            let back = Value::new(ValueData::from(back), BUILTIN_SPAN);
            let original = Value::new(ValueData::from(mv), BUILTIN_SPAN);
            prop_assert!(back.eq(&original, BUILTIN_SPAN).unwrap());
        }

        #[test]
        fn rotation_round_trip(rotation in (arb_transform(), arb_multiplier())
            .prop_map(|(transform, multiplier)| Rotation { transform, multiplier }))
        {
            let back = Rotation::from_value(Value::new(rotation.clone(), BUILTIN_SPAN)).unwrap();
            prop_assert_eq!(back, rotation);
        }
    }
}
