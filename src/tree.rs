//! Layout tree model and column-math for the equalization actions.
//!
//! The layout model is column based: the top-level chain of `right` splits
//! defines vertical columns; `down` splits inside a column stack its panes.

use serde::Deserialize;

/// Skip ratio updates that differ by less than this to avoid layout jitter.
pub const TOL: f64 = 1e-3;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Direction {
    Right,
    Down,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Node {
    Pane {
        pane_id: Option<String>,
    },
    Split {
        direction: Direction,
        #[serde(default)]
        ratio: Option<f64>,
        first: Box<Node>,
        second: Box<Node>,
    },
}

#[derive(Debug, Deserialize)]
pub struct Exported {
    #[serde(default)]
    pub zoomed: bool,
    #[serde(default)]
    pub focused_pane_id: Option<String>,
    #[serde(default)]
    pub root: Option<Node>,
}

/// One planned `layout.set_split_ratio` update.
#[derive(Debug, Clone, PartialEq)]
pub struct Target {
    /// Server convention: false = first child, true = second child.
    pub path: Vec<bool>,
    pub ratio: f64,
    pub current: Option<f64>,
}

/// Number of columns under a node: `right` splits split the chain, anything
/// else (pane or `down` subtree) is a single column.
pub fn count_columns(node: &Node) -> usize {
    match node {
        Node::Pane { .. } => 1,
        Node::Split {
            direction: Direction::Right,
            first,
            second,
            ..
        } => count_columns(first) + count_columns(second),
        Node::Split { .. } => 1,
    }
}

pub fn count_panes(node: &Node) -> usize {
    match node {
        Node::Pane { .. } => 1,
        Node::Split { first, second, .. } => count_panes(first) + count_panes(second),
    }
}

/// Equal-width targets for every split in the top-level `right` chain.
/// Nested `right` splits below a `down` split are not part of the chain and
/// are deliberately left untouched.
pub fn width_targets(node: &Node, path: &[bool]) -> Vec<Target> {
    let Node::Split {
        direction,
        ratio,
        first,
        second,
    } = node
    else {
        return Vec::new();
    };
    if *direction != Direction::Right {
        return Vec::new();
    }
    let total = count_columns(node) as f64;
    let mut out = vec![Target {
        path: path.to_vec(),
        ratio: count_columns(first) as f64 / total,
        current: *ratio,
    }];
    let mut left = path.to_vec();
    left.push(false);
    out.extend(width_targets(first, &left));
    let mut right = path.to_vec();
    right.push(true);
    out.extend(width_targets(second, &right));
    out
}

/// Equal-height targets for every `down` split: panes inside a column share
/// the column height equally, regardless of nesting.
pub fn height_targets(node: &Node, path: &[bool]) -> Vec<Target> {
    let Node::Split {
        direction,
        ratio,
        first,
        second,
    } = node
    else {
        return Vec::new();
    };
    let mut out = Vec::new();
    if *direction == Direction::Down {
        let total = count_panes(node) as f64;
        out.push(Target {
            path: path.to_vec(),
            ratio: count_panes(first) as f64 / total,
            current: *ratio,
        });
    }
    let mut left = path.to_vec();
    left.push(false);
    out.extend(height_targets(first, &left));
    let mut right = path.to_vec();
    right.push(true);
    out.extend(height_targets(second, &right));
    out
}

/// Decompose the tree into columns: `[[pane ids top-to-bottom], ...]`.
/// A `right` split below a `down` split does not fit the column model and is
/// rejected as an unsupported shape instead of being silently restructured.
pub fn column_sequences(node: &Node) -> Result<Vec<Vec<String>>, String> {
    match node {
        Node::Pane { pane_id } => {
            let id = pane_id
                .clone()
                .ok_or_else(|| "pane without an id in the layout export".to_owned())?;
            Ok(vec![vec![id]])
        }
        Node::Split {
            direction: Direction::Right,
            first,
            second,
            ..
        } => {
            let mut out = column_sequences(first)?;
            out.extend(column_sequences(second)?);
            Ok(out)
        }
        Node::Split { first, second, .. } => {
            let mut panes = Vec::new();
            collect_column(first, &mut panes)?;
            collect_column(second, &mut panes)?;
            Ok(vec![panes])
        }
    }
}

fn collect_column(node: &Node, panes: &mut Vec<String>) -> Result<(), String> {
    match node {
        Node::Pane { pane_id } => {
            let id = pane_id
                .clone()
                .ok_or_else(|| "pane without an id in the layout export".to_owned())?;
            panes.push(id);
            Ok(())
        }
        Node::Split {
            direction: Direction::Down,
            first,
            second,
            ..
        } => {
            collect_column(first, panes)?;
            collect_column(second, panes)
        }
        Node::Split { .. } => {
            Err("right split nested below a down split; unsupported shape".to_owned())
        }
    }
}

pub fn is_lone_rightmost(root: &Node, pane_id: &str) -> Result<bool, String> {
    Ok(column_sequences(root)?.last() == Some(&vec![pane_id.to_owned()]))
}

pub fn is_lone_leftmost(root: &Node, pane_id: &str) -> Result<bool, String> {
    Ok(column_sequences(root)?.first() == Some(&vec![pane_id.to_owned()]))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pane(id: &str) -> Node {
        Node::Pane {
            pane_id: Some(id.to_owned()),
        }
    }

    fn split(direction: Direction, first: Node, second: Node) -> Node {
        Node::Split {
            direction,
            ratio: Some(0.5),
            first: Box::new(first),
            second: Box::new(second),
        }
    }

    fn third() -> f64 {
        (1.0_f64 / 3.0 * 1e6).round() / 1e6
    }

    fn ratios(targets: &[Target]) -> Vec<(Vec<bool>, f64)> {
        targets
            .iter()
            .map(|t| (t.path.clone(), (t.ratio * 1e6).round() / 1e6))
            .collect()
    }

    fn grid() -> Node {
        split(
            Direction::Right,
            split(Direction::Down, pane("p1"), pane("p3")),
            split(Direction::Down, pane("p2"), pane("p4")),
        )
    }

    fn three_cols() -> Node {
        split(
            Direction::Right,
            split(Direction::Down, pane("p1"), pane("p3")),
            split(Direction::Right, pane("p2"), pane("p4")),
        )
    }

    fn nested_down() -> Node {
        split(
            Direction::Right,
            pane("a"),
            split(
                Direction::Down,
                pane("b"),
                split(Direction::Down, pane("c"), pane("d")),
            ),
        )
    }

    fn root_down() -> Node {
        split(
            Direction::Down,
            pane("x"),
            split(Direction::Right, pane("y"), pane("z")),
        )
    }

    fn right_below_down() -> Node {
        split(
            Direction::Right,
            split(
                Direction::Down,
                pane("a"),
                split(Direction::Right, pane("b"), pane("c")),
            ),
            pane("d"),
        )
    }

    #[test]
    fn columns_counts_right_chain_leaves() {
        assert_eq!(count_columns(&grid()), 2);
        assert_eq!(count_columns(&three_cols()), 3);
        assert_eq!(count_columns(&pane("solo")), 1);
        assert_eq!(
            count_columns(&split(Direction::Down, pane("a"), pane("b"))),
            1
        );
    }

    #[test]
    fn width_targets_equalize_columns_not_panes() {
        // [C1(2 panes), p2, p4]: every column gets 1/3 regardless of pane count.
        assert_eq!(
            ratios(&width_targets(&three_cols(), &[])),
            vec![(vec![], third()), (vec![true], 0.5)]
        );
    }

    #[test]
    fn height_targets_equalize_panes_inside_columns() {
        assert_eq!(
            ratios(&height_targets(&grid(), &[])),
            vec![(vec![false], 0.5), (vec![true], 0.5)]
        );
        assert_eq!(
            ratios(&height_targets(&nested_down(), &[])),
            vec![(vec![true], third()), (vec![true, true], 0.5)]
        );
    }

    #[test]
    fn root_down_tree_gets_height_only() {
        assert!(width_targets(&root_down(), &[]).is_empty());
        assert_eq!(
            ratios(&height_targets(&root_down(), &[])),
            vec![(vec![], third())]
        );
    }

    #[test]
    fn right_split_below_down_is_never_width_adjusted() {
        assert_eq!(
            ratios(&width_targets(&right_below_down(), &[])),
            vec![(vec![], 0.5)]
        );
    }

    #[test]
    fn column_sequences_order_panes_top_to_bottom() {
        assert_eq!(
            column_sequences(&grid()).unwrap(),
            vec![vec!["p1", "p3"], vec!["p2", "p4"]]
        );
        assert_eq!(
            column_sequences(&nested_down()).unwrap(),
            vec![vec!["a"], vec!["b", "c", "d"]]
        );
    }

    #[test]
    fn column_sequences_rejects_right_below_down() {
        assert!(column_sequences(&right_below_down()).is_err());
    }

    #[test]
    fn lone_edge_checks() {
        assert!(is_lone_rightmost(&three_cols(), "p4").unwrap());
        assert!(!is_lone_rightmost(&grid(), "p4").unwrap());
        assert!(!is_lone_rightmost(&grid(), "p2").unwrap());
        let lone_left = split(Direction::Right, pane("p1"), pane("p2"));
        assert!(is_lone_leftmost(&lone_left, "p1").unwrap());
        assert!(!is_lone_leftmost(&grid(), "p1").unwrap());
    }
}
