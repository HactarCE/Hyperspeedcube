use hypuz_core::{Axis, Names};

use crate::{NamedPoint, NamedPointSet};

/// Twist [family] that consists of an axis to twist (the "primary" axis)
/// followed by a set of axes (the "secondary" axes) that is setwise-stabilized
/// by the rotation.
///
/// This is commonly used for 4D puzzles as a compact alternative to [constraint
/// notation]. In this case, the **primary vector** is defined as the axis
/// vector of the primary axis and the **secondary vector** is defined as the
/// sum of the axis vectors of the secondary axes. The twist is then a clockwise
/// rotation around the plane spanned by the primary vector and the secondary
/// vector.
///
/// [family]: hypuz_notation::Transform::family
/// [constraint notation]: hypuz_notation::Transform::constraints
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct StabilizerFamily {
    /// Primary axis, which is twisted.
    pub primary: Axis,
    /// Secondary named point set, which are setwise-stabilized by the twist.
    pub secondary: NamedPointSet,
}

impl StabilizerFamily {
    /// Returns the name for the stabilizer family, in human-friendly notation.
    pub fn name(
        &self,
        axis_names: &Names<Axis>,
        named_point_names: &Names<NamedPoint>,
        separator: &str,
    ) -> String {
        let primary = &axis_names[self.primary];
        if named_point_names.is_empty() {
            primary.to_string()
        } else {
            let secondary = self.secondary.name(named_point_names, separator);
            format!("{primary}{separator}{secondary}")
        }
    }
}
