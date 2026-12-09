//! Contract tests: exact pane.move relay sequences and ratio updates for every
//! action, verified against a scripted fake Herdr server.

mod common;

use common::FakeHerdr;
use herdr_even_layout::pop;
use serde_json::{Value, json};

fn pane(id: &str) -> Value {
    json!({"type": "pane", "pane_id": id})
}

fn split(direction: &str, first: Value, second: Value) -> Value {
    json!({"type": "split", "direction": direction, "ratio": 0.5,
           "first": first, "second": second})
}

fn split_ratio(direction: &str, ratio: f64, first: Value, second: Value) -> Value {
    json!({"type": "split", "direction": direction, "ratio": ratio,
           "first": first, "second": second})
}

fn grid() -> Value {
    split(
        "right",
        split("down", pane("p1"), pane("p3")),
        split("down", pane("p2"), pane("p4")),
    )
}

fn three_cols() -> Value {
    split(
        "right",
        split("down", pane("p1"), pane("p3")),
        split("right", pane("p2"), pane("p4")),
    )
}

fn right_below_down() -> Value {
    split(
        "right",
        split("down", pane("a"), split("right", pane("b"), pane("c"))),
        pane("d"),
    )
}

fn export(root: Value, focused: &str) -> Value {
    json!({"layout": {"tab_id": "wB:t1", "zoomed": false,
                      "focused_pane_id": focused, "root": root}})
}

fn export_zoomed() -> Value {
    json!({"layout": {"tab_id": "wB:t1", "zoomed": true, "root": grid()}})
}

fn relay(pane_id: &str, tab_id: &str) -> Value {
    json!({"type": "pane_move", "move_result": {"changed": true,
           "pane": {"pane_id": pane_id, "tab_id": tab_id}}})
}

fn back(pane_id: &str) -> Value {
    relay(pane_id, "wB:t1")
}

fn ok() -> Value {
    json!({"type": "ok"})
}

fn third() -> f64 {
    (1.0_f64 / 3.0 * 1e6).round() / 1e6
}

fn rounded(ratios: Vec<(Vec<bool>, f64)>) -> Vec<(Vec<bool>, f64)> {
    ratios
        .into_iter()
        .map(|(path, ratio)| (path, (ratio * 1e6).round() / 1e6))
        .collect()
}

#[test]
fn pop_right_moves_pane_out_as_new_rightmost_column() {
    let fake = FakeHerdr::new();
    fake.given(
        "layout.export",
        vec![
            export(grid(), "p4"),
            export(
                split("right", split("down", pane("p1"), pane("p3")), pane("p2")),
                "p4",
            ),
            export(
                split(
                    "right",
                    split("down", pane("p1"), pane("p3")),
                    split("right", pane("p2"), pane("p4")),
                ),
                "p4",
            ),
        ],
    );
    fake.given("pane.move", vec![relay("p4", "wB:tR"), back("p4")]);
    fake.given("layout.set_split_ratio", vec![ok()]);
    let mut client = fake.client();
    pop::pop_right(&mut client, "wB:t1", Some("p4")).unwrap();
    assert_eq!(
        fake.moves(),
        vec![
            ("p4".to_owned(), json!({"type": "new_tab"})),
            (
                "p4".to_owned(),
                json!({"type": "tab", "tab_id": "wB:t1", "target_pane_id": "p2",
                       "split": "right"})
            ),
        ]
    );
    assert_eq!(
        rounded(fake.set_ratios()),
        vec![(Vec::<bool>::new(), third())]
    );
}

