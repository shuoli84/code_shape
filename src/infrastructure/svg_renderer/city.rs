use std::collections::HashMap;

use crate::application::ports::MetricLens;
use crate::domain::analysis::ShapeViewData;
use crate::domain::balance::BalanceReport;
use crate::domain::repo_graph::GraphNode;

use super::theme::{escape_xml, resolve_node_style, truncate_chars, ThemePalette};

pub(super) fn build_city_markup(
    view: &ShapeViewData,
    balance: &BalanceReport,
    lens: MetricLens,
    theme: &ThemePalette,
    show_edges: bool,
) -> String {
    let scale = 840.0 / view.city.ground_extent.max(1.0);
    let node_map: HashMap<&str, &GraphNode> =
        view.nodes.iter().map(|n| (n.id.as_str(), n)).collect();
    let group_idx_map: HashMap<&str, usize> = view
        .groups
        .iter()
        .enumerate()
        .map(|(i, g)| (g.name.as_str(), i))
        .collect();
    let mut centers: HashMap<&str, (f64, f64)> = HashMap::new();
    let mut parts = Vec::new();

    for d in &view.city.districts {
        let x = (d.position.x - d.size.x * 0.5) * scale;
        let y = (d.position.z - d.size.z * 0.5) * scale;
        let w = d.size.x * scale;
        let h = d.size.z * scale;
        parts.push(format!(
            r#"<rect x="{x:.1}" y="{y:.1}" width="{w:.1}" height="{h:.1}" rx="4" fill="{}" stroke="{}" stroke-width="1.2" />"#,
            theme.surface_alt_bg, theme.border
        ));
    }

    append_city_buildings(
        view,
        balance,
        lens,
        theme,
        scale,
        &node_map,
        &group_idx_map,
        &mut centers,
        &mut parts,
    );
    append_city_district_labels(view, theme, scale, &mut parts);
    if show_edges {
        append_city_edges(view, theme, &centers, &mut parts);
    }

    parts.join("\n")
}

#[allow(clippy::too_many_arguments)]
fn append_city_buildings<'a>(
    view: &'a ShapeViewData,
    balance: &BalanceReport,
    lens: MetricLens,
    theme: &ThemePalette,
    scale: f64,
    node_map: &HashMap<&str, &'a GraphNode>,
    group_idx_map: &HashMap<&str, usize>,
    centers: &mut HashMap<&'a str, (f64, f64)>,
    parts: &mut Vec<String>,
) {
    for b in &view.city.buildings {
        let Some(node) = node_map.get(b.node_id.as_str()) else {
            continue;
        };
        let x = (b.position.x - b.size.x * 0.5) * scale;
        let y = (b.position.z - b.size.z * 0.5) * scale;
        let w = (b.size.x * scale).max(2.0);
        let h = (b.size.z * scale).max(2.0);
        let (cx, cy) = (x + w * 0.5, y + h * 0.5);
        centers.insert(node.id.as_str(), (cx, cy));

        let g_idx = group_idx_map
            .get(node.group_name.as_str())
            .copied()
            .unwrap_or(0);
        let style = resolve_node_style(node, view, balance, lens, theme, g_idx);
        let fill_op = if style.lightweight { 0.58 } else { 0.92 };
        let sw = if style.flagged { 1.5 } else { 0.8 };
        let dash = if style.lightweight {
            r#" stroke-dasharray="3 2""#
        } else {
            ""
        };
        parts.push(format!(
            r#"<rect x="{x:.1}" y="{y:.1}" width="{w:.1}" height="{h:.1}" rx="2" fill="{}" fill-opacity="{fill_op:.2}" stroke="{}" stroke-width="{sw}"{dash} />"#,
            style.fill_hex, style.outline_hex
        ));

        if b.test_cap_height > 0.02 && w >= 8.0 && h >= 8.0 {
            let cap_h = (h * 0.14).clamp(2.2, 4.5);
            parts.push(format!(
                r#"<rect x="{:.1}" y="{:.1}" width="{:.1}" height="{cap_h:.1}" fill="{}" fill-opacity="0.95" />"#,
                x + 1.0,
                y + 1.0,
                (w - 2.0).max(1.0),
                theme.primary
            ));
        }

        if w >= 46.0 && h >= 22.0 {
            let max_chars = ((w - 8.0) / 6.2).floor().max(4.0) as usize;
            let label = truncate_chars(&node.name, max_chars);
            let text_fill = if theme.is_dark { "#F8FAFC" } else { "#FFFFFF" };
            let show_loc = h >= 36.0;
            let name_y = if show_loc { cy - 2.0 } else { cy + 3.5 };
            parts.push(format!(
                r#"<text x="{cx:.1}" y="{name_y:.1}" text-anchor="middle" fill="{text_fill}" font-size="10" font-weight="600">{}</text>"#,
                escape_xml(&label)
            ));
            if show_loc {
                parts.push(format!(
                    r#"<text x="{cx:.1}" y="{:.1}" text-anchor="middle" fill="{text_fill}" fill-opacity="0.82" font-size="8.5">{} LOC</text>"#,
                    cy + 11.0,
                    node.metrics.code_lines
                ));
            }
        }
    }
}

