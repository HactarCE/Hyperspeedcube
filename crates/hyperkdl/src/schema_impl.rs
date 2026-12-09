use kdl::{KdlEntry, KdlNode, KdlValue};

use super::*;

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

impl ValueSchema for i64 {
    fn from_kdl_value(value: &KdlValue) -> Option<Self> {
        value.as_integer()?.try_into().ok()
    }

    fn to_kdl_value(&self) -> KdlValue {
        KdlValue::Integer(i128::from(*self))
    }
}
impl ValueSchema for u32 {
    fn from_kdl_value(value: &KdlValue) -> Option<Self> {
        value.as_integer()?.try_into().ok()
    }

    fn to_kdl_value(&self) -> KdlValue {
        KdlValue::Integer(i128::from(*self))
    }
}
