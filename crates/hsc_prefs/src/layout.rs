use hyperkdl::{NodeContentsSchema, ValueSchema};

#[derive(Debug, Default, Clone, PartialEq, hyperkdl_derive::NodeContents, hyperkdl_derive::Doc)]
#[kdl(field_default = child)]
pub struct UiLayout {
    /// Sidebar style.
    #[kdl(proxy = hyperkdl::SingleArgument<hyperkdl::StringProxy>)]
    pub sidebar_style: SidebarStyle,

    /// Sidebar utility, serialized as a string because it uses types that are
    /// only defined in the `hyperspeedcube` crate.
    pub sidebar_utility: Option<String>,

    /// Dock state, serialized as a string because it uses types that are only
    /// defined in the `hyperspeedcube` crate.
    ///
    /// Also, it should be possible to make breaking changes to the dock state
    /// schema without breaking preferences.
    pub dock_state: DockState,
}

#[derive(strum::Display, strum::EnumString, Debug, Default, Copy, Clone, PartialEq, Eq, Hash)]
#[strum(serialize_all = "snake_case")]
pub enum SidebarStyle {
    Disabled,
    IconsOnly,
    #[default]
    IconsAndText,
}

impl SidebarStyle {
    pub fn is_shown(self) -> bool {
        self != SidebarStyle::Disabled
    }

    #[must_use]
    pub fn toggle_labels(self) -> Self {
        match self {
            SidebarStyle::Disabled => SidebarStyle::Disabled,
            SidebarStyle::IconsOnly => SidebarStyle::IconsAndText,
            SidebarStyle::IconsAndText => SidebarStyle::IconsOnly,
        }
    }
}

#[derive(Debug, Default, Clone, PartialEq, hyperkdl_derive::NodeContents)]
pub struct DockState {
    #[kdl(child("main_surface"))]
    pub main_surface: UiLayoutNode,
    #[kdl(children)]
    pub windows: Vec<FloatingWindow>,
}

#[derive(Debug, Clone, PartialEq, hyperkdl_derive::Node)]
#[kdl(name = "window", field_default = property)]
pub struct FloatingWindow {
    #[kdl(optional)]
    pub x: Option<f32>,
    #[kdl(optional)]
    pub y: Option<f32>,
    #[kdl(optional)]
    pub w: Option<f32>,
    #[kdl(optional)]
    pub h: Option<f32>,
    #[kdl(child("contents"))]
    pub contents: UiLayoutNode,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub enum UiLayoutNode {
    #[default]
    Empty,
    Leaf {
        active_tab: usize,
        tabs: Vec<String>,
    },
    SplitV {
        fraction: f32,
        top: Box<UiLayoutNode>,
        bottom: Box<UiLayoutNode>,
    },
    SplitH {
        fraction: f32,
        left: Box<UiLayoutNode>,
        right: Box<UiLayoutNode>,
    },
}

impl hyperkdl::NodeContentsSchema for UiLayoutNode {
    fn from_kdl_node_contents(
        node: &kdl::KdlNode,
        mut ctx: hyperkdl::DeserCtx<'_>,
    ) -> Option<Self> {
        let mut entries = node.entries().iter();
        let first = entries.next()?;
        if first.name().is_some() {
            return None;
        }
        // This could include so many more warnings for unused data but it
        // really doesn't matter.
        match expect_entry::<String>(node.span(), Some(first), ctx.reborrow(), None)?.as_str() {
            "Empty" => Some(Self::Empty),
            "Leaf" => Some(Self::Leaf {
                active_tab: expect_entry(node.span(), entries.next(), ctx, Some("active_tab"))?,
                tabs: node
                    .children()?
                    .nodes()
                    .iter()
                    .map(|node| node.name().value().to_string())
                    .collect(),
            }),
            "SplitV" => Some(Self::SplitV {
                fraction: expect_entry(node.span(), entries.next(), ctx.reborrow(), None)?,
                top: get_child_layout_node(node, ctx.reborrow(), "top"),
                bottom: get_child_layout_node(node, ctx, "bottom"),
            }),
            "SplitH" => Some(Self::SplitH {
                fraction: expect_entry(node.span(), entries.next(), ctx.reborrow(), None)?,
                left: get_child_layout_node(node, ctx.reborrow(), "left"),
                right: get_child_layout_node(node, ctx, "right"),
            }),
            _ => {
                ctx.warn_invalid(node.span());
                None
            }
        }
    }