fn append_city_district_labels(
    view: &ShapeViewData,
    theme: &ThemePalette,
    scale: f64,
    parts: &mut Vec<String>,
) {
    for d in &view.city.districts {
        let x = (d.position.x - d.size.x * 0.5) * scale;
        let y = (d.position.z - d.size.z * 0.5) * scale;
        let w = d.size.x * scale;
        let h = d.size.z * scale;
        if w < 44.0 || h < 24.0 {
            continue;
        }
        let max_chars = ((w - 18.0) / 6.4).floor().max(3.0) as usize;
        let label = truncate_chars(&d.group_name, max_chars);
        let pill_w = (w - 6.0).min(label.chars().count() as f64 * 6.4 + 12.0);
        parts.push(format!(
            r#"<rect x="{:.1}" y="{:.1}" width="{pill_w:.1}" height="16" rx="3" fill="{}" fill-opacity="0.92" stroke="{}" stroke-width="0.8" />
<text x="{:.1}" y="{:.1}" fill="{}" font-size="10" font-weight="600">{}</text>"#,
            x + 3.0,
            y + 3.0,
            theme.surface_bg,
            theme.border,
            x + 9.0,
            y + 14.0,
            theme.text_main,
            escape_xml(&label)
        ));
    }
}

fn append_city_edges(
    view: &ShapeViewData,
    theme: &ThemePalette,
    centers: &HashMap<&str, (f64, f64)>,
    parts: &mut Vec<String>,
) {
    for edge in &view.edges {
        if !edge.is_cycle && view.edges.len() > 260 {
            continue;
        }
        let (Some(&p1), Some(&p2)) = (
            centers.get(edge.from_id.as_str()),
            centers.get(edge.to_id.as_str()),
        ) else {
            continue;
        };
        let mx = (p1.0 + p2.0) * 0.5;
        let my = (p1.1 + p2.1) * 0.5;
        let ctrl_x = mx - (p2.1 - p1.1) * 0.16;
        let ctrl_y = my + (p2.0 - p1.0) * 0.16;
        let color = if edge.is_cycle {
            theme.warning
        } else {
            theme.edge_normal
        };
        let opacity = if edge.is_cycle { 0.92 } else { 0.22 };
        let width = if edge.is_cycle { 2.0 } else { 0.9 };
        parts.push(format!(
            r#"<path d="M {:.1} {:.1} Q {ctrl_x:.1} {ctrl_y:.1} {:.1} {:.1}" fill="none" stroke="{color}" stroke-width="{width}" stroke-opacity="{opacity}" />"#,
            p1.0, p1.1, p2.0, p2.1
        ));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::application::ports::ThemeId;
    use crate::domain::balance::evaluate_balance;
    use crate::domain::city_layout::compute_city_layout;
    use crate::domain::planar_layout::compute_planar_layout;
    use crate::domain::planar_polyhedron_layout::compute_planar_polyhedron_layout;
    use crate::domain::repo_graph::{summarize_groups, NodeKind, NodeMetrics, NodeRole};
    use crate::domain::topology::TopologySummary;
    use crate::infrastructure::svg_renderer::theme::palette_for;

    #[test]
    fn city_markup_renders_districts_buildings_and_test_caps() {
        let nodes = vec![GraphNode {
            id: "demo::svc".to_string(),
            name: "svc".to_string(),
            qualified_name: "demo::svc".to_string(),
            crate_name: "demo".to_string(),
            group_name: "svc".to_string(),
            relative_path: "src/svc.rs".to_string(),
            kind: NodeKind::File,
            role: NodeRole::Core,
            parent_id: None,
            is_entry_or_wiring: false,
            cluster_members: Vec::new(),
            metrics: NodeMetrics {
                code_lines: 100,
                test_lines: 40,
                ..NodeMetrics::default()
            },
        }];
        let groups = summarize_groups(&nodes);
        let topology = TopologySummary::default();
        let balance = evaluate_balance(&nodes, &groups, &topology, 0);
        let view = ShapeViewData {
            city: compute_city_layout(&nodes, &groups),
            planar: compute_planar_layout(&nodes, &[], &groups),
            planar_polyhedron: compute_planar_polyhedron_layout(&nodes, &[], &groups),
            groups,
            nodes,
            edges: Vec::new(),
            topology,
        };
        let svg = build_city_markup(
            &view,
            &balance,
            MetricLens::Volume,
            &palette_for(ThemeId::BlueprintIndigo),
            false,
        );
        assert!(svg.contains("<rect "));
        assert!(svg.contains("svc"));
    }
}
