use pretty_assertions::assert_eq;
use proptest::prelude::*;

use crate::*;

#[test]
fn test_constraint_set() {
    let mut cfg = Features::default();

    let expected = NodeList(vec![
        Move::new((), "R", Some([("F", "U")].into_iter().collect()), 1).into(),
    ]);
    assert_eq!(expected, parse_notation("R{ F -> U }", cfg).unwrap());
    assert_eq!(expected, parse_notation("R{F->U}", cfg).unwrap());
    assert_eq!(expected.to_string(), "R{F->U}");

    cfg.transform_constraints = false;
    parse_notation("R{ F -> U }", cfg).unwrap_err();
}

#[test]
fn test_nested_notation() {
    let cfg = Features::default();

    let expected = NodeList(vec![
        Group::new_simple(NodeList(vec![
            Move::new(
                LayerPrefix {
                    invert: true,
                    contents: Some(LayerPrefixContents::Single(Layer::new(2).unwrap())),
                },
                "aC",
                None,
                16,
            )
            .into(),
            Rotation::new("", None, 1).into(),
            BinaryGroup {
                kind: BinaryGroupKind::Commutator,
                lhs: NodeList(vec![Rotation::new("yx", None, -1).into()]),
                rhs: NodeList(vec![
                    Rotation::new(
                        "U",
                        Some(vec![("a", "j").into(), ("q", "r").into()].into()),
                        -1,
                    )
                    .into(),
                    Move::new(!LayerPrefix::default(), "IUR", None, 16).into(),
                ]),
                multiplier: Multiplier(-42),
            }
            .into(),
        ]))
        .into(),
    ]);

    assert_eq!(
        expected.to_string(),
        "(~2aC16 @ [@yx', @U{a->j,q->r}' ~IUR16]42')",
    );

    // with normal spaces
    assert_eq!(
        expected,
        parse_notation("(~2aC16 @ [@yx', @U{a->j, q->r}' ~IUR16]42')", cfg).unwrap()
    );

    // with minimal spaces
    assert_eq!(
        expected,
        parse_notation("(~2aC16 @ [@yx',@U{a->j,q->r}' ~IUR16]42')", cfg,).unwrap()
    );

    // with extra spaces
    assert_eq!(
        expected,
        parse_notation(
            "  (  ~2aC16  @  [  @yx'  ,  @U{  a  ->  j  ,  q  ->  r  }'  ~IUR16  ]42'  )  ",
            cfg,
        )
        .unwrap()
    );
}

#[test]
fn test_notation_errors() {
    let cfg = Features::MAXIMAL;

    parse_notation("R [F -> U]", cfg).expect_err("space between family and bracketed transform");
    parse_notation("-2R", cfg).expect_err("negative simple layer");
    parse_notation("{-2-4}R", cfg).expect_err("negative HSC1 layer range");

    // spaces in bad places
    parse_notation("(~2 aC16 @ [@yx',@U[1 j]' ~IUR16]42')", cfg).expect_err("space after tilde");
    parse_notation("(~2 aC16 @ [@yx',@U[1 j]' ~IUR16]42')", cfg).expect_err("space after layer");
    parse_notation("(~2aC16 @ [@yx ',@U[1 j]' ~IUR16]42')", cfg).expect_err("lone multiplier");
    parse_notation("(~2aC16 @ [@yx',@U[1 j]' ~IUR16] 42')", cfg)
        .expect_err("space before multiplier");
    parse_notation("(~2aC16 @ [@yx',@U[1 j]' ~IUR16]4 2')", cfg).expect_err("lone multiplier");

    // missing spaces
    parse_notation("(~2aC16@ [@yx',@U[1 j]' ~IUR16]42')", cfg).expect_err("no space before @");
    parse_notation("(~2aC16 @[@yx',@U[1 j]' ~IUR16]42')", cfg)
        .expect_err("brackets inside rotation transform");

    parse_notation("(~2aC16 @ [@yx',,@U[1 j]' ~IUR16]42')", cfg).expect_err("extra comma");
    parse_notation("(~2aC16 @ [@yx',@U[1 j]',~IUR16]42')", cfg).expect_err("extra comma");
}

impl Arbitrary for Node {
    type Parameters = ();