#[test]
fn pop_right_relays_around_multi_pane_last_column() {
    let fake = FakeHerdr::new();
    fake.given(
        "layout.export",
        vec![
            export(grid(), "p1"),
            export(
                split("right", pane("p3"), split("down", pane("p2"), pane("p4"))),
                "p1",
            ),
            export(grid(), "p1"),
        ],
    );
    fake.given(
        "pane.move",
        vec![
            relay("p1", "wB:tR"),
            relay("p4", "wB:tR"),
            back("p1"),
            back("p4"),
        ],
    );
    fake.given("layout.set_split_ratio", vec![ok()]);
    let mut client = fake.client();
    pop::pop_right(&mut client, "wB:t1", Some("p1")).unwrap();
    assert_eq!(
        fake.moves(),
        vec![
            ("p1".to_owned(), json!({"type": "new_tab"})),
            (
                "p4".to_owned(),
                json!({"type": "tab", "tab_id": "wB:tR", "target_pane_id": "p1",
                       "split": "right"})
            ),
            (
                "p1".to_owned(),
                json!({"type": "tab", "tab_id": "wB:t1", "target_pane_id": "p2",
                       "split": "right"})
            ),
            (
                "p4".to_owned(),
                json!({"type": "tab", "tab_id": "wB:t1", "target_pane_id": "p2",
                       "split": "down"})
            ),
        ]
    );
}

#[test]
fn pop_right_is_noop_when_already_lone_rightmost() {
    let fake = FakeHerdr::new();
    fake.given("layout.export", vec![export(three_cols(), "p4")]);
    let mut client = fake.client();
    pop::pop_right(&mut client, "wB:t1", Some("p4")).unwrap();
    assert!(fake.moves().is_empty());
}

#[test]
fn pop_right_reports_stranded_relay_when_move_back_fails() {
    let fake = FakeHerdr::new();
    fake.given(
        "layout.export",
        vec![
            export(grid(), "p4"),
            export(
                split("right", split("down", pane("p1"), pane("p3")), pane("p2")),
                "p4",
            ),
        ],
    );
    fake.given("pane.move", vec![relay("p4", "wB:tR")]);
    fake.given_errors("pane.move", vec!["target disappeared".to_owned()]);
    let mut client = fake.client();
    let error = pop::pop_right(&mut client, "wB:t1", Some("p4")).unwrap_err();
    assert!(format!("{error:#}").contains("wB:tR"));
}

#[test]
fn pop_left_rebuilds_tab_with_pane_as_leftmost_column() {
    let fake = FakeHerdr::new();
    fake.given(
        "layout.export",
        vec![
            export(grid(), "p4"),
            export(
                split(
                    "right",
                    pane("p4"),
                    split("right", split("down", pane("p1"), pane("p3")), pane("p2")),
                ),
                "p4",
            ),
        ],
    );
    fake.given(
        "pane.move",
        vec![
            relay("p1", "wB:tR"),
            relay("p3", "wB:tR"),
            relay("p2", "wB:tR"),
            back("p1"),
            back("p2"),
            back("p3"),
        ],
    );
    fake.given("layout.set_split_ratio", vec![ok()]);
    let mut client = fake.client();
    pop::pop_left(&mut client, "wB:t1", Some("p4")).unwrap();
    assert_eq!(
        fake.moves(),
        vec![
            ("p1".to_owned(), json!({"type": "new_tab"})),
            (
                "p3".to_owned(),
                json!({"type": "tab", "tab_id": "wB:tR", "target_pane_id": "p1",
                       "split": "right"})
            ),
            (
                "p2".to_owned(),
                json!({"type": "tab", "tab_id": "wB:tR", "target_pane_id": "p3",
                       "split": "right"})
            ),
            (
                "p1".to_owned(),
                json!({"type": "tab", "tab_id": "wB:t1", "target_pane_id": "p4",
                       "split": "right"})
            ),
            (
                "p2".to_owned(),
                json!({"type": "tab", "tab_id": "wB:t1", "target_pane_id": "p1",
                       "split": "right"})
            ),
            (
                "p3".to_owned(),
                json!({"type": "tab", "tab_id": "wB:t1", "target_pane_id": "p1",
                       "split": "down"})
            ),
        ]
    );
    assert_eq!(
        rounded(fake.set_ratios()),
        vec![(Vec::<bool>::new(), third())]
    );
}

