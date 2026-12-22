use kdl::{KdlEntry, KdlNode, KdlValue};

use super::*;

impl DocSchema for () {
    fn from_kdl_doc(doc: &kdl::KdlDocument, mut ctx: DeserCtx<'_>) -> Option<Self> {
        if !doc.nodes().is_empty() {
            ctx.warn_unused_children(doc.span());
        }
        Some(())
    }

    fn to_kdl_doc(&self) -> kdl::KdlDocument {
        kdl::KdlDocument::new()
    }
}

impl ValueSchema for kdl::KdlValue {
    fn from_kdl_value(value: &KdlValue) -> Option<Self> {
        Some(value.clone())
    }

    fn to_kdl_value(&self) -> KdlValue {
        self.clone()
    }
}

impl<T: ValueSchema> ValueSchema for Option<T> {
    fn from_kdl_value(value: &KdlValue) -> Option<Self> {
        if value.is_null() {
            Some(None)
        } else {
            T::from_kdl_value(value).map(Some)
        }
    }

    fn to_kdl_value(&self) -> KdlValue {
        match self {
            Some(value) => value.to_kdl_value(),
            None => KdlValue::Null,
        }
    }
}

impl<T: ValueSchema> NodeContentsSchema for T {
    fn from_kdl_node_contents(node: &KdlNode, mut ctx: DeserCtx<'_>) -> Option<Self> {
        T::from_kdl_entry(
            single_argument_of_node(node, ctx.reborrow())?,
            ctx.with(KeyPathElem::Argument(0)),
        )
    }
    fn to_kdl_node_with_name(&self, node_name: &str) -> KdlNode {
        let mut node = KdlNode::new(node_name);
        node.push(self.to_kdl_value());
        node
    }
}

fn single_argument_of_node<'a>(node: &'a KdlNode, mut ctx: DeserCtx<'_>) -> Option<&'a KdlEntry> {
    let mut ret = None;
    let mut arg_index = 0;
    for entry in node.entries() {
        if entry.name().is_none() && ret.is_none() {
            ret = Some(entry)
        } else {
            ctx.warn_unused_entry(&mut arg_index, entry);
        }
    }
    ret
}

impl ValueSchema for String {
    fn from_kdl_value(value: &KdlValue) -> Option<Self> {
        value.as_string().map(|s| s.to_owned())
    }

    fn to_kdl_value(&self) -> KdlValue {
        KdlValue::String(self.clone())
    }
}

impl ValueSchema for bool {
    fn from_kdl_value(value: &KdlValue) -> Option<Self> {
        value.as_bool()
    }

    fn to_kdl_value(&self) -> KdlValue {
        KdlValue::Bool(*self)
    }
}

macro_rules! impl_int_value_schema {
    ($($int_type:ty),* $(,)?) => {
        $(
            impl ValueSchema for $int_type {
                fn from_kdl_value(value: &KdlValue) -> Option<Self> {
                    value.as_integer()?.try_into().ok()
                }

                fn to_kdl_value(&self) -> KdlValue {
                    KdlValue::Integer(i128::from(*self))
                }
            }
        )*
    };
}

impl_int_value_schema!(i8, i16, i32, i64, i128);
impl_int_value_schema!(u8, u16, u32, u64);

impl ValueSchema for isize {
    fn from_kdl_value(value: &KdlValue) -> Option<Self> {
        value.as_integer()?.try_into().ok()
    }

    fn to_kdl_value(&self) -> KdlValue {
        KdlValue::Integer(*self as i128) // r.i.p. 256-bit pointer targets
    }
}
impl ValueSchema for usize {
    fn from_kdl_value(value: &KdlValue) -> Option<Self> {
        value.as_integer()?.try_into().ok()
    }

    fn to_kdl_value(&self) -> KdlValue {
        KdlValue::Integer(*self as i128) // r.i.p. 128-bit pointer targets
    }
}

impl ValueSchema for f64 {
    fn from_kdl_value(value: &KdlValue) -> Option<Self> {
        value.as_float().map(|f| f)
    }

    fn to_kdl_value(&self) -> KdlValue {
        KdlValue::Float(*self)
    }
}
impl ValueSchema for f32 {
    fn from_kdl_value(value: &KdlValue) -> Option<Self> {
        value.as_float().map(|f| f as f32)
    }

    fn to_kdl_value(&self) -> KdlValue {
        // Casting to f64 with `as` would serialize with unnecessary precision.
        // (e.g., 0.1 becomes 0.10000000149011612). Instead, convert to string
        // and back if possible.
        KdlValue::Float(self.to_string().parse().unwrap_or_else(|_| *self as f64))
    }
}

impl ValueSchema for std::path::PathBuf {
    fn from_kdl_value(value: &KdlValue) -> Option<Self> {
        value.as_string()?.parse().ok()
    }

    fn to_kdl_value(&self) -> KdlValue {
        KdlValue::String(self.to_string_lossy().into_owned())
    }
}
