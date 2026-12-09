//! Equalization and pop-out actions over the Herdr layout API.
//!
//! Panes are only ever moved via `pane.move` relays through a temporary tab:
//! the terminal and its running processes are preserved end to end. Nothing
//! closes or recreates panes, and unsupported shapes are refused instead of
//! being silently restructured.

use crate::client::Client;
use crate::tree::{
    Exported, Node, TOL, Target, column_sequences, height_targets, is_lone_leftmost,
    is_lone_rightmost, width_targets,
};
use anyhow::{Context, Result, bail};
use serde_json::{Value, json};

fn export(client: &mut Client, tab: &str) -> Result<Exported> {
    let result = client.call("layout.export", json!({"tab_id": tab}))?;
    let layout = result
        .get("layout")
        .cloned()
        .context("layout.export response is missing layout")?;
    serde_json::from_value(layout).context("malformed layout export")
}

fn zoom_guard(exported: &Exported) -> Result<()> {
    if exported.zoomed {
        bail!("tab is zoomed; unzoom first (prefix+z)");
    }
    Ok(())
}

fn apply_targets(client: &mut Client, tab: &str, targets: &[Target]) -> Result<(usize, usize)> {
    let mut adjusted = 0;
    for target in targets {
        if let Some(current) = target.current
            && (current - target.ratio).abs() < TOL
        {
            continue;
        }
        client.call(
            "layout.set_split_ratio",
            json!({"tab_id": tab, "path": target.path, "ratio": target.ratio}),
        )?;
        adjusted += 1;
    }
    Ok((adjusted, targets.len()))
}

fn summary(parts: &[(&str, usize, usize)]) -> String {
    parts
        .iter()
        .map(|(name, adjusted, total)| format!("{name} {adjusted}/{total}"))
        .collect::<Vec<_>>()
        .join(", ")
}

/// `even` / `horizontal` / `vertical`: equalize the current tab's layout.
pub fn equalize(client: &mut Client, tab: &str, mode: &str) -> Result<()> {
    let exported = export(client, tab)?;
    zoom_guard(&exported)?;
    let Some(root) = exported.root else {
        bail!("layout export contains no tree");
    };
    if matches!(root, Node::Pane { .. }) {
        eprintln!("even-layout: single pane, nothing to do");
        return Ok(());
    }
    let widths = if mode == "horizontal" || mode == "even" {
        width_targets(&root, &[])
    } else {
        Vec::new()
    };
    let heights = if mode == "vertical" || mode == "even" {
        height_targets(&root, &[])
    } else {
        Vec::new()
    };
    if widths.is_empty() && heights.is_empty() {
        eprintln!("even-layout: no matching splits to equalize in {tab}");
        return Ok(());
    }
    let mut parts = Vec::new();
    if !widths.is_empty() {
        let (adjusted, total) = apply_targets(client, tab, &widths)?;
        parts.push(("width", adjusted, total));
    }
    if !heights.is_empty() {
        let (adjusted, total) = apply_targets(client, tab, &heights)?;
        parts.push(("height", adjusted, total));
    }
    println!("even-layout: {mode}: {} in {tab}", summary(&parts));
    Ok(())
}

fn relay_out(client: &mut Client, pane: &str) -> Result<String> {
    let result = client.call(
        "pane.move",
        json!({"pane_id": pane, "destination": {"type": "new_tab"}}),
    )?;
    result["move_result"]["pane"]["tab_id"]
        .as_str()
        .map(str::to_owned)
        .with_context(|| format!("relay out {pane}: server returned no relay tab"))
}

fn move_into_relay(client: &mut Client, pane: &str, relay: &str, anchor: &str) -> Result<()> {
    client.call(
        "pane.move",
        json!({"pane_id": pane, "destination": {"type": "tab", "tab_id": relay,
              "target_pane_id": anchor, "split": "right"}}),
    )?;
    Ok(())
}

fn move_back(client: &mut Client, pane: &str, tab: &str, anchor: &str, split: &str) -> Result<()> {
    client.call(
        "pane.move",
        json!({"pane_id": pane, "destination": {"type": "tab", "tab_id": tab,
              "target_pane_id": anchor, "split": split}}),
    )?;
    Ok(())
}

fn equalize_after_pop(client: &mut Client, tab: &str) -> Result<String> {
    let exported = export(client, tab)?;
    let mut parts = Vec::new();
    if let Some(root) = exported.root {
        for (name, targets) in [
            ("width", width_targets(&root, &[])),
            ("height", height_targets(&root, &[])),
        ] {
            if !targets.is_empty() {
                let (adjusted, total) = apply_targets(client, tab, &targets)?;
                parts.push((name, adjusted, total));
            }
        }
    }
    Ok(if parts.is_empty() {
        "nothing to adjust".to_owned()
    } else {
        summary(&parts)
    })
}