#[test]
fn pop_left_is_noop_when_already_lone_leftmost() {
    let fake = FakeHerdr::new();
    fake.given(
        "layout.export",
        vec![export(
            split("right", pane("p4"), split("down", pane("p1"), pane("p3"))),
            "p4",
        )],
    );
    let mut client = fake.client();
    pop::pop_left(&mut client, "wB:t1", Some("p4")).unwrap();
    assert!(fake.moves().is_empty());
}

#[test]
fn pop_left_refuses_unsupported_shape_without_moving() {
    let fake = FakeHerdr::new();
    fake.given("layout.export", vec![export(right_below_down(), "d")]);
    let mut client = fake.client();
    let error = pop::pop_left(&mut client, "wB:t1", Some("d")).unwrap_err();
    assert!(format!("{error:#}").contains("refusing to move panes"));
    assert!(fake.moves().is_empty());
}

#[test]
fn pop_left_refuses_single_pane_tab() {
    let fake = FakeHerdr::new();
    fake.given("layout.export", vec![export(pane("p1"), "p1")]);
    let mut client = fake.client();
    let error = pop::pop_left(&mut client, "wB:t1", Some("p1")).unwrap_err();
    assert!(format!("{error:#}").contains("single pane"));
    assert!(fake.moves().is_empty());
}

#[test]
fn move_right_pops_the_focused_pane_out_before_the_right_neighbour() {
    let fake = FakeHerdr::new();
    // THREE_COLS = [[p1,p3],[p2],[p4]]; focus p2 (a lone column): popping it
    // out swaps it with the right column -> [[p1,p3],[p4],[p2]].
    fake.given(
        "layout.export",
        vec![
            export(three_cols(), "p2"),
            export(
                split_ratio(
                    "right",
                    0.3,
                    split_ratio("down", 0.5, pane("p1"), pane("p3")),
                    split_ratio("right", 0.5, pane("p4"), pane("p2")),
                ),
                "p2",
            ),
        ],
    );
    fake.given("pane.move", vec![relay("p2", "wB:tR"), back("p2")]);
    fake.given("layout.set_split_ratio", vec![ok()]);
    let mut client = fake.client();
    pop::move_right(&mut client, "wB:t1", Some("p2")).unwrap();
    assert_eq!(
        fake.moves(),
        vec![
            ("p2".to_owned(), json!({"type": "new_tab"})),
            (
                "p2".to_owned(),
                json!({"type": "tab", "tab_id": "wB:t1", "target_pane_id": "p4",
                       "split": "right"})
            ),
        ]
    );
    assert_eq!(
        rounded(fake.set_ratios()),
        vec![(Vec::<bool>::new(), third())]
    );
}

#[test]
fn move_right_pops_a_pane_out_of_a_multi_pane_column() {
    let fake = FakeHerdr::new();
    // GRID [[p1,p3],[p2,p4]]; focus p3: popping it out of the left column
    // yields [[p1],[p3],[p2,p4]] — a new full-height column next to the rest.
    fake.given(
        "layout.export",
        vec![
            export(grid(), "p3"),
            export(
                split_ratio(
                    "right",
                    0.3,
                    pane("p1"),
                    split_ratio(
                        "right",
                        0.5,
                        pane("p3"),
                        split_ratio("down", 0.5, pane("p2"), pane("p4")),
                    ),
                ),
                "p3",
            ),
        ],
    );
    fake.given("pane.move", vec![relay("p3", "wB:tR"), back("p3")]);
    fake.given("layout.set_split_ratio", vec![ok()]);
    let mut client = fake.client();
    pop::move_right(&mut client, "wB:t1", Some("p3")).unwrap();
    assert_eq!(
        fake.moves(),
        vec![
            ("p3".to_owned(), json!({"type": "new_tab"})),
            (
                "p3".to_owned(),
                json!({"type": "tab", "tab_id": "wB:t1", "target_pane_id": "p1",
                       "split": "right"})
            ),
        ]
    );
    assert_eq!(
        rounded(fake.set_ratios()),
        vec![(Vec::<bool>::new(), third())]
    );
}

