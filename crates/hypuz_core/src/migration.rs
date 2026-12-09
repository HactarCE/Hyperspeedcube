use std::fmt;
use std::sync::Arc;

use eyre::Result;
use hsc_cli_types::catalog_id::CatalogId;
use hypuz_notation::Node;

use crate::{CatalogObject, Puzzle};

/// Migration from an old puzzle ID to a new puzzle ID, including optional
/// migrations for twist notation.
///
/// The puzzles are expected to be isomorphic.
///
/// If `src_id` and `dst_id` are the same, then the puzzle does not need
/// migration.
pub struct PuzzleMigration {
    /// Original puzzle ID.
    pub original_id: CatalogId,
    /// Puzzle after all migrations.
    pub puzzle: Arc<Puzzle>,
    /// Migrations to apply to twists, if any.
    pub twist_migrations: Vec<TwistMigrationFn>,
}

/// Function that takes a notation string and updates it to use a newer version
/// of the notation.
pub type TwistMigrationFn = Arc<dyn Send + Sync + Fn(String) -> Result<String>>;

impl fmt::Debug for PuzzleMigration {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("TwistMigrator")
            .field("original_id", &self.original_id)
            .field("puzzle", &self.puzzle)
            .finish_non_exhaustive()
    }
}

impl From<Arc<Puzzle>> for PuzzleMigration {
    fn from(puzzle: Arc<Puzzle>) -> Self {
        PuzzleMigration::new_trivial(puzzle)
    }
}

impl PuzzleMigration {
    /// Constructs a trivial migration, where the old puzzle ID and new puzzle
    /// ID are the same and there are no twist migrations.
    pub fn new_trivial(puzzle: Arc<Puzzle>) -> Self {
        Self {
            original_id: puzzle.id().clone(),
            puzzle,
            twist_migrations: vec![],
        }
    }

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
        ret.push_str(&new_text);
        i = span.end;
    }
    ret.push_str(&source[i..]);
    ret
}
