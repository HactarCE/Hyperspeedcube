//! Utility functions, exposed for other crates.

use std::fmt;

/// Removes a `version <version_number>` node and returns the value, or
/// returns `None` if the node is absent or does not contian an integer.
pub fn remove_version_number(
    doc: &mut kdl::KdlDocument,
) -> Option<(i128, hyperkdl::miette::SourceSpan)> {
    let nodes = doc.nodes_mut();
    let version_node_index = nodes
        .iter_mut()
        .position(|node| node.name().value() == "version")?;
    let version_node = nodes.remove(version_node_index);
    let version_number = version_node.entries().iter().next()?.value().as_integer()?;
    Some((version_number, version_node.span()))
}

/// Removes a version number using [`remove_version_number()`], then returns
/// an error if it is present _and_ not equal to `expected_version`. Returns
/// `Ok(())` if it is absent _or_ equal to `expected_version`.
///
/// Use this when deserializing a document with an known expected version.
pub fn remove_expected_version_number_if_present(
    doc: &mut kdl::KdlDocument,
    expected_version: i128,
) -> Result<(), UnexpectedVersion> {
    if let Some((version, _)) = remove_version_number(doc)
        && version != expected_version
    {
        Err(UnexpectedVersion(version))
    } else {
        Ok(())
    }
}

/// Unexpected version number error.
#[derive(Debug, Default, Copy, Clone, PartialEq, Eq, Hash)]
pub struct UnexpectedVersion(i128);
impl std::error::Error for UnexpectedVersion {}
impl fmt::Display for UnexpectedVersion {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "unexpected version `{}`", self.0)
    }
}
