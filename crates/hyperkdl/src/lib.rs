//! KDL serialization library.

/// Re-export of `kdl`.
pub use kdl;
/// Re-export of `miette`.
pub use miette;

mod ctx;
mod proxy_impl;
mod schema;
mod schema_impl;
pub mod util;

pub use ctx::*;
pub use proxy_impl::*;
pub use schema::*;

/// Generates an implementation of [`NodeContentsSchema`] for a target type `T`
/// via a proxy type that implements [`NodeContentsSchemaProxy<T>`].
#[macro_export]
macro_rules! impl_node_contents_schema_via_proxy {
    ($target:ty, $proxy:ty $(,)?) => {
        impl $crate::NodeContentsSchema for $target {
            fn from_kdl_node_contents(
                node: &$crate::kdl::KdlNode,
                ctx: $crate::DeserCtx<'_>,
            ) -> Option<Self> {
                <$proxy as $crate::NodeContentsSchemaProxy<$target>>::proxy_from_kdl_node_contents(
                    node, ctx,
                )
            }

            fn to_kdl_node_with_name(&self, node_name: &str) -> $crate::kdl::KdlNode {
                <$proxy as $crate::NodeContentsSchemaProxy<$target>>::proxy_to_kdl_node_with_name(
                    self, node_name,
                )
            }
        }
    };
}
