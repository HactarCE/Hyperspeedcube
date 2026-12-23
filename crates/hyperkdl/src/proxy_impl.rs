use std::marker::PhantomData;
use std::str::FromStr;

use kdl::{KdlDocument, KdlEntry, KdlNode, KdlValue};

use crate::{
    DeserCtx, DocSchema, DocSchemaProxy, KeyPathElem, NodeContentsSchema, NodeContentsSchemaProxy,
    NodeSchema, NodeSchemaProxy, ValueSchema, ValueSchemaProxy,
};

/// Proxy that forwards to the non-proxy implementation for `T`.
///
/// This is useful as a generic type, for example in [`ChildrenMap`], when a
/// type does not need proxying.
pub struct TrivialProxy;
impl<T: DocSchema> DocSchemaProxy<T> for TrivialProxy {
    fn proxy_from_kdl_doc(doc: &KdlDocument, ctx: crate::DeserCtx<'_>) -> Option<T> {
        T::from_kdl_doc(doc, ctx)
    }

    fn proxy_to_kdl_doc(value: &T) -> KdlDocument {
        value.to_kdl_doc()
    }
}
impl<T: ValueSchema> ValueSchemaProxy<T> for TrivialProxy {
    fn proxy_from_kdl_value(value: &KdlValue) -> Option<T> {
        T::from_kdl_value(value)
    }

    fn proxy_to_kdl_value(value: &T) -> KdlValue {
        value.to_kdl_value()
    }
}
impl<T: NodeSchema> NodeSchemaProxy<T> for TrivialProxy {
    fn proxy_from_kdl_node(node: &KdlNode, ctx: crate::DeserCtx<'_>) -> Option<T> {
        T::from_kdl_node(node, ctx)
    }

    fn proxy_to_kdl_node(value: &T) -> KdlNode {
        value.to_kdl_node()
    }
}
impl<T: NodeContentsSchema> NodeContentsSchemaProxy<T> for TrivialProxy {
    fn proxy_from_kdl_node_contents(node: &KdlNode, ctx: crate::DeserCtx<'_>) -> Option<T> {
        T::from_kdl_node_contents(node, ctx)
    }

    fn proxy_to_kdl_node_with_name(value: &T, node_name: &str) -> KdlNode {
        value.to_kdl_node_with_name(node_name)
    }
}

impl<T, P> ValueSchemaProxy<Option<T>> for Option<P>
where
    P: ValueSchemaProxy<T>,
{
    fn proxy_from_kdl_value(value: &KdlValue) -> Option<Option<T>> {
        if value.is_null() {
            Some(None)
        } else {
            P::proxy_from_kdl_value(value).map(Some)
        }
    }

    fn proxy_to_kdl_value(value: &Option<T>) -> KdlValue {
        match value {
            Some(value) => P::proxy_to_kdl_value(value),
            None => KdlValue::Null,
        }
    }
}

/// Wrapper that converts a [`ValueSchemaProxy`] to a
/// [`NodeContentsSchemaProxy`].
pub struct SingleArgument<P = TrivialProxy>(PhantomData<P>);
impl<T, P: ValueSchemaProxy<T>> NodeContentsSchemaProxy<T> for SingleArgument<P> {
    fn proxy_from_kdl_node_contents(node: &KdlNode, mut ctx: DeserCtx<'_>) -> Option<T> {
        P::proxy_from_kdl_entry(
            single_argument_of_node(node, ctx.reborrow())?,
            ctx.with(KeyPathElem::Argument(0)),
        )
    }

    fn proxy_to_kdl_node_with_name(value: &T, node_name: &str) -> KdlNode {
        let mut node = KdlNode::new(node_name);
        node.entries_mut()
            .push(KdlEntry::new(P::proxy_to_kdl_value(value)));
        node
    }
}

/// Proxy that serializes as a string, using [`ToString`] and [`FromStr`].
pub struct StringProxy;
impl<T: ToString + FromStr> ValueSchemaProxy<T> for StringProxy {
    fn proxy_from_kdl_value(value: &KdlValue) -> Option<T> {
        value.as_string()?.parse().ok()
    }

    fn proxy_to_kdl_value(value: &T) -> KdlValue {
        KdlValue::String(value.to_string())
    }
}

/// Proxy that serializes/deserializes a `Vec` from arguments.
pub struct ArgList<VP = TrivialProxy>(PhantomData<VP>);
impl<V, VP> NodeContentsSchemaProxy<Vec<V>> for ArgList<VP>
where
    VP: ValueSchemaProxy<V>,
{
    fn proxy_from_kdl_node_contents(node: &KdlNode, mut ctx: DeserCtx<'_>) -> Option<Vec<V>> {
        let mut ret = vec![];

        let mut arg_index = 0;
        for entry in node.entries() {
            match entry.name() {
                Some(_) => ctx.warn_unused_entry(&mut arg_index, entry),
                None => {
                    ret.extend(VP::proxy_from_kdl_entry(
                        entry,
                        ctx.with(KeyPathElem::Argument(arg_index)),
                    ));
                    arg_index += 1;
                }
            }
        }

        if let Some(children) = node.children() {
            ctx.warn_unused_children(children.span());
        }

        Some(ret)
    }

    fn proxy_to_kdl_node_with_name(value: &Vec<V>, node_name: &str) -> KdlNode {
        let mut node = KdlNode::new(node_name);

        for elem in value {
            node.push(VP::proxy_to_kdl_value(elem));
        }

        node
    }
}

