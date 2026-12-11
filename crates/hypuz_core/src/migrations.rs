use std::fmt;
use std::sync::Arc;

use eyre::Result;
use hypuz_notation::Node;

/// Migration for color names.
#[derive(Clone)]
pub struct ColorMigration {
    /// Migration function for a color name.
    pub migrate_color: Arc<dyn Send + Sync + Fn(String) -> Result<String>>,
}

impl fmt::Debug for ColorMigration {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ColorMigration").finish_non_exhaustive()
    }
}

/// Migration for puzzle notation.
#[derive(Clone)]
pub struct TwistMigration {
    /// Migration function for a whole notation string.
    pub migrate_notation_str: Arc<dyn Send + Sync + Fn(String) -> Result<String>>,
}

impl fmt::Debug for TwistMigration {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("TwistMigration").finish_non_exhaustive()
    }
}

impl TwistMigration {
    /// Migrates each move and rotation in a notation string using the provided
    /// function and returns the new string.
    ///
    /// If the provided closure returns `None`, then the node is left unchanged.
    /// The closure will only be passed moves and rotations (not including
    /// megaminx/square-1 moves).
    pub fn try_migrate_notation_by_leaf<E>(
        s: &str,
        mut try_migrate_leaf: impl FnMut(Node) -> Result<Option<String>, E>,
    ) -> Result<String, E> {
        use hypuz_notation::spanned::{Node, RepeatableNode};

        let parse_result =
            hypuz_notation::spanned::parse_notation(s, hypuz_notation::Features::MAXIMAL);
        let Some(node_list) = parse_result.into_output() else {
            return Ok(s.to_string()); // total parse failure
        };

        let mut replacements = vec![];

        let mut stack = vec![&node_list];
        while let Some(node_list) = stack.pop() {
            for spanned_node in &node_list.0 {
                match &spanned_node.inner {
                    old_node @ Node::Repeatable { inner, .. } => match &inner.inner {
                        RepeatableNode::Group { contents, .. } => stack.push(&contents.inner),
                        RepeatableNode::BinaryGroup { contents, .. } => stack.extend(contents),
                        _ => {
                            if let Some(new_node) = try_migrate_leaf(old_node.to_unspanned(s))? {
                                replacements.push((spanned_node.span, new_node));
                            }
                        }
                    },
                    Node::Pause
                    | Node::Sq1Move(_)
                    | Node::MegaminxScrambleMove(_)
                    | Node::Error => (),
                }
            }
        }

        Ok(replace_spans_in_str(s, &replacements))
    }
}

fn replace_spans_in_str(source: &str, replacements: &[(hypuz_notation::Span, String)]) -> String {
    let mut ret = String::new();
    let mut i = 0;
    for (span, new_text) in replacements {
        ret.push_str(&source[i..span.start]);
        ret.push_str(new_text);
        i = span.end;
    }
    ret.push_str(&source[i..]);
    ret
}