    fn arbitrary_with((): Self::Parameters) -> Self::Strategy {
        let leaf_node = prop_oneof![
            Move::arbitrary().prop_map_into(),
            Rotation::arbitrary().prop_map_into(),
            Just(Node::Pause),
            Sq1Move::arbitrary().prop_map_into(),
            MegaminxScrambleMove::arbitrary().prop_map_into(),
        ];

        leaf_node
            .prop_recursive(
                3,  // 3 levels deep
                20, // max size of 20 nodes
                4,  // 4 items per collection
                |inner| {
                    let node_list = prop::collection::vec(inner.clone(), 0..10).prop_map(NodeList);
                    prop_oneof![
                        (
                            GroupKind::arbitrary(),
                            node_list.clone(),
                            Multiplier::arbitrary()
                        )
                            .prop_map(|(kind, contents, multiplier)| {
                                Group {
                                    kind,
                                    contents,
                                    multiplier,
                                }
                                .into()
                            }),
                        (
                            BinaryGroupKind::arbitrary(),
                            node_list.clone(),
                            node_list,
                            Multiplier::arbitrary()
                        )
                            .prop_map(|(kind, lhs, rhs, multiplier)| {
                                BinaryGroup {
                                    kind,
                                    lhs,
                                    rhs,
                                    multiplier,
                                }
                                .into()
                            }),
                    ]
                },
            )
            .boxed()
    }

    type Strategy = BoxedStrategy<Self>;
}

impl Arbitrary for Move {
    type Parameters = ();

    fn arbitrary_with((): Self::Parameters) -> Self::Strategy {
        use crate::charsets::FAMILY_REGEX;

        (
            LayerPrefix::arbitrary(),
            FAMILY_REGEX.boxed(), // not sure why `.boxed()` is necessary
            Option::<ConstraintSet>::arbitrary(),
            Multiplier::arbitrary(),
        )
            .prop_map(|(layers, family, constraints, multiplier)| Move {
                layers,
                transform: Transform::new(family, constraints),
                multiplier,
            })
            .boxed()
    }

    type Strategy = BoxedStrategy<Self>;
}

impl Arbitrary for Rotation {
    type Parameters = ();

    fn arbitrary_with((): Self::Parameters) -> Self::Strategy {
        use crate::charsets::FAMILY_REGEX;

        (
            prop_oneof![Just(String::new()), FAMILY_REGEX.boxed()],
            Option::<ConstraintSet>::arbitrary(),
            Multiplier::arbitrary(),
        )
            .prop_map(|(family, constraints, multiplier)| Rotation {
                transform: Transform::new(family, constraints),
                multiplier,
            })
            .boxed()
    }

    type Strategy = BoxedStrategy<Self>;
}

impl Arbitrary for ConstraintSet {
    type Parameters = ();

    fn arbitrary_with((): Self::Parameters) -> Self::Strategy {
        prop::collection::vec(Constraint::arbitrary(), 0..=3)
            .prop_map_into()
            .boxed()
    }

    type Strategy = BoxedStrategy<Self>;
}

impl Arbitrary for Constraint {
    type Parameters = ();

    fn arbitrary_with((): Self::Parameters) -> Self::Strategy {
        use crate::charsets::FAMILY_REGEX;

        let family = FAMILY_REGEX.prop_map_into();
        prop_oneof![
            (family.clone(), family.clone()).prop_map(|(a, b)| Constraint::FromTo([a, b])),
            (family.clone(), family.clone()).prop_map(|(a, b)| Constraint::Swap([a, b])),
            family.prop_map(Constraint::Fix)
        ]
        .boxed()
    }

    type Strategy = BoxedStrategy<Self>;
}

proptest! {
    #[test]
    fn proptest_notation_roundtrip(node_list: NodeList) {
        assert_notation_roundtrip(node_list);
    }
}

fn assert_notation_roundtrip(node_list: NodeList) {
    let features = Features::MAXIMAL;
    assert_eq!(
        parse_notation(&node_list.to_string(), features),
        Ok(node_list),
    );
}

