//! KDL serialization library.

/// Re-export of `kdl`.
pub use kdl;
/// Re-export of `miette`.
pub use miette;

mod ctx;
mod proxy_impl;
mod schema;
mod schema_impl;

pub use ctx::*;
pub use proxy_impl::*;
pub use schema::*;