fn focused_or_given(exported: &Exported, given: Option<&str>) -> Result<String> {
    given
        .map(str::to_owned)
        .or_else(|| exported.focused_pane_id.clone())
        .context("could not resolve the focused pane")
}

/// Move the focused pane out as a new rightmost column.
pub fn pop_right(client: &mut Client, tab: &str, pane_id: Option<&str>) -> Result<()> {
    let exported = export(client, tab)?;
    zoom_guard(&exported)?;
    let pane = focused_or_given(&exported, pane_id)?;
    let root = exported.root.context("layout export contains no tree")?;
    if matches!(root, Node::Pane { .. }) {
        bail!("single pane, nothing to pop out");
    }
    if is_lone_rightmost(&root, &pane).map_err(anyhow::Error::msg)? {
        eprintln!("even-layout: pop-right: {pane} is already a lone rightmost column in {tab}");
        return Ok(());
    }

    let relay = relay_out(client, &pane)?;
    let outcome = pop_right_after_relay(client, tab, &pane, &relay);
    if let Err(error) = outcome {
        bail!("pop-right failed after relaying {pane}; it is safe in relay tab {relay}: {error:#}");
    }
    let adjusted = equalize_after_pop(client, tab)?;
    println!(
        "even-layout: pop-right: {pane} is now the rightmost column in {tab}; even: {adjusted}"
    );
    Ok(())
}

fn pop_right_after_relay(client: &mut Client, tab: &str, pane: &str, relay: &str) -> Result<()> {
    // Re-export after the relay: the target column is the current last column.
    let after = export(client, tab)?;
    let after_root = after.root.context("layout export contains no tree")?;
    let columns = column_sequences(&after_root).map_err(anyhow::Error::msg)?;
    let last = columns
        .last()
        .context("column decomposition produced no columns")?;
    // Inserting beside a multi-pane last column would nest inside it, so the
    // panes below its top are relayed out and restored after the insertion.
    let extras: Vec<String> = last[1..].to_vec();
    let mut anchor_relay = pane.to_owned();
    for extra in &extras {
        move_into_relay(client, extra, relay, &anchor_relay)?;
        anchor_relay = extra.clone();
    }
    let top = last[0].clone();
    move_back(client, pane, tab, &top, "right")?;
    let mut anchor = top;
    for extra in &extras {
        move_back(client, extra, tab, &anchor, "down")?;
        anchor = extra.clone();
    }
    Ok(())
}

/// Move the focused pane out as a new leftmost column. The other panes keep
/// their relative order; they are relayed through one temporary tab while the
/// popped pane stays as the tab anchor so the tab never becomes empty.
pub fn pop_left(client: &mut Client, tab: &str, pane_id: Option<&str>) -> Result<()> {
    let exported = export(client, tab)?;
    zoom_guard(&exported)?;
    let pane = focused_or_given(&exported, pane_id)?;
    let root = exported.root.context("layout export contains no tree")?;
    if matches!(root, Node::Pane { .. }) {
        bail!("single pane, nothing to pop out");
    }
    let sequences = match column_sequences(&root) {
        Ok(sequences) => sequences,
        Err(reason) => bail!("refusing to move panes: {reason}"),
    };
    if is_lone_leftmost(&root, &pane).map_err(anyhow::Error::msg)? {
        eprintln!("even-layout: pop-left: {pane} is already a lone leftmost column in {tab}");
        return Ok(());
    }

    // Target column order: [P] + original columns with P removed.
    let mut target: Vec<Vec<String>> = vec![vec![pane.clone()]];
    for column in &sequences {
        let rest: Vec<String> = column
            .iter()
            .filter(|candidate| candidate.as_str() != pane)
            .cloned()
            .collect();
        if !rest.is_empty() {
            target.push(rest);
        }
    }
    let others: Vec<String> = sequences
        .iter()
        .flatten()
        .filter(|candidate| candidate.as_str() != pane)
        .cloned()
        .collect();

    let mut relay: Option<String> = None;
    if let Err(error) = relay_others(client, &others, &mut relay) {
        match &relay {
            Some(relay_id) => bail!(
                "pop-left failed midway; already-relayed panes are safe in relay tab {relay_id}, \
                 the rest are untouched: {error:#}"
            ),
            None => bail!("pop-left failed midway; no pane left its original position: {error:#}"),
        }
    }
    let relay_note = relay.as_deref().unwrap_or("the relay tab");
    let outcome = insert_columns(client, tab, &pane, &target);
    if let Err(error) = outcome {
        bail!(
            "pop-left failed midway; unaffected panes are safe in relay tab {relay_note}: {error:#}"
        );
    }
    let adjusted = equalize_after_pop(client, tab)?;
    println!("even-layout: pop-left: {pane} is now the leftmost column in {tab}; even: {adjusted}");
    Ok(())
}