    fn to_kdl_node_with_name(&self, node_name: &str) -> kdl::KdlNode {
        let mut node = kdl::KdlNode::new(node_name);
        let mut children = kdl::KdlDocument::new();
        let child_nodes = children.nodes_mut();
        match self {
            UiLayoutNode::Empty => node.push("Empty"),
            UiLayoutNode::Leaf { active_tab, tabs } => {
                node.push("Leaf");
                node.push(("active_tab", *active_tab as i128));
                child_nodes.extend(tabs.iter().map(|tab| kdl::KdlNode::new(&**tab)));
                node.set_children(children);
            }
            UiLayoutNode::SplitV {
                fraction,
                top,
                bottom,
            } => {
                node.push("SplitV");
                node.push(fraction.to_kdl_value());
                child_nodes.push(top.to_kdl_node_with_name("top"));
                child_nodes.push(bottom.to_kdl_node_with_name("bottom"));
                node.set_children(children);
            }
            UiLayoutNode::SplitH {
                fraction,
                left,
                right,
            } => {
                node.push("SplitH");
                node.push(fraction.to_kdl_value());
                child_nodes.push(left.to_kdl_node_with_name("left"));
                child_nodes.push(right.to_kdl_node_with_name("right"));
                node.set_children(children);
            }
        }
        node
    }
}

fn get_child_layout_node(
    node: &kdl::KdlNode,
    mut ctx: hyperkdl::DeserCtx<'_>,
    name: &str,
) -> Box<UiLayoutNode> {
    (|| {
        let child = node
            .children()?
            .nodes()
            .iter()
            .find(|child| child.name().value() == name)?;
        UiLayoutNode::from_kdl_node_contents(
            child,
            ctx.with(hyperkdl::KeyPathElem::Node(child.name())),
        )
    })()
    .map_or_default(Box::new)
}

fn expect_entry<T: hyperkdl::ValueSchema>(
    parent_span: hyperkdl::miette::SourceSpan,
    entry: Option<&kdl::KdlEntry>,
    mut ctx: hyperkdl::DeserCtx<'_>,
    expected_name: Option<&str>,
) -> Option<T> {
    let expected_str = || match expected_name {
        Some(s) => format!("property `{s}`"),
        None => "argument".to_string(),
    };

    let Some(entry) = entry else {
        ctx.warn(parent_span, format!("missing required {}", expected_str()));
        return None;
    };

    if entry.name().map(|name| name.value()) != expected_name {
        ctx.warn(entry.span(), format!("expected {}", expected_str()));
        return None;
    }

    T::from_kdl_entry(entry, ctx)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_layout() -> UiLayout {
        UiLayout {
            sidebar_style: SidebarStyle::IconsOnly,
            sidebar_utility: Some("cube_timer".to_owned()),
            dock_state: DockState {
                main_surface: UiLayoutNode::SplitH {
                    fraction: 0.25,
                    left: Box::new(UiLayoutNode::SplitV {
                        fraction: 0.6,
                        top: Box::new(UiLayoutNode::Leaf {
                            active_tab: 1,
                            tabs: vec!["Puzzle".to_owned(), "Inventory".to_owned()],
                        }),
                        bottom: Box::new(UiLayoutNode::Empty),
                    }),
                    right: Box::new(UiLayoutNode::Leaf {
                        active_tab: 0,
                        tabs: vec!["Settings".to_owned()],
                    }),
                },
                windows: vec![
                    FloatingWindow {
                        x: Some(10.5),
                        y: Some(-20.25),
                        w: Some(300.0),
                        h: Some(200.75),
                        contents: UiLayoutNode::Leaf {
                            active_tab: 0,
                            tabs: vec!["Puzzle".to_owned(), "Settings".to_owned()],
                        },
                    },
                    FloatingWindow {
                        x: Some(0.0),
                        y: Some(0.0),
                        w: Some(128.0),
                        h: Some(64.0),
                        contents: UiLayoutNode::Empty,
                    },
                ],
            },
        }
    }

    #[test]
    fn test_layout_serialization_roundtrip() {
        let layout = sample_layout();
        let node = layout.to_kdl_node_with_name("Basic");
        let serialized = node.to_string();
        let doc: kdl::KdlDocument = serialized.parse().unwrap_or_else(|err| {
            panic!("failed to parse serialized layout {serialized:?}: {err}")
        });

        let mut warnings = vec![];
        let parsed = UiLayout::from_kdl_node_contents(
            &doc.nodes()[0],
            hyperkdl::DeserCtx::new(&mut warnings),
        )
        .unwrap_or_else(|| {
            panic!("failed to deserialize layout {serialized:?} with warnings {warnings:?}")
        });

        assert!(warnings.is_empty(), "warnings: {warnings:?}");
        assert_eq!(parsed, layout);
    }
}