/// Proxy that serializes/deserializes a `Vec` or other list-like structure from
/// child nodes.
pub struct ChildrenList<T, VP = TrivialProxy>(PhantomData<(T, VP)>);
impl<V, VP, T> DocSchemaProxy<T> for ChildrenList<T, VP>
where
    VP: NodeSchemaProxy<V>,
    T: FromIterator<V>,
    for<'a> &'a T: IntoIterator<Item = &'a V>,
{
    fn proxy_from_kdl_doc(doc: &KdlDocument, mut ctx: DeserCtx<'_>) -> Option<T> {
        Some(
            doc.nodes()
                .iter()
                .filter_map(|node| {
                    let ctx = ctx.with(KeyPathElem::Node(node.name()));
                    VP::proxy_from_kdl_node(node, ctx)
                })
                .collect(),
        )
    }

    fn proxy_to_kdl_doc(value: &T) -> KdlDocument {
        doc_from_nodes(value.into_iter().map(VP::proxy_to_kdl_node))
    }
}
impl<V, VP, T> NodeContentsSchemaProxy<T> for ChildrenList<T, VP>
where
    VP: NodeSchemaProxy<V>,
    T: FromIterator<V>,
    for<'a> &'a T: IntoIterator<Item = &'a V>,
{
    fn proxy_from_kdl_node_contents(node: &KdlNode, mut ctx: DeserCtx<'_>) -> Option<T> {
        ctx.warn_all_entries_unused(node);
        node.children()
            .and_then(|children| Self::proxy_from_kdl_doc(children, ctx))
    }

    fn proxy_to_kdl_node_with_name(value: &T, node_name: &str) -> KdlNode {
        node_with_children(node_name, Self::proxy_to_kdl_doc(value))
    }
}

/// Proxy that serializes/deserializes a `HashMap`, `BTreeMap`, or other
/// map-like structure from child nodes.
pub struct ChildrenMap<T, VP = TrivialProxy>(PhantomData<(T, VP)>);
impl<K, V, VP, T> DocSchemaProxy<T> for ChildrenMap<T, VP>
where
    for<'a> K: From<&'a str>,
    K: ToString,
    VP: NodeContentsSchemaProxy<V>,
    T: FromIterator<(K, V)>,
    for<'a> &'a T: IntoIterator<Item = (&'a K, &'a V)>,
{
    fn proxy_from_kdl_doc(doc: &KdlDocument, mut ctx: DeserCtx<'_>) -> Option<T> {
        Some(
            doc.nodes()
                .iter()
                .filter_map(|node| {
                    let ctx = ctx.with(KeyPathElem::Node(node.name()));
                    let key = K::from(node.name().value());
                    let value = VP::proxy_from_kdl_node_contents(node, ctx)?;
                    Some((key, value))
                })
                .collect(),
        )
    }

    fn proxy_to_kdl_doc(value: &T) -> KdlDocument {
        doc_from_nodes(
            value
                .into_iter()
                .map(|(k, v)| VP::proxy_to_kdl_node_with_name(v, &k.to_string())),
        )
    }
}
impl<K, V, VP, T> NodeContentsSchemaProxy<T> for ChildrenMap<T, VP>
where
    for<'a> K: From<&'a str>,
    K: ToString,
    VP: NodeContentsSchemaProxy<V>,
    T: FromIterator<(K, V)>,
    for<'a> &'a T: IntoIterator<Item = (&'a K, &'a V)>,
{
    fn proxy_from_kdl_node_contents(node: &KdlNode, mut ctx: crate::DeserCtx<'_>) -> Option<T> {
        ctx.warn_all_entries_unused(node);
        node.children()
            .and_then(|children| Self::proxy_from_kdl_doc(children, ctx))
    }

    fn proxy_to_kdl_node_with_name(value: &T, node_name: &str) -> KdlNode {
        node_with_children(node_name, Self::proxy_to_kdl_doc(value))
    }
}

fn single_argument_of_node<'a>(node: &'a KdlNode, mut ctx: DeserCtx<'_>) -> Option<&'a KdlEntry> {
    let mut ret = None;
    let mut arg_index = 0;
    for entry in node.entries() {
        if entry.name().is_none() && ret.is_none() {
            ret = Some(entry);
        } else {
            ctx.warn_unused_entry(&mut arg_index, entry);
        }
    }
    ret
}

fn node_with_children(node_name: &str, children: KdlDocument) -> KdlNode {
    let mut node = KdlNode::new(node_name);
    node.set_children(children);
    node
}

fn doc_from_nodes(nodes: impl IntoIterator<Item = KdlNode>) -> KdlDocument {
    let mut doc = KdlDocument::new();
    *doc.nodes_mut() = nodes.into_iter().collect();
    doc
}
