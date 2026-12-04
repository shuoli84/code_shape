use std::f64::consts::PI;

use crate::application::ports::{MetricLens, ThemeId};
use crate::domain::analysis::ShapeViewData;
use crate::domain::balance::{
    BalanceReport, FN_COMPLEXITY_WARNING_THRESHOLD, FN_LINES_WARNING_THRESHOLD,
};
use crate::domain::repo_graph::{GraphNode, NodeRole};

#[derive(Clone, Copy)]
pub(super) struct ThemePalette {
    pub is_dark: bool,
    pub canvas_bg: &'static str,
    pub surface_bg: &'static str,
    pub surface_alt_bg: &'static str,
    pub border: &'static str,
    pub text_main: &'static str,
    pub text_muted: &'static str,
    pub primary: &'static str,
    pub warning: &'static str,
    pub grid_line: &'static str,
    pub edge_normal: &'static str,
    pub muted_block: &'static str,
    pub scale_steps: [&'static str; 3],
    pub group_palette: [&'static str; 6],
}

const SLATE_CYAN: ThemePalette = ThemePalette {
    is_dark: true,
    canvas_bg: "#0F172A",
    surface_bg: "#1E293B",
    surface_alt_bg: "#0F172A",
    border: "#334155",
    text_main: "#F8FAFC",
    text_muted: "#94A3B8",
    primary: "#06B6D4",
    warning: "#F59E0B",
    grid_line: "#1E293B",
    edge_normal: "#38BDF8",
    muted_block: "#475569",
    scale_steps: ["#0E7490", "#06B6D4", "#67E8F9"],
    group_palette: ["#06B6D4", "#3B82F6", "#14B8A6", "#6366F1", "#0EA5E9", "#8B5CF6"],
};

const BLUEPRINT_INDIGO: ThemePalette = ThemePalette {
    is_dark: false,
    canvas_bg: "#FAFAFA",
    surface_bg: "#FFFFFF",
    surface_alt_bg: "#F4F4F5",
    border: "#E4E4E7",
    text_main: "#18181B",
    text_muted: "#71717A",
    primary: "#4F46E5",
    warning: "#DC2626",
    grid_line: "#E4E4E7",
    edge_normal: "#6366F1",
    muted_block: "#A1A1AA",
    scale_steps: ["#C7D2FE", "#6366F1", "#3730A3"],
    group_palette: ["#4F46E5", "#0284C7", "#0D9488", "#7C3AED", "#2563EB", "#475569"],
};

const CARBON_RUST: ThemePalette = ThemePalette {
    is_dark: true,
    canvas_bg: "#171717",
    surface_bg: "#262626",
    surface_alt_bg: "#171717",
    border: "#404040",
    text_main: "#FAFAFA",
    text_muted: "#A3A3A3",
    primary: "#EA580C",
    warning: "#EF4444",
    grid_line: "#262626",
    edge_normal: "#FB923C",
    muted_block: "#525252",
    scale_steps: ["#9A3412", "#EA580C", "#FDBA74"],
    group_palette: ["#EA580C", "#D97706", "#0D9488", "#2563EB", "#CA8A04", "#78716C"],
};

pub(super) struct NodeStyle {
    pub fill_hex: &'static str,
    pub outline_hex: &'static str,
    pub flagged: bool,
    pub lightweight: bool,
}

pub(super) fn palette_for(id: ThemeId) -> ThemePalette {
    match id {
        ThemeId::SlateCyan => SLATE_CYAN,
        ThemeId::BlueprintIndigo => BLUEPRINT_INDIGO,
        ThemeId::CarbonRust => CARBON_RUST,
    }
}

pub(super) fn resolve_node_style(
    node: &GraphNode,
    view: &ShapeViewData,
    balance: &BalanceReport,
    lens: MetricLens,
    theme: &ThemePalette,
    group_idx: usize,
) -> NodeStyle {
    if node.role == NodeRole::FatEndpoint && lens != MetricLens::Test {
        return flagged_style(theme);
    }
    match lens {
        MetricLens::Volume => style_for_volume(node, view, balance, theme, group_idx),
        MetricLens::Coupling => style_for_coupling(node, theme),
        MetricLens::Complexity => style_for_complexity(node, theme),
        MetricLens::Test => style_for_test(node, theme),
    }
}

fn flagged_style(theme: &ThemePalette) -> NodeStyle {
    NodeStyle {
        fill_hex: theme.warning,
        outline_hex: theme.text_main,
        flagged: true,
        lightweight: false,
    }
}

fn muted_style(theme: &ThemePalette, lightweight: bool) -> NodeStyle {
    NodeStyle {
        fill_hex: theme.muted_block,
        outline_hex: theme.border,
        flagged: false,
        lightweight,
    }
}

fn style_for_volume(
    node: &GraphNode,
    view: &ShapeViewData,
    balance: &BalanceReport,
    theme: &ThemePalette,
    group_idx: usize,
) -> NodeStyle {
    let total_loc = balance.total_code_lines.max(1) as f64;
    let is_god = node.role == NodeRole::Core
        && view.nodes.len() >= 4
        && balance.total_code_lines >= 80
        && (node.metrics.code_lines as f64 / total_loc) > 0.4;
    if is_god {
        flagged_style(theme)
    } else if node.role == NodeRole::Wiring {
        muted_style(theme, true)
    } else {
        NodeStyle {
            fill_hex: theme.group_palette[group_idx % theme.group_palette.len()],
            outline_hex: theme.border,
            flagged: false,
            lightweight: node.role.is_lightweight_endpoint(),
        }
    }
}

fn style_for_coupling(node: &GraphNode, theme: &ThemePalette) -> NodeStyle {
    let m = &node.metrics;
    let lightweight = node.role.is_lightweight_endpoint();
    if m.in_cycle || (node.role == NodeRole::Core && m.fan_in >= 3 && m.instability > 0.6) {
        flagged_style(theme)
    } else if m.fan_in + m.fan_out == 0 || lightweight {
        muted_style(theme, lightweight)
    } else {
        let step = if m.instability <= 0.34 {
            0
        } else if m.instability <= 0.67 {
            1
        } else {
            2
        };
        NodeStyle {
            fill_hex: theme.scale_steps[step],
            outline_hex: theme.border,
            flagged: false,
            lightweight: false,
        }
    }
}

fn style_for_complexity(node: &GraphNode, theme: &ThemePalette) -> NodeStyle {
    let m = &node.metrics;
    if m.max_fn_lines > FN_LINES_WARNING_THRESHOLD
        || m.max_fn_complexity >= FN_COMPLEXITY_WARNING_THRESHOLD
        || m.unsafe_count > 0
    {
        flagged_style(theme)
    } else if node.role.is_lightweight_endpoint() {
        muted_style(theme, true)
    } else {
        let step = if m.complexity_score <= 4 {
            0
        } else if m.complexity_score <= 16 {
            1
        } else {
            2
        };
        NodeStyle {
            fill_hex: theme.scale_steps[step],
            outline_hex: theme.border,
            flagged: false,
            lightweight: false,
        }
    }
}

fn style_for_test(node: &GraphNode, theme: &ThemePalette) -> NodeStyle {
    let m = &node.metrics;
    let lightweight = node.role.is_lightweight_endpoint();
    if node.role == NodeRole::Wiring && m.code_lines < 30 && m.test_lines == 0 {
        muted_style(theme, true)
    } else if m.test_lines == 0 && m.code_lines >= 45 && !lightweight {
        flagged_style(theme)
    } else if m.test_lines == 0 {
        muted_style(theme, lightweight)
    } else if m.test_ratio() >= 0.25 {
        NodeStyle {
            fill_hex: theme.primary,
            outline_hex: theme.border,
            flagged: false,
            lightweight,
        }
    } else {
        NodeStyle {
            fill_hex: theme.scale_steps[0],
            outline_hex: theme.border,
            flagged: false,
            lightweight,
        }
    }
}

pub(super) fn describe_annular_sector(a0: f64, a1: f64, r0: f64, r1: f64) -> String {
    let span = (a1 - a0).min(PI * 1.9995);
    let end = a0 + span;
    let large_arc = if span > PI { 1 } else { 0 };
    format!(
        "M {:.1} {:.1} A {r1:.1} {r1:.1} 0 {large_arc} 1 {:.1} {:.1} L {:.1} {:.1} A {r0:.1} {r0:.1} 0 {large_arc} 0 {:.1} {:.1} Z",
        r1 * a0.cos(),
        r1 * a0.sin(),
        r1 * end.cos(),
        r1 * end.sin(),
        r0 * end.cos(),
        r0 * end.sin(),
        r0 * a0.cos(),
        r0 * a0.sin()
    )
}

pub(super) fn regular_hexagon_points(cx: f64, cy: f64, r: f64) -> String {
    (0..6)
        .map(|i| {
            let angle = -PI / 6.0 + (i as f64 * PI) / 3.0;
            format!("{:.1},{:.1}", cx + r * angle.cos(), cy + r * angle.sin())
        })
        .collect::<Vec<_>>()
        .join(" ")
}

pub(super) fn format_points(pts: &[[f64; 2]]) -> String {
    pts.iter()
        .map(|p| format!("{:.1},{:.1}", p[0], p[1]))
        .collect::<Vec<_>>()
        .join(" ")
}

pub(super) fn truncate_chars(text: &str, max_chars: usize) -> String {
    if text.chars().count() <= max_chars {
        text.to_string()
    } else {
        let mut s: String = text.chars().take(max_chars.saturating_sub(1)).collect();
        s.push('…');
        s
    }
}

pub(super) fn escape_xml(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::repo_graph::{NodeKind, NodeMetrics};

    fn sample_node(role: NodeRole, metrics: NodeMetrics) -> GraphNode {
        GraphNode {
            id: "demo::mod".to_string(),
            name: "mod".to_string(),
            qualified_name: "demo::mod".to_string(),
            crate_name: "demo".to_string(),
            group_name: "core".to_string(),
            relative_path: "src/core.rs".to_string(),
            kind: NodeKind::File,
            role,
            parent_id: None,
            is_entry_or_wiring: false,
            cluster_members: Vec::new(),
            metrics,
        }
    }

    #[test]
    fn xml_escape_and_truncation_handle_unicode_cleanly() {
        assert_eq!(escape_xml("a & b <c> \"d\""), "a &amp; b &lt;c&gt; &quot;d&quot;");
        assert_eq!(truncate_chars("短文本", 5), "短文本");
        assert_eq!(truncate_chars("超过长度限制的标题", 5), "超过长度…");
    }

    #[test]
    fn complexity_and_test_styles_flag_hotspots_and_untested_core() {
        let theme = palette_for(ThemeId::SlateCyan);
        let branchy = sample_node(
            NodeRole::Core,
            NodeMetrics {
                code_lines: 80,
                max_fn_lines: 50,
                max_fn_complexity: FN_COMPLEXITY_WARNING_THRESHOLD,
                ..NodeMetrics::default()
            },
        );
        assert!(style_for_complexity(&branchy, &theme).flagged);

        let untested = sample_node(
            NodeRole::Core,
            NodeMetrics {
                code_lines: 80,
                test_lines: 0,
                ..NodeMetrics::default()
            },
        );
        assert!(style_for_test(&untested, &theme).flagged);
    }
}
