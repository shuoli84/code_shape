use std::collections::{HashMap, HashSet};

use crate::application::ports::MetricLens;
use crate::domain::analysis::ShapeViewData;
use crate::domain::balance::BalanceReport;
use crate::domain::planar_layout::PlanarLayout;
use crate::domain::repo_graph::GraphNode;

use super::theme::{
    describe_annular_sector, escape_xml, resolve_node_style, truncate_chars, ThemePalette,
};

pub(super) fn build_tower_markup(
    view: &ShapeViewData,
    balance: &BalanceReport,
    lens: MetricLens,
    theme: &ThemePalette,
    show_edges: bool,
) -> String {
    let planar = &view.planar;
    let node_map: HashMap<&str, &GraphNode> =
        view.nodes.iter().map(|n| (n.id.as_str(), n)).collect();
    let group_idx_map: HashMap<&str, usize> = view
        .groups
        .iter()
        .enumerate()
        .map(|(i, g)| (g.name.as_str(), i))
        .collect();
    let mut parts = Vec::new();

    append_tower_grid_and_chords(planar, theme, show_edges, &mut parts);
    append_tower_tiles(view, balance, lens, theme, &node_map, &group_idx_map, &mut parts);
    append_tower_bullseye_and_labels(planar, theme, &mut parts);
    parts.join("\n")
}

fn append_tower_grid_and_chords(
    planar: &PlanarLayout,
    theme: &ThemePalette,
    show_edges: bool,
    parts: &mut Vec<String>,
) {
    for ring in &planar.rings {
        parts.push(format!(
            r#"<circle cx="0" cy="0" r="{:.1}" fill="none" stroke="{}" stroke-width="0.9" opacity="0.65" />"#,
            ring.outer_radius, theme.grid_line
        ));
    }
    parts.push(format!(
        r#"<circle cx="0" cy="0" r="{:.1}" fill="{}" stroke="{}" stroke-width="1.2" />"#,
        planar.inner_core_radius, theme.surface_alt_bg, theme.border
    ));

    for sector in &planar.sectors {
        let x1 = planar.inner_core_radius * sector.start_angle.cos();
        let y1 = planar.inner_core_radius * sector.start_angle.sin();
        let x2 = (planar.outer_radius + 8.0) * sector.start_angle.cos();
        let y2 = (planar.outer_radius + 8.0) * sector.start_angle.sin();
        parts.push(format!(
            r#"<line x1="{x1:.1}" y1="{y1:.1}" x2="{x2:.1}" y2="{y2:.1}" stroke="{}" stroke-width="0.8" opacity="0.55" />"#,
            theme.border
        ));
    }

    if show_edges {
        for chord in &planar.group_chords {
            let color = if chord.is_mutual {
                theme.warning
            } else {
                theme.edge_normal
            };
            let width = (1.1 + (chord.edge_count as f64).ln_1p() * 0.7).min(3.8);
            let opacity = if chord.is_mutual { 0.85 } else { 0.36 };
            parts.push(format!(
                r#"<path d="M {:.1} {:.1} Q 0 0 {:.1} {:.1}" fill="none" stroke="{color}" stroke-width="{width:.2}" stroke-opacity="{opacity:.2}" />"#,
                chord.x1, chord.y1, chord.x2, chord.y2
            ));
        }
    }
}

fn append_tower_tiles(
    view: &ShapeViewData,
    balance: &BalanceReport,
    lens: MetricLens,
    theme: &ThemePalette,
    node_map: &HashMap<&str, &GraphNode>,
    group_idx_map: &HashMap<&str, usize>,
    parts: &mut Vec<String>,
) {
    for tile in &view.planar.tiles {
        let Some(node) = node_map.get(tile.node_id.as_str()) else {
            continue;
        };
        let g_idx = group_idx_map
            .get(node.group_name.as_str())
            .copied()
            .unwrap_or(0);
        let style = resolve_node_style(node, view, balance, lens, theme, g_idx);
        let fill_op = if style.lightweight { 0.62 } else { 0.96 };
        let sw = if style.flagged { 1.4 } else { 0.7 };
        let dash = if style.lightweight {
            r#" stroke-dasharray="3 2""#
        } else {
            ""
        };
        let d = describe_annular_sector(
            tile.start_angle,
            tile.end_angle,
            tile.inner_radius,
            tile.outer_radius,
        );
        parts.push(format!(
            r#"<path d="{d}" fill="{}" fill-opacity="{fill_op:.2}" stroke="{}" stroke-width="{sw}"{dash} />"#,
            style.fill_hex, style.outline_hex
        ));

        let mid_r = (tile.inner_radius + tile.outer_radius) * 0.5;
        let arc_len = (tile.end_angle - tile.start_angle) * mid_r;
        let radial_h = tile.outer_radius - tile.inner_radius;
        if arc_len >= 52.0 && radial_h >= 15.0 {
            let label = truncate_chars(&node.name, 14);
            let text_fill = if theme.is_dark { "#F8FAFC" } else { "#FFFFFF" };
            parts.push(format!(
                r#"<text x="{:.1}" y="{:.1}" text-anchor="middle" fill="{text_fill}" font-size="9.5" font-weight="500">{}</text>"#,
                tile.center_x,
                tile.center_y + 3.2,
                escape_xml(&label)
            ));
        }
    }
}

