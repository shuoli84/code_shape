use std::collections::{HashMap, HashSet};
use std::f64::consts::PI;
use std::sync::{Arc, OnceLock};

use crate::application::ports::{
    AppError, DiagramRenderOptions, DiagramRendererPort, MetricLens, ThemeId,
};
use crate::domain::analysis::{RepoAnalysis, ShapeViewData};
use crate::domain::balance::BalanceReport;
use crate::domain::repo_graph::{GraphNode, NodeRole, ShapeMode};

#[derive(Clone, Copy)]
struct ThemePalette {
    is_dark: bool,
    canvas_bg: &'static str,
    surface_bg: &'static str,
    surface_alt_bg: &'static str,
    border: &'static str,
    text_main: &'static str,
    text_muted: &'static str,
    primary: &'static str,
    warning: &'static str,
    grid_line: &'static str,
    edge_normal: &'static str,
    muted_block: &'static str,
    scale_steps: [&'static str; 3],
    group_palette: [&'static str; 6],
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

struct NodeStyle {
    fill_hex: &'static str,
    outline_hex: &'static str,
    flagged: bool,
    lightweight: bool,
}

pub struct ResvgDiagramRenderer {
    fontdb: OnceLock<Arc<resvg::usvg::fontdb::Database>>,
}

impl ResvgDiagramRenderer {
    pub fn new() -> Self {
        Self {
            fontdb: OnceLock::new(),
        }
    }

    fn load_fontdb(&self) -> Arc<resvg::usvg::fontdb::Database> {
        self.fontdb
            .get_or_init(|| {
                let mut db = resvg::usvg::fontdb::Database::new();
                db.load_system_fonts();
                Arc::new(db)
            })
            .clone()
    }
}

impl Default for ResvgDiagramRenderer {
    fn default() -> Self {
        Self::new()
    }
}

impl DiagramRendererPort for ResvgDiagramRenderer {
    fn render_svg(
        &self,
        analysis: &RepoAnalysis,
        options: DiagramRenderOptions,
    ) -> Result<String, AppError> {
        Ok(build_standalone_svg(analysis, options))
    }

    fn render_png(
        &self,
        analysis: &RepoAnalysis,
        options: DiagramRenderOptions,
    ) -> Result<Vec<u8>, AppError> {
        let svg = build_standalone_svg(analysis, options);
        let usvg_opt = resvg::usvg::Options {
            fontdb: self.load_fontdb(),
            font_family: "PingFang SC".to_string(),
            ..Default::default()
        };

        let tree = resvg::usvg::Tree::from_str(&svg, &usvg_opt)
            .map_err(|e| AppError::RenderFailed(format!("SVG 解析失败: {e}")))?;

        let scale = options.png_scale.clamp(1, 2) as f32;
        let width = (tree.size().width() * scale).ceil() as u32;
        let height = (tree.size().height() * scale).ceil() as u32;
        let mut pixmap = resvg::tiny_skia::Pixmap::new(width, height)
            .ok_or_else(|| AppError::RenderFailed("无法分配 PNG 像素缓冲".to_string()))?;

        let transform = resvg::tiny_skia::Transform::from_scale(scale, scale);
        resvg::render(&tree, transform, &mut pixmap.as_mut());
        pixmap
            .encode_png()
            .map_err(|e| AppError::RenderFailed(format!("PNG 编码失败: {e}")))
    }
}

fn palette_for(id: ThemeId) -> ThemePalette {
    match id {
        ThemeId::SlateCyan => SLATE_CYAN,
        ThemeId::BlueprintIndigo => BLUEPRINT_INDIGO,
        ThemeId::CarbonRust => CARBON_RUST,
    }
}

fn build_standalone_svg(analysis: &RepoAnalysis, options: DiagramRenderOptions) -> String {
    let theme = palette_for(options.theme);
    let view = if options.folded {
        &analysis.folded
    } else {
        &analysis.raw
    };
    let b = &analysis.balance;
    let w = 1600;
    let h = 1200;
    let cx = 975;
    let cy = 605;

    let inner = match options.mode {
        ShapeMode::Tower => build_tower_markup(view, b, options.lens, &theme, options.show_edges),
        ShapeMode::City => build_city_markup(view, b, options.lens, &theme, options.show_edges),
        ShapeMode::Polyhedron => {
            build_polyhedron_markup(view, b, options.lens, &theme, options.show_edges)
        }
    };

    let mode_label = match options.mode {
        ShapeMode::Tower => "2D 分层塔（同心扇区靶盘）",
        ShapeMode::City => "2D 代码城市（嵌套矩形树图）",
        ShapeMode::Polyhedron => "2D 多面体晶格（力导向凸包）",
    };
    let lens_label = match options.lens {
        MetricLens::Volume => "体量分布",
        MetricLens::Coupling => "依赖耦合",
        MetricLens::Complexity => "内部复杂度",
        MetricLens::Test => "测试覆盖",
    };

    let cluster_suffix = if options.folded && b.folded_cluster_count > 0 {
        format!("→{}簇", b.folded_cluster_count)
    } else {
        String::new()
    };
    let subtitle = format!(
        "{} LOC · {} 测试行 · 核心 {} / 薄接口 {}{} / 胖接口 {}",
        b.total_code_lines,
        b.total_test_lines,
        b.core_node_count,
        b.thin_endpoint_count,
        cluster_suffix,
        b.fat_endpoint_count
    );

    let shape_stat = match options.mode {
        ShapeMode::Tower => format!(
            "核心重心偏心率：{:.1}% · L0–L{}",
            view.planar.eccentricity * 100.0,
            view.topology.max_depth_layer
        ),
        ShapeMode::City => format!(
            "核心体量 Gini：{:.3} · {} 街区",
            b.volume_gini,
            view.city.districts.len()
        ),
        ShapeMode::Polyhedron => format!(
            "晶格饱满度：{:.0}% · {} 组凸包",
            view.planar_polyhedron.isotropy * 100.0,
            view.planar_polyhedron.group_hulls.len()
        ),
    };

    let score_svg = build_score_bars_svg(b, &theme);
    let findings_svg = build_findings_list_svg(b, &theme);
    let card_h = if b.findings.is_empty() { 270 } else { 395 };

    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<svg xmlns="http://www.w3.org/2000/svg" width="{w}" height="{h}" viewBox="0 0 {w} {h}" font-family="PingFang SC, Hiragino Sans GB, Microsoft YaHei, Noto Sans CJK SC, Helvetica Neue, Arial, sans-serif">
  <rect width="{w}" height="{h}" fill="{canvas_bg}" />

  <rect x="32" y="32" width="356" height="{card_h}" rx="6" fill="{surface_bg}" stroke="{border}" stroke-width="1" />
  <text x="48" y="64" fill="{text_main}" font-size="20" font-weight="700">{repo_name}</text>
  <text x="48" y="86" fill="{text_muted}" font-size="12">{mode_label} · {lens_label}</text>
  <text x="48" y="106" fill="{text_muted}" font-size="10.5">{subtitle}</text>
  {score_svg}
  <text x="48" y="264" fill="{text_main}" font-size="12" font-weight="600">{shape_stat}</text>
  {findings_svg}

  <g transform="translate({cx}, {cy})">
    {inner}
  </g>

  <rect x="32" y="{leg_y}" width="356" height="84" rx="6" fill="{surface_bg}" stroke="{border}" stroke-width="1" />
  <rect x="48" y="{leg_r1}" width="14" height="10" fill="{primary}" />
  <text x="70" y="{leg_t1}" fill="{text_main}" font-size="12">核心骨架模块</text>
  <rect x="48" y="{leg_r2}" width="14" height="10" fill="{primary}" fill-opacity="0.55" stroke="{border}" stroke-dasharray="3 2" />
  <text x="70" y="{leg_t2}" fill="{text_muted}" font-size="12">健康薄接口 / 折叠簇</text>
  <rect x="48" y="{leg_r3}" width="14" height="10" fill="{warning}" />
  <text x="70" y="{leg_t3}" fill="{warning}" font-size="12">失衡警示（胖接口 / 循环依赖 / 双向耦合）</text>
</svg>"#,
        canvas_bg = theme.canvas_bg,
        surface_bg = theme.surface_bg,
        border = theme.border,
        text_main = theme.text_main,
        text_muted = theme.text_muted,
        primary = theme.primary,
        warning = theme.warning,
        repo_name = escape_xml(&analysis.repo_name),
        subtitle = escape_xml(&subtitle),
        shape_stat = escape_xml(&shape_stat),
        leg_y = h - 116,
        leg_r1 = h - 94,
        leg_t1 = h - 85,
        leg_r2 = h - 72,
        leg_t2 = h - 63,
        leg_r3 = h - 50,
        leg_t3 = h - 41,
    )
}

fn build_score_bars_svg(b: &BalanceReport, theme: &ThemePalette) -> String {
    let rows = [
        ("综合均衡", b.overall_score),
        ("核心体量", b.volume_score),
        ("依赖耦合", b.coupling_score),
        ("内部复杂", b.complexity_score),
        ("测试覆盖", b.test_score),
    ];
    let mut out = String::new();
    for (idx, (label, val)) in rows.iter().enumerate() {
        let y = 134 + idx * 24;
        let bar_w = ((val / 100.0) * 130.0).clamp(6.0, 130.0);
        let color = if *val < 60.0 {
            theme.warning
        } else {
            theme.primary
        };
        let val_color = if *val < 60.0 {
            theme.warning
        } else {
            theme.text_main
        };
        out.push_str(&format!(
            r#"<text x="48" y="{y}" fill="{muted}" font-size="13">{label}</text>
<rect x="116" y="{ry}" width="130" height="8" rx="2" fill="{alt}" />
<rect x="116" y="{ry}" width="{bar_w:.1}" height="8" rx="2" fill="{color}" />
<text x="256" y="{y}" fill="{val_color}" font-size="13" font-weight="600">{val:.1}</text>
"#,
            ry = y - 10,
            muted = theme.text_muted,
            alt = theme.surface_alt_bg,
        ));
    }
    out
}

fn build_findings_list_svg(b: &BalanceReport, theme: &ThemePalette) -> String {
    if b.findings.is_empty() {
        return format!(
            r#"<text x="48" y="286" fill="{}" font-size="12">未检出显著结构失衡热点</text>"#,
            theme.primary
        );
    }
    let mut out = format!(
        r#"<text x="48" y="284" fill="{}" font-size="11.5" font-weight="600">关键诊断热点 ({})</text>"#,
        theme.text_muted,
        b.findings.len()
    );
    for (idx, f) in b.findings.iter().take(4).enumerate() {
        let y = 306 + idx * 24;
        let text = truncate_chars(&f.title, 30);
        out.push_str(&format!(
            r#"<text x="48" y="{y}" fill="{}" font-size="12">• {}</text>"#,
            theme.warning,
            escape_xml(&text)
        ));
    }
    out
}

fn build_tower_markup(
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

    for tile in &planar.tiles {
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

    append_tower_bullseye_and_labels(planar, theme, &mut parts);
    parts.join("\n")
}

fn append_tower_bullseye_and_labels(
    planar: &crate::domain::planar_layout::PlanarLayout,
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

fn build_city_markup(
    view: &ShapeViewData,
    balance: &BalanceReport,
    lens: MetricLens,
    theme: &ThemePalette,
    show_edges: bool,
) -> String {
    let city = &view.city;
    let scale = 840.0 / city.ground_extent.max(1.0);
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

    for d in &city.districts {
        let x = (d.position.x - d.size.x * 0.5) * scale;
        let y = (d.position.z - d.size.z * 0.5) * scale;
        let w = d.size.x * scale;
        let h = d.size.z * scale;
        parts.push(format!(
            r#"<rect x="{x:.1}" y="{y:.1}" width="{w:.1}" height="{h:.1}" rx="4" fill="{}" stroke="{}" stroke-width="1.2" />"#,
            theme.surface_alt_bg, theme.border
        ));
    }

    for b in &city.buildings {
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

    for d in &city.districts {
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

    if show_edges {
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

    parts.join("\n")
}

fn build_polyhedron_markup(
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
        let color = theme.group_palette[idx % theme.group_palette.length_or_6()];
        let pts = format_points(&hull.polygon);
        parts.push(format!(
            r#"<polygon points="{pts}" fill="{color}" fill-opacity="0.08" stroke="{color}" stroke-width="1.1" stroke-opacity="0.52" />"#
        ));
    }

    if show_edges {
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

    for pn in &poly.nodes {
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

    let mut ranked_hulls = poly.group_hulls.clone();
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

    parts.join("\n")
}

fn resolve_node_style(
    node: &GraphNode,
    view: &ShapeViewData,
    balance: &BalanceReport,
    lens: MetricLens,
    theme: &ThemePalette,
    group_idx: usize,
) -> NodeStyle {
    let m = &node.metrics;
    let lightweight = node.role.is_lightweight_endpoint();
    let total_loc = balance.total_code_lines.max(1) as f64;

    if node.role == NodeRole::FatEndpoint && lens != MetricLens::Test {
        return NodeStyle {
            fill_hex: theme.warning,
            outline_hex: theme.text_main,
            flagged: true,
            lightweight: false,
        };
    }

    match lens {
        MetricLens::Volume => {
            let is_god = node.role == NodeRole::Core
                && view.nodes.len() >= 4
                && balance.total_code_lines >= 80
                && (m.code_lines as f64 / total_loc) > 0.4;
            if is_god {
                NodeStyle {
                    fill_hex: theme.warning,
                    outline_hex: theme.text_main,
                    flagged: true,
                    lightweight: false,
                }
            } else if node.role == NodeRole::Wiring {
                NodeStyle {
                    fill_hex: theme.muted_block,
                    outline_hex: theme.border,
                    flagged: false,
                    lightweight: true,
                }
            } else {
                NodeStyle {
                    fill_hex: theme.group_palette[group_idx % theme.group_palette.len()],
                    outline_hex: theme.border,
                    flagged: false,
                    lightweight,
                }
            }
        }
        MetricLens::Coupling => {
            if m.in_cycle
                || (node.role == NodeRole::Core && m.fan_in >= 3 && m.instability > 0.6)
            {
                NodeStyle {
                    fill_hex: theme.warning,
                    outline_hex: theme.text_main,
                    flagged: true,
                    lightweight: false,
                }
            } else if m.fan_in + m.fan_out == 0 || lightweight {
                NodeStyle {
                    fill_hex: theme.muted_block,
                    outline_hex: theme.border,
                    flagged: false,
                    lightweight,
                }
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
        MetricLens::Complexity => {
            if m.max_fn_lines > crate::domain::balance::FN_LINES_WARNING_THRESHOLD
                || m.max_fn_complexity >= crate::domain::balance::FN_COMPLEXITY_WARNING_THRESHOLD
                || m.unsafe_count > 0
            {
                NodeStyle {
                    fill_hex: theme.warning,
                    outline_hex: theme.text_main,
                    flagged: true,
                    lightweight: false,
                }
            } else if lightweight {
                NodeStyle {
                    fill_hex: theme.muted_block,
                    outline_hex: theme.border,
                    flagged: false,
                    lightweight: true,
                }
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
        MetricLens::Test => {
            if node.role == NodeRole::Wiring && m.code_lines < 30 && m.test_lines == 0 {
                NodeStyle {
                    fill_hex: theme.muted_block,
                    outline_hex: theme.border,
                    flagged: false,
                    lightweight: true,
                }
            } else if m.test_lines == 0 && m.code_lines >= 45 && !lightweight {
                NodeStyle {
                    fill_hex: theme.warning,
                    outline_hex: theme.text_main,
                    flagged: true,
                    lightweight: false,
                }
            } else if m.test_lines == 0 {
                NodeStyle {
                    fill_hex: theme.muted_block,
                    outline_hex: theme.border,
                    flagged: false,
                    lightweight,
                }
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
    }
}

trait PaletteLen {
    fn length_or_6(&self) -> usize;
}
impl PaletteLen for [&'static str; 6] {
    fn length_or_6(&self) -> usize {
        self.len()
    }
}

fn describe_annular_sector(a0: f64, a1: f64, r0: f64, r1: f64) -> String {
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

fn regular_hexagon_points(cx: f64, cy: f64, r: f64) -> String {
    (0..6)
        .map(|i| {
            let angle = -PI / 6.0 + (i as f64 * PI) / 3.0;
            format!("{:.1},{:.1}", cx + r * angle.cos(), cy + r * angle.sin())
        })
        .collect::<Vec<_>>()
        .join(" ")
}

fn format_points(pts: &[[f64; 2]]) -> String {
    pts.iter()
        .map(|p| format!("{:.1},{:.1}", p[0], p[1]))
        .collect::<Vec<_>>()
        .join(" ")
}

fn truncate_chars(text: &str, max_chars: usize) -> String {
    if text.chars().count() <= max_chars {
        text.to_string()
    } else {
        let mut s: String = text.chars().take(max_chars.saturating_sub(1)).collect();
        s.push('…');
        s
    }
}

fn escape_xml(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}