#[test]
fn test_resolve_signed_layer() {
    assert_eq!(None, resolve_signed_layer(3, true, -4));
    assert_eq!(Some(1), resolve_signed_layer(3, true, -3));
    assert_eq!(Some(2), resolve_signed_layer(3, true, -2));
    assert_eq!(Some(3), resolve_signed_layer(3, true, -1));
    assert_eq!(Some(1), resolve_signed_layer(3, true, 1));
    assert_eq!(Some(2), resolve_signed_layer(3, true, 2));
    assert_eq!(Some(3), resolve_signed_layer(3, true, 3));
    assert_eq!(None, resolve_signed_layer(3, true, 4));

    assert_eq!(None, resolve_signed_layer(3, false, -4));
    assert_eq!(None, resolve_signed_layer(3, false, -3));
    assert_eq!(None, resolve_signed_layer(3, false, -2));
    assert_eq!(None, resolve_signed_layer(3, false, -1));
    assert_eq!(Some(1), resolve_signed_layer(3, false, 1));
    assert_eq!(Some(2), resolve_signed_layer(3, false, 2));
    assert_eq!(Some(3), resolve_signed_layer(3, false, 3));
    assert_eq!(None, resolve_signed_layer(3, false, 4));
}

proptest! {
    #[test]
    fn proptest_resolve_signed_layer_no_panic(layers_info: AxisLayersInfo, signed_layer: SignedLayer) {
        layers_info.resolve(signed_layer); // don't panic!
    }

    #[test]
    fn proptest_resolve_signed_layer_range_no_panic(layers_info: AxisLayersInfo, range: [SignedLayer; 2]) {
        layers_info.resolve_range(range); // don't panic!
    }

    #[test]
    fn proptest_resolve_signed_layer_range_correctness(
        max_layer in 1..=5_u16,
        allow_negatives: bool,
        lo in prop_oneof![-10..=-1_i16, 1..=10_i16],
        hi in prop_oneof![-10..=-1_i16, 1..=10_i16],
    ) {
        let layers_info = AxisLayersInfo {
            max_layer,
            allow_negatives,
        };
        let lo = SignedLayer::new(lo).unwrap();
        let hi = SignedLayer::new(hi).unwrap();
        let actual: Vec<Layer> = layers_info.resolve_range([lo, hi])
            .map(|range| range.into_iter().collect())
            .unwrap_or_default();

        let expected = if (lo <= 0 || hi <= 0) && !allow_negatives {
            vec![]
        } else {
            let mut lo = lo.to_i16();
            if lo < 0 {
                lo = layers_info.max_layer as i16 + lo + 1;
            }
            let mut hi = hi.to_i16();
            if hi < 0 {
                hi = layers_info.max_layer as i16 + hi + 1;
            }
            (std::cmp::min(lo, hi)..=std::cmp::max(lo, hi))
                .filter(|x| (1..=layers_info.max_layer as i16).contains(x))
                .map(|i| Layer::new(i as u16).unwrap())
                .collect()
        };

        assert_eq!(expected, actual);
    }
}

#[test]
fn test_layer_prefix_contents_to_ranges() {
    fn to_ranges(
        contents: LayerPrefixContents,
        max_layer: u16,
        allow_negatives: bool,
    ) -> Vec<[u16; 2]> {
        contents
            .to_ranges(AxisLayersInfo {
                max_layer,
                allow_negatives,
            })
            .into_iter()
            .map(|r| [r.start().to_u16(), r.end().to_u16()])
            .collect()
    }

    let single = |i| LayerPrefixContents::Single(Layer::new(i).unwrap());

    let range = |i, j| {
        LayerPrefixContents::Range(LayerRange::new(
            Layer::new(i).unwrap(),
            Layer::new(j).unwrap(),
        ))
    };

    let empty: Vec<[u16; 2]> = vec![];

    for b in [false, true] {
        assert_eq!(to_ranges(single(1), 5, b), vec![[1, 1]]);
        assert_eq!(to_ranges(single(2), 5, b), vec![[2, 2]]);
        assert_eq!(to_ranges(single(5), 5, b), vec![[5, 5]]);
        assert_eq!(to_ranges(single(6), 5, b), empty);

        assert_eq!(to_ranges(range(1, 3), 5, b), vec![[1, 3]]);
        assert_eq!(to_ranges(range(2, 4), 5, b), vec![[2, 4]]);
        assert_eq!(to_ranges(range(2, 10), 5, b), vec![[2, 5]]);
        assert_eq!(to_ranges(range(5, 10), 5, b), vec![[5, 5]]);
        assert_eq!(to_ranges(range(6, 10), 5, b), empty);
    }
}

fn resolve_signed_layer(max_layer: u16, allow_negatives: bool, layer: i16) -> Option<u16> {
    AxisLayersInfo {
        max_layer,
        allow_negatives,
    }
    .resolve(SignedLayer::new(layer).unwrap())
    .map(|l| l.to_u16())
}