fn append_tower_bullseye_and_labels(
    planar: &PlanarLayout,
    theme: &ThemePalette,
    parts: &mut Vec<String>,
) {
    let safe_r = planar.inner_core_radius * 0.28;
    let max_dot_r = planar.inner_core_radius * 0.78;
    let raw_len = planar.center_of_mass[0].hypot(planar.center_of_mass[1]);
    let dot_r = (planar.eccentricity * planar.inner_core_radius * 0.85).min(max_dot_r);
    let (dot_x, dot_y) = if raw_len > 1e-6 {
        (
            planar.center_of_mass[0] / raw_len * dot_r,
            planar.center_of_mass[1] / raw_len * dot_r,
        )
    } else {
        (0.0, 0.0)
    };
    let com_color = if planar.eccentricity > 0.22 {
        theme.warning
    } else {
        theme.primary
    };
    let label_y = if dot_y >= 0.0 {
        dot_y + 17.0
    } else {
        dot_y - 10.0
    };
    parts.push(format!(
        r#"<circle cx="0" cy="0" r="{safe_r:.1}" fill="none" stroke="{muted}" stroke-width="0.9" stroke-dasharray="3 3" opacity="0.65" />
<line x1="-14" y1="0" x2="14" y2="0" stroke="{muted}" stroke-width="1" opacity="0.7" />
<line x1="0" y1="-14" x2="0" y2="14" stroke="{muted}" stroke-width="1" opacity="0.7" />
<line x1="0" y1="0" x2="{dot_x:.1}" y2="{dot_y:.1}" stroke="{com_color}" stroke-width="2" />
<circle cx="{dot_x:.1}" cy="{dot_y:.1}" r="5.5" fill="{com_color}" stroke="{bg}" stroke-width="1.6" />
<text x="{dot_x:.1}" y="{label_y:.1}" text-anchor="middle" fill="{com_color}" font-size="10.5" font-weight="600">重心 {:.1}%</text>"#,
        planar.eccentricity * 100.0,
        muted = theme.text_muted,
        bg = theme.canvas_bg,
    ));

    let mut ranked = planar.sectors.clone();
    ranked.sort_by_key(|a| std::cmp::Reverse(a.code_lines));
    let top_groups: HashSet<String> = ranked.into_iter().take(18).map(|s| s.group_name).collect();

    for sector in &planar.sectors {
        if planar.sectors.len() > 18 && !top_groups.contains(&sector.group_name) {
            continue;
        }
        let mid = (sector.start_angle + sector.end_angle) * 0.5;
        let (cos, sin) = (mid.cos(), mid.sin());
        let x0 = (planar.outer_radius + 4.0) * cos;
        let y0 = (planar.outer_radius + 4.0) * sin;
        let x1 = (planar.outer_radius + 14.0) * cos;
        let y1 = (planar.outer_radius + 14.0) * sin;
        let xt = (planar.outer_radius + 20.0) * cos;
        let yt = (planar.outer_radius + 20.0) * sin + 3.5;
        let anchor = if cos.abs() < 0.12 {
            "middle"
        } else if cos > 0.0 {
            "start"
        } else {
            "end"
        };
        let pct = (sector.share * 100.0).round() as usize;
        let caption = if pct >= 1 {
            format!("{} · {pct}%", sector.group_name)
        } else {
            sector.group_name.clone()
        };
        parts.push(format!(
            r#"<line x1="{x0:.1}" y1="{y0:.1}" x2="{x1:.1}" y2="{y1:.1}" stroke="{}" stroke-width="1" />
<text x="{xt:.1}" y="{yt:.1}" text-anchor="{anchor}" fill="{}" font-size="11.5" font-weight="600">{}</text>"#,
            theme.border,
            theme.text_main,
            escape_xml(&caption)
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
    fn tower_markup_renders_rings_tiles_and_bullseye() {
        let nodes = vec![GraphNode {
            id: "demo::core".to_string(),
            name: "core".to_string(),
            qualified_name: "demo::core".to_string(),
            crate_name: "demo".to_string(),
            group_name: "core".to_string(),
            relative_path: "src/core.rs".to_string(),
            kind: NodeKind::File,
            role: NodeRole::Core,
            parent_id: None,
            is_entry_or_wiring: false,
            cluster_members: Vec::new(),
            metrics: NodeMetrics {
                code_lines: 120,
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
        let svg = build_tower_markup(
            &view,
            &balance,
            MetricLens::Volume,
            &palette_for(ThemeId::SlateCyan),
            true,
        );
        assert!(svg.contains("<circle "));
        assert!(svg.contains("<path d=\"M "));
        assert!(svg.contains("重心 "));
    }
}
