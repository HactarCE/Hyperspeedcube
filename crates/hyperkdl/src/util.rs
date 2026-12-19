//! Utility functions, exposed for other crates.

use std::fmt;

/// Error returned when deserializing a versioned file format fails.
#[derive(thiserror::Error, Debug)]
pub enum VersionedKdlError {
    /// Missing version number
    #[error("missing version number")]
    MissingVersion,
    /// Unsupported version number
    #[error("unsupported version number")]
    UnsupportedVersion,
    /// Unexpected version number
    #[error("{0}")]
    UnexpectedVersion(#[from] UnexpectedVersion),
    /// Unexpected version number
    #[error("{0}")]
    Kdl(#[from] kdl::KdlError),
}

/// Removes a magic string from the beginning of the file if it is present, or
/// does nothing if the magic string is absent.
pub fn remove_magic_string_if_present(doc: &mut kdl::KdlDocument, magic_string: &str) {
    let nodes = doc.nodes_mut();
    if let Some(first_node) = nodes.first()
        && first_node.name().value() == magic_string
    {
        nodes.remove(0);
    }
}

/// Removes a `version <version_number>` node and returns the value, or
/// returns `None` if the node is absent or does not contian an integer.
pub fn remove_version_number(doc: &mut kdl::KdlDocument) -> Option<(i128, miette::SourceSpan)> {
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