#[test]
fn move_left_pops_a_pane_out_after_the_left_neighbour() {
    let fake = FakeHerdr::new();
    // [[p2],[p1,p3],[p4]] focus p1 (multi-pane middle column): popping it out
    // to the left inserts a new column between its old neighbours ->
    // [[p2],[p1],[p3],[p4]].
    fake.given(
        "layout.export",
        vec![
            export(
                split_ratio(
                    "right",
                    0.3,
                    pane("p2"),
                    split_ratio(
                        "right",
                        0.3,
                        split_ratio("down", 0.5, pane("p1"), pane("p3")),
                        pane("p4"),
                    ),
                ),
                "p1",
            ),
            export(
                split_ratio(
                    "right",
                    0.2,
                    pane("p2"),
                    split_ratio(
                        "right",
                        0.3,
                        pane("p1"),
                        split_ratio("right", 0.5, pane("p3"), pane("p4")),
                    ),
                ),
                "p1",
            ),
        ],
    );
    fake.given("pane.move", vec![relay("p1", "wB:tR"), back("p1")]);
    fake.given("layout.set_split_ratio", vec![ok(), ok()]);
    let mut client = fake.client();
    pop::move_left(&mut client, "wB:t1", Some("p1")).unwrap();
    assert_eq!(
        fake.moves(),
        vec![
            ("p1".to_owned(), json!({"type": "new_tab"})),
            (
                "p1".to_owned(),
                json!({"type": "tab", "tab_id": "wB:t1", "target_pane_id": "p2",
                       "split": "right"})
            ),
        ]
    );
    assert_eq!(
        rounded(fake.set_ratios()),
        vec![(Vec::<bool>::new(), 0.25), (vec![true], third())]
    );
}

#[test]
fn move_left_at_left_edge_wraps_to_the_rightmost_position() {
    let fake = FakeHerdr::new();
    // THREE_COLS focus p1 (top of the leftmost column): wrapping moves the
    // popped column to the far right -> [[p3],[p2],[p4],[p1]].
    fake.given(
        "layout.export",
        vec![
            export(three_cols(), "p1"),
            export(
                split_ratio(
                    "right",
                    0.3,
                    pane("p3"),
                    split_ratio(
                        "right",
                        0.5,
                        pane("p2"),
                        split_ratio("right", 0.5, pane("p4"), pane("p1")),
                    ),
                ),
                "p1",
            ),
        ],
    );
    fake.given("pane.move", vec![relay("p1", "wB:tR"), back("p1")]);
    fake.given("layout.set_split_ratio", vec![ok(), ok()]);
    let mut client = fake.client();
    pop::move_left(&mut client, "wB:t1", Some("p1")).unwrap();
    assert_eq!(
        fake.moves(),
        vec![
            ("p1".to_owned(), json!({"type": "new_tab"})),
            (
                "p1".to_owned(),
                json!({"type": "tab", "tab_id": "wB:t1", "target_pane_id": "p4",
                       "split": "right"})
            ),
        ]
    );
    assert_eq!(
        rounded(fake.set_ratios()),
        vec![(Vec::<bool>::new(), 0.25), (vec![true], third())]
    );
}