#[test]
fn test_notation_recovery() {
    use crate::spanned::{Node, RepeatableNode};

    fn is_move(node: &Node) -> bool {
        matches!(node, Node::Repeatable { inner, .. } if matches!(**inner, RepeatableNode::Move(_)))
    }
    fn is_error(node: &Node) -> bool {
        matches!(node, Node::Error)
    }
    fn is_group(node: &Node) -> bool {
        matches!(node, Node::Repeatable { inner, .. } if matches!(**inner, RepeatableNode::Group { .. }))
    }
    fn is_sq1(node: &Node) -> bool {
        matches!(node, Node::Sq1Move(_))
    }
    fn group_nodes(node: Node) -> Vec<Node> {
        match node {
            Node::Repeatable { inner, .. } => match &*inner {
                RepeatableNode::Group { contents, .. } => contents
                    .inner
                    .0
                    .iter()
                    .map(|node| node.inner.clone())
                    .collect(),
                _ => panic!("not a group"),
            },
            _ => panic!("not a repeatable node"),
        }
    }

    let parse = |s| {
        let (output, errors) =
            crate::spanned::parse_notation(s, Features::MAXIMAL).into_output_errors();
        (
            output.map(|list| {
                list.0
                    .into_iter()
                    .map(|node| node.inner)
                    .collect::<Vec<_>>()
            }),
            errors,
        )
    };

    // Invalid node between valid nodes.
    let (output, errors) = parse("R %F U");
    assert!(!errors.is_empty());
    let nodes = output.unwrap();
    assert_eq!(nodes.len(), 3);
    assert!(is_move(&nodes[0]));
    assert!(is_error(&nodes[1]));
    assert!(is_move(&nodes[2]));

    // Bracketed transform with the wrong delimiter is one error.
    let (output, errors) = parse("R [F -> U] U");
    assert!(!errors.is_empty());
    let nodes = output.unwrap();
    assert_eq!(nodes.len(), 3);
    assert!(is_move(&nodes[0]));
    assert!(is_error(&nodes[1]));
    assert!(is_move(&nodes[2]));

    // Unclosed delimiter recovers to the end of the word.
    let (output, errors) = parse("R{F->}");
    assert!(!errors.is_empty());
    let nodes = output.unwrap();
    assert_eq!(nodes.len(), 1);
    assert!(is_error(&nodes[0]));

    // Recovery also works inside groups.
    for input in ["(R %F U)", "(R [F -> U] U)"] {
        let (output, errors) = parse(input);
        assert!(!errors.is_empty(), "{input}");
        let nodes = output.unwrap();
        assert_eq!(nodes.len(), 1, "{input}");
        let group = group_nodes(nodes.into_iter().next().unwrap());
        assert_eq!(group.len(), 3, "{input}");
        assert!(is_move(&group[0]), "{input}");
        assert!(is_error(&group[1]), "{input}");
        assert!(is_move(&group[2]), "{input}");
    }

    // A malformed constraint is recovered as one error in place of its node.
    let (output, errors) = parse("(R{F->} U)");
    assert!(!errors.is_empty());
    let nodes = output.unwrap();
    assert_eq!(nodes.len(), 1);
    let group = group_nodes(nodes.into_iter().next().unwrap());
    assert_eq!(group.len(), 2);
    assert!(is_error(&group[0]));
    assert!(is_move(&group[1]));

    // Valid group with a space before its closing delimiter still parses.
    let (output, errors) = parse("(R U )");
    assert!(errors.is_empty());
    let nodes = output.unwrap();
    assert_eq!(nodes.len(), 1);
    assert!(is_group(&nodes[0]));

    // Square-1 notation still parses even though recovery is allowed inside
    // groups.
    let (output, errors) = parse("(0,0)");
    assert!(errors.is_empty());
    let nodes = output.unwrap();
    assert_eq!(nodes.len(), 1);
    assert!(is_sq1(&nodes[0]));

    let (output, errors) = parse("((0,0) R)");
    assert!(errors.is_empty());
    let nodes = output.unwrap();
    assert_eq!(nodes.len(), 1);
    let group = group_nodes(nodes.into_iter().next().unwrap());
    assert_eq!(group.len(), 2);
    assert!(is_sq1(&group[0]));
    assert!(is_move(&group[1]));
}