/// Relay a list of panes into a single temporary tab, recording the relay
/// tab id (even on failure) for error reporting.
fn relay_others(client: &mut Client, others: &[String], relay: &mut Option<String>) -> Result<()> {
    let mut anchor_relay = String::new();
    for other in others {
        match &*relay {
            None => *relay = Some(relay_out(client, other)?),
            Some(relay_id) => {
                move_into_relay(client, other, relay_id, &anchor_relay)?;
            }
        }
        anchor_relay = other.clone();
    }
    Ok(())
}

/// Insert columns after `anchor` in order. Two-phase so the chain end stays a
/// lone pane while firsts are placed (insertions never nest that way): first
/// every column's top pane, then each column's remaining panes stacked below.
/// `columns[0]` may start with the anchor itself (its top pane is already in
/// place and is only stacked, never re-inserted).
fn insert_columns(
    client: &mut Client,
    tab: &str,
    anchor: &str,
    columns: &[Vec<String>],
) -> Result<()> {
    let anchor_leads =
        columns.first().and_then(|column| column.first()) == Some(&anchor.to_owned());
    let firsts = if anchor_leads { &columns[1..] } else { columns };
    let mut chain_end = anchor.to_owned();
    for column in firsts {
        move_back(client, &column[0], tab, &chain_end, "right")?;
        chain_end = column[0].clone();
    }
    for column in columns {
        let mut top = column[0].clone();
        for pane in &column[1..] {
            move_back(client, pane, tab, &top, "down")?;
            top = pane.clone();
        }
    }
    Ok(())
}

/// Pop the focused pane out of its column as a new standalone column, one
/// step to the left or right (circular): the new column lands just past the
/// pane's old spot — between the remaining column and its neighbour, swapping
/// with the neighbour when the pane's column held only the pane itself. At
/// the layout edge the new column wraps around to the far side. The layout
/// is re-equalized afterwards.
pub fn move_left(client: &mut Client, tab: &str, pane_id: Option<&str>) -> Result<()> {
    move_sideways(client, tab, pane_id, true)
}

pub fn move_right(client: &mut Client, tab: &str, pane_id: Option<&str>) -> Result<()> {
    move_sideways(client, tab, pane_id, false)
}

fn move_sideways(client: &mut Client, tab: &str, pane_id: Option<&str>, left: bool) -> Result<()> {
    let exported = export(client, tab)?;
    zoom_guard(&exported)?;
    let pane = focused_or_given(&exported, pane_id)?;
    let root = exported.root.context("layout export contains no tree")?;
    if matches!(root, Node::Pane { .. }) {
        bail!("single pane, nothing to move");
    }
    let sequences = match column_sequences(&root) {
        Ok(sequences) => sequences,
        Err(reason) => bail!("refusing to move panes: {reason}"),
    };
    let total = sequences.len();
    let index = sequences
        .iter()
        .position(|column| column.iter().any(|candidate| candidate == &pane))
        .context("focused pane not found in the layout")?;
    let direction = if left { "left" } else { "right" };
    if total == 1 {
        eprintln!("even-layout: move-{direction}: single-column layout in {tab}");
        return Ok(());
    }

    // 剥离聚焦窗格：列内去掉该窗格；仅含它时整列消失。
    let was_solo = sequences[index].len() == 1;
    let mut stripped: Vec<Vec<String>> = sequences.clone();
    stripped[index].retain(|candidate| candidate != &pane);
    if was_solo {
        stripped.remove(index);
    }

    // 目标插入位置（stripped 坐标）。pane.move 只能把窗格放到锚点右侧，
    // 因此"插到最前"无法直达——此时整表经中转重建（聚焦窗格留作锚点）。
    // - move-right 非边缘：紧贴原列剩余右侧（多窗格列）或右邻之后（单窗格
    //   列，即与右邻交换），统一为 stripped 的 index+1。
    // - move-left 多窗格列：插到左邻之后、原列剩余之前（stripped 的 index）；
    //   单窗格列：与左邻交换（stripped 的 index-1）。
    // - 边缘首尾相连：wrap 到最远端外侧。
    let (insert_pos, rebuild) = if !left {
        if index == total - 1 {
            (0, true)
        } else {
            (index + 1, false)
        }
    } else if index == 0 {
        (stripped.len(), false)
    } else if was_solo {
        let pos = index - 1;
        (pos, pos == 0)
    } else {
        (index, false)
    };

    if rebuild {
        let relayed: Vec<String> = stripped.iter().flatten().cloned().collect();
        let mut relay: Option<String> = None;
        if let Err(error) = relay_others(client, &relayed, &mut relay) {
            match &relay {
                Some(relay_id) => bail!(
                    "move-{direction} failed midway; already-relayed panes are safe in \
                     relay tab {relay_id}, the rest are untouched: {error:#}"
                ),
                None => bail!(
                    "move-{direction} failed midway; no pane left its original position: {error:#}"
                ),
            }
        }
        if let Err(error) = insert_columns(client, tab, &pane, &stripped) {
            bail!(
                "move-{direction} failed midway; relayed panes are safe and can be recovered: {error:#}"
            );
        }
    } else {
        // 锚点 = 插入位置前一列的链尾；新列紧贴其右侧。
        let anchor = stripped[insert_pos - 1]
            .last()
            .context("target position has no anchor column")?
            .clone();
        let relay = match relay_out(client, &pane) {
            Ok(relay) => relay,
            Err(error) => {
                bail!("move-{direction} failed; no pane left its original position: {error:#}")
            }
        };
        if let Err(error) = move_back(client, &pane, tab, &anchor, "right") {
            bail!(
                "move-{direction} failed after relaying {pane}; it is safe in relay tab {relay}: {error:#}"
            );
        }
    }
    // Best effort: keep the user's cursor on the pane they were moving.
    let _ = client.call("pane.focus", json!({"pane_id": pane}));
    let adjusted = equalize_after_pop(client, tab)?;
    let wrap_note = if (left && index == 0) || (!left && index == total - 1) {
        " (wrapping)"
    } else {
        ""
    };
    println!(
        "even-layout: move-{direction}: {pane} popped out as a standalone column \
         one step to the {direction}{wrap_note} in {tab}; even: {adjusted}"
    );
    Ok(())
}