#[test]
fn move_left_swaps_a_lone_column_with_its_left_neighbour_by_rebuilding() {
    let fake = FakeHerdr::new();
    // THREE_COLS focus p2 (lone second column): its new column must land
    // before the left neighbour, which pane.move cannot place directly, so
    // the other panes relay out and the tab is rebuilt -> [[p2],[p1,p3],[p4]].
    fake.given(
        "layout.export",
        vec![
            export(three_cols(), "p2"),
            export(
                split_ratio(
                    "right",
                    0.3,
                    pane("p2"),
                    split_ratio(
                        "right",
                        0.5,
                        split_ratio("down", 0.5, pane("p1"), pane("p3")),
                        pane("p4"),
                    ),
                ),
                "p2",
            ),
        ],
    );
    fake.given(
        "pane.move",
        vec![
            relay("p1", "wB:tR"),
            relay("p3", "wB:tR"),
            relay("p4", "wB:tR"),
            back("p1"),
            back("p4"),
            back("p3"),
        ],
    );
    fake.given("layout.set_split_ratio", vec![ok()]);
    let mut client = fake.client();
    pop::move_left(&mut client, "wB:t1", Some("p2")).unwrap();
    assert_eq!(
        fake.moves(),
        vec![
            ("p1".to_owned(), json!({"type": "new_tab"})),
            (
                "p3".to_owned(),
                json!({"type": "tab", "tab_id": "wB:tR", "target_pane_id": "p1",
                       "split": "right"})
            ),
            (
                "p4".to_owned(),
                json!({"type": "tab", "tab_id": "wB:tR", "target_pane_id": "p3",
                       "split": "right"})
            ),
            (
                "p1".to_owned(),
                json!({"type": "tab", "tab_id": "wB:t1", "target_pane_id": "p2",
                       "split": "right"})
            ),
            (
                "p4".to_owned(),
                json!({"type": "tab", "tab_id": "wB:t1", "target_pane_id": "p1",
                       "split": "right"})
            ),
            (
                "p3".to_owned(),
                json!({"type": "tab", "tab_id": "wB:t1", "target_pane_id": "p1",
                       "split": "down"})
            ),
        ]
    );
    assert_eq!(
        rounded(fake.set_ratios()),
        vec![(Vec::<bool>::new(), third())]
    );
}

#[test]
fn move_right_at_right_edge_wraps_by_rebuilding_to_the_front() {
    let fake = FakeHerdr::new();
    // THREE_COLS focus p4 (lone rightmost): wrapping moves the popped column
    // to the front -> [[p4],[p1,p3],[p2]], rebuilt through the relay tab.
    fake.given(
        "layout.export",
        vec![
            export(three_cols(), "p4"),
            export(
                split_ratio(
                    "right",
                    0.3,
                    pane("p4"),
                    split_ratio(
                        "right",
                        0.5,
                        split_ratio("down", 0.5, pane("p1"), pane("p3")),
                        pane("p2"),
                    ),
                ),
                "p4",
            ),
        ],
    );
    fake.given(
        "pane.move",
        vec![
            relay("p1", "wB:tR"),
            relay("p3", "wB:tR"),
            relay("p2", "wB:tR"),
            back("p1"),
            back("p2"),
            back("p3"),
        ],
    );
    fake.given("layout.set_split_ratio", vec![ok()]);
    let mut client = fake.client();
    pop::move_right(&mut client, "wB:t1", Some("p4")).unwrap();
    assert_eq!(
        fake.moves(),
        vec![
            ("p1".to_owned(), json!({"type": "new_tab"})),
            (
                "p3".to_owned(),
                json!({"type": "tab", "tab_id": "wB:tR", "target_pane_id": "p1",
                       "split": "right"})
            ),
            (
                "p2".to_owned(),
                json!({"type": "tab", "tab_id": "wB:tR", "target_pane_id": "p3",
                       "split": "right"})
            ),
            (
                "p1".to_owned(),
                json!({"type": "tab", "tab_id": "wB:t1", "target_pane_id": "p4",
                       "split": "right"})
            ),
            (
                "p2".to_owned(),
                json!({"type": "tab", "tab_id": "wB:t1", "target_pane_id": "p1",
                       "split": "right"})
            ),
            (
                "p3".to_owned(),
                json!({"type": "tab", "tab_id": "wB:t1", "target_pane_id": "p1",
                       "split": "down"})
            ),
        ]
    );
    assert_eq!(
        rounded(fake.set_ratios()),
        vec![(Vec::<bool>::new(), third())]
    );
}

