use std::collections::HashMap;

use crate::application::ports::MetricLens;
use crate::domain::analysis::ShapeViewData;
use crate::domain::balance::BalanceReport;
use crate::domain::repo_graph::GraphNode;

use super::theme::{
    escape_xml, format_points, regular_hexagon_points, resolve_node_style, truncate_chars,
    ThemePalette,
};

pub(super) fn build_polyhedron_markup(
    view: &ShapeViewData,
    balance: &BalanceReport,
    lens: MetricLens,
    theme: &ThemePalette,
    show_edges: bool,
) -> String {
    let poly = &view.planar_polyhedron;
    let node_map: HashMap<&str, &GraphNode> =
        view.nodes.iter().map(|n| (n.id.as_str(), n)).collect();
    let pos_map: HashMap<&str, (f64, f64)> = poly
        .nodes
        .iter()
        .map(|n| (n.node_id.as_str(), (n.x, n.y)))
        .collect();
    let group_idx_map: HashMap<&str, usize> = view
        .groups
        .iter()
        .enumerate()
        .map(|(i, g)| (g.name.as_str(), i))
        .collect();
    let mut parts = Vec::new();

    append_polyhedron_hulls(view, theme, &mut parts);
    if show_edges {
        append_polyhedron_edges(view, theme, &pos_map, &mut parts);
    }
    append_polyhedron_nodes(view, balance, lens, theme, &node_map, &group_idx_map, &mut parts);
    append_polyhedron_labels(view, theme, &mut parts);

    parts.join("\n")
}

fn append_polyhedron_hulls(view: &ShapeViewData, theme: &ThemePalette, parts: &mut Vec<String>) {
    let poly = &view.planar_polyhedron;
    if poly.global_hull.len() >= 3 {
        let pts = format_points(&poly.global_hull);
        parts.push(format!(
            r#"<polygon points="{pts}" fill="{}" fill-opacity="0.04" stroke="{}" stroke-width="1.4" stroke-dasharray="6 4" stroke-opacity="0.65" />"#,
            theme.primary, theme.primary
        ));
    }

    for (idx, hull) in poly.group_hulls.iter().enumerate() {
        if hull.polygon.len() < 3 {
            continue;
        }
        let color = theme.group_palette[idx % theme.group_palette.len()];
        let pts = format_points(&hull.polygon);
        parts.push(format!(
            r#"<polygon points="{pts}" fill="{color}" fill-opacity="0.08" stroke="{color}" stroke-width="1.1" stroke-opacity="0.52" />"#
        ));
    }
}

fn append_polyhedron_edges(
    view: &ShapeViewData,
    theme: &ThemePalette,
    pos_map: &HashMap<&str, (f64, f64)>,
    parts: &mut Vec<String>,
) {
    let dense = view.edges.len() > 450;
    for edge in &view.edges {
        let (Some(&p1), Some(&p2)) = (
            pos_map.get(edge.from_id.as_str()),
            pos_map.get(edge.to_id.as_str()),
        ) else {
            continue;
        };
        let mx = (p1.0 + p2.0) * 0.5;
        let my = (p1.1 + p2.1) * 0.5;
        let ctrl_x = mx - (p2.1 - p1.1) * 0.14;
        let ctrl_y = my + (p2.0 - p1.0) * 0.14;
        let color = if edge.is_cycle {
            theme.warning
        } else {
            theme.edge_normal
        };
        let opacity = if edge.is_cycle {
            0.94
        } else if dense {
            0.16
        } else {
            0.34
        };
        let width = if edge.is_cycle { 2.0 } else { 0.9 };
        parts.push(format!(
            r#"<path d="M {:.1} {:.1} Q {ctrl_x:.1} {ctrl_y:.1} {:.1} {:.1}" fill="none" stroke="{color}" stroke-width="{width}" stroke-opacity="{opacity}" />"#,
            p1.0, p1.1, p2.0, p2.1
        ));
    }
}