/// Move the focused pane one step up or down inside its column (circular):
/// a plain `pane.swap` with the neighbouring pane in the column's stacking
/// order, which keeps every ratio and running process untouched.
pub fn move_up(client: &mut Client, tab: &str, pane_id: Option<&str>) -> Result<()> {
    move_in_column(client, tab, pane_id, true)
}

pub fn move_down(client: &mut Client, tab: &str, pane_id: Option<&str>) -> Result<()> {
    move_in_column(client, tab, pane_id, false)
}

fn move_in_column(client: &mut Client, tab: &str, pane_id: Option<&str>, up: bool) -> Result<()> {
    let exported = export(client, tab)?;
    zoom_guard(&exported)?;
    let pane = focused_or_given(&exported, pane_id)?;
    let root = exported.root.context("layout export contains no tree")?;
    if matches!(root, Node::Pane { .. }) {
        bail!("single pane, nothing to move");
    }
    let sequences = match column_sequences(&root) {
        Ok(sequences) => sequences,
        Err(reason) => bail!("refusing to move panes: {reason}"),
    };
    let direction = if up { "up" } else { "down" };
    let column = sequences
        .iter()
        .find(|column| column.iter().any(|candidate| candidate == &pane))
        .context("focused pane not found in the layout")?;
    if column.len() == 1 {
        eprintln!("even-layout: move-{direction}: {pane} is alone in its column in {tab}");
        return Ok(());
    }
    let position = column
        .iter()
        .position(|candidate| candidate == &pane)
        .context("pane vanished from the layout")?;
    let length = column.len();
    let neighbor_position = if up {
        (position + length - 1) % length
    } else {
        (position + 1) % length
    };
    let neighbor = &column[neighbor_position];
    client.call(
        "pane.swap",
        json!({"source_pane_id": pane, "target_pane_id": neighbor}),
    )?;
    println!(
        "even-layout: move-{direction}: {pane} swapped places with {neighbor} in its column in {tab}"
    );
    Ok(())
}

/// Resolve the invoking tab: `HERDR_TAB_ID`, the plugin context, or the
/// focused pane's tab from a live `pane.list`.
pub fn resolve_tab_id(client: &mut Client) -> Result<String> {
    if let Some(tab) = std::env::var_os("HERDR_TAB_ID") {
        return Ok(tab.to_string_lossy().into_owned());
    }
    if let Ok(context) = std::env::var("HERDR_PLUGIN_CONTEXT_JSON")
        && let Ok(value) = serde_json::from_str::<Value>(&context)
        && let Some(tab) = first_tab_id(&value)
    {
        return Ok(tab);
    }
    let result = client.call("pane.list", json!({}))?;
    for pane in result["panes"].as_array().into_iter().flatten() {
        if pane["focused"].as_bool().unwrap_or(false)
            && let Some(tab) = pane["tab_id"].as_str()
        {
            return Ok(tab.to_owned());
        }
    }
    bail!("could not resolve the focused tab")
}

fn first_tab_id(value: &Value) -> Option<String> {
    if let Some(tab) = value.get("tab_id").and_then(Value::as_str) {
        return Some(tab.to_owned());
    }
    match value {
        Value::Object(map) => map.values().find_map(first_tab_id),
        Value::Array(items) => items.iter().find_map(first_tab_id),
        _ => None,
    }
}