#[test]
fn move_sideways_is_noop_in_a_single_column_layout() {
    let fake = FakeHerdr::new();
    // A top-level down split is one column; there is no neighbour to join.
    let tree = export(split("down", pane("p1"), pane("p2")), "p1");
    fake.given("layout.export", vec![tree.clone(), tree]);
    let mut client = fake.client();
    pop::move_left(&mut client, "wB:t1", Some("p1")).unwrap();
    pop::move_right(&mut client, "wB:t1", Some("p1")).unwrap();
    assert!(fake.moves().is_empty());
    assert!(fake.set_ratios().is_empty());
}

#[test]
fn move_up_and_down_swap_with_the_column_neighbour_circularly() {
    let fake = FakeHerdr::new();
    // GRID [[p1,p3],[p2,p4]]: p3 swaps up with p1; p1 swaps down (wrapping) with p3.
    fake.given(
        "layout.export",
        vec![export(grid(), "p3"), export(grid(), "p1")],
    );
    fake.given("pane.swap", vec![ok(), ok()]);
    let mut client = fake.client();
    pop::move_up(&mut client, "wB:t1", Some("p3")).unwrap();
    pop::move_down(&mut client, "wB:t1", Some("p1")).unwrap();
    let swaps: Vec<Value> = fake
        .requests()
        .into_iter()
        .filter(|request| request["method"] == "pane.swap")
        .map(|request| request["params"].clone())
        .collect();
    assert_eq!(
        swaps,
        vec![
            json!({"source_pane_id": "p3", "target_pane_id": "p1"}),
            json!({"source_pane_id": "p1", "target_pane_id": "p3"}),
        ]
    );
    assert!(fake.moves().is_empty());
    assert!(fake.set_ratios().is_empty());
}

#[test]
fn move_up_is_noop_when_the_pane_is_alone_in_its_column() {
    let fake = FakeHerdr::new();
    fake.given("layout.export", vec![export(three_cols(), "p2")]);
    let mut client = fake.client();
    pop::move_up(&mut client, "wB:t1", Some("p2")).unwrap();
    assert!(fake.moves().is_empty());
    assert!(fake.set_ratios().is_empty());
}

#[test]
fn zoomed_tab_refuses_all_actions_without_moving() {
    let fake = FakeHerdr::new();
    fake.given("layout.export", vec![export_zoomed(), export_zoomed()]);
    let mut client = fake.client();
    let error = pop::pop_right(&mut client, "wB:t1", Some("p4")).unwrap_err();
    assert!(format!("{error:#}").contains("zoomed"));
    let error = pop::pop_left(&mut client, "wB:t1", Some("p4")).unwrap_err();
    assert!(format!("{error:#}").contains("zoomed"));
    assert!(fake.moves().is_empty());
}

#[test]
fn even_adjusts_skewed_widths_and_heights() {
    let fake = FakeHerdr::new();
    let skewed = split_ratio(
        "right",
        0.7,
        split_ratio("down", 0.6, pane("p1"), pane("p3")),
        split_ratio("down", 0.5, pane("p2"), pane("p4")),
    );
    fake.given("layout.export", vec![export(skewed, "p4")]);
    fake.given("layout.set_split_ratio", vec![ok(), ok()]);
    let mut client = fake.client();
    pop::equalize(&mut client, "wB:t1", "even").unwrap();
    assert_eq!(
        rounded(fake.set_ratios()),
        vec![(Vec::<bool>::new(), 0.5), (vec![false], 0.5)]
    );
}

#[test]
fn vertical_only_adjusts_heights() {
    let fake = FakeHerdr::new();
    let skewed = split_ratio(
        "right",
        0.7,
        split_ratio("down", 0.6, pane("p1"), pane("p3")),
        split_ratio("down", 0.5, pane("p2"), pane("p4")),
    );
    fake.given("layout.export", vec![export(skewed, "p4")]);
    fake.given("layout.set_split_ratio", vec![ok()]);
    let mut client = fake.client();
    pop::equalize(&mut client, "wB:t1", "vertical").unwrap();
    assert_eq!(rounded(fake.set_ratios()), vec![(vec![false], 0.5)]);
}