fn append_polyhedron_nodes(
    view: &ShapeViewData,
    balance: &BalanceReport,
    lens: MetricLens,
    theme: &ThemePalette,
    node_map: &HashMap<&str, &GraphNode>,
    group_idx_map: &HashMap<&str, usize>,
    parts: &mut Vec<String>,
) {
    for pn in &view.planar_polyhedron.nodes {
        let Some(node) = node_map.get(pn.node_id.as_str()) else {
            continue;
        };
        let g_idx = group_idx_map
            .get(node.group_name.as_str())
            .copied()
            .unwrap_or(0);
        let style = resolve_node_style(node, view, balance, lens, theme, g_idx);
        let fill_op = if style.lightweight { 0.65 } else { 0.95 };
        let sw = if style.flagged { 1.6 } else { 1.0 };
        let dash = if style.lightweight {
            r#" stroke-dasharray="3 2""#
        } else {
            ""
        };
        let pts = regular_hexagon_points(pn.x, pn.y, pn.radius);
        parts.push(format!(
            r#"<polygon points="{pts}" fill="{}" fill-opacity="{fill_op:.2}" stroke="{}" stroke-width="{sw}"{dash} />"#,
            style.fill_hex, style.outline_hex
        ));

        if pn.radius >= 15.0 {
            let max_chars = ((pn.radius * 1.55) / 5.4).floor().max(4.0) as usize;
            let label = truncate_chars(&node.name, max_chars);
            let text_fill = if theme.is_dark { "#F8FAFC" } else { "#FFFFFF" };
            parts.push(format!(
                r#"<text x="{:.1}" y="{:.1}" text-anchor="middle" fill="{text_fill}" font-size="8.2" font-weight="600">{}</text>"#,
                pn.x,
                pn.y + 3.0,
                escape_xml(&label)
            ));
        }
    }
}

fn append_polyhedron_labels(view: &ShapeViewData, theme: &ThemePalette, parts: &mut Vec<String>) {
    let mut ranked_hulls = view.planar_polyhedron.group_hulls.clone();
    ranked_hulls.sort_by_key(|a| std::cmp::Reverse(a.code_lines));
    for hull in ranked_hulls.into_iter().take(14) {
        let top_y = hull
            .polygon
            .iter()
            .map(|p| p[1])
            .fold(hull.centroid[1], f64::min);
        let lx = hull.centroid[0];
        let ly = top_y - 8.0;
        let pill_w = hull.group_name.chars().count() as f64 * 6.8 + 14.0;
        parts.push(format!(
            r#"<rect x="{:.1}" y="{:.1}" width="{pill_w:.1}" height="16" rx="3" fill="{}" fill-opacity="0.92" stroke="{}" stroke-width="0.9" />
<text x="{lx:.1}" y="{:.1}" text-anchor="middle" fill="{}" font-size="10" font-weight="600">{}</text>"#,
            lx - pill_w * 0.5,
            ly - 12.0,
            theme.surface_bg,
            theme.border,
            ly - 1.0,
            theme.text_main,
            escape_xml(&hull.group_name)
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
    fn polyhedron_markup_renders_hexagons_and_group_hulls() {
        let nodes = vec![
            GraphNode {
                id: "demo::a".to_string(),
                name: "a".to_string(),
                qualified_name: "demo::a".to_string(),
                crate_name: "demo".to_string(),
                group_name: "alpha".to_string(),
                relative_path: "src/alpha/a.rs".to_string(),
                kind: NodeKind::File,
                role: NodeRole::Core,
                parent_id: None,
                is_entry_or_wiring: false,
                cluster_members: Vec::new(),
                metrics: NodeMetrics {
                    code_lines: 90,
                    ..NodeMetrics::default()
                },
            },
            GraphNode {
                id: "demo::b".to_string(),
                name: "b".to_string(),
                qualified_name: "demo::b".to_string(),
                crate_name: "demo".to_string(),
                group_name: "beta".to_string(),
                relative_path: "src/beta/b.rs".to_string(),
                kind: NodeKind::File,
                role: NodeRole::Core,
                parent_id: None,
                is_entry_or_wiring: false,
                cluster_members: Vec::new(),
                metrics: NodeMetrics {
                    code_lines: 90,
                    ..NodeMetrics::default()
                },
            },
        ];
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
        let svg = build_polyhedron_markup(
            &view,
            &balance,
            MetricLens::Volume,
            &palette_for(ThemeId::CarbonRust),
            true,
        );
        assert!(svg.contains("<polygon points=\""));
        assert!(svg.contains("alpha"));
    }
}
