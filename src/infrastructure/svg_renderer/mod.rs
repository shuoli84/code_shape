mod city;
mod polyhedron;
mod theme;
mod tower;

use std::sync::{Arc, OnceLock};

use crate::application::ports::{
    AppError, DiagramRenderOptions, DiagramRendererPort, MetricLens,
};
use crate::domain::analysis::{RepoAnalysis, ShapeViewData};
use crate::domain::balance::BalanceReport;
use crate::domain::repo_graph::ShapeMode;

use self::city::build_city_markup;
use self::polyhedron::build_polyhedron_markup;
use self::theme::{escape_xml, palette_for, truncate_chars, ThemePalette};
use self::tower::build_tower_markup;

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

fn build_standalone_svg(analysis: &RepoAnalysis, options: DiagramRenderOptions) -> String {
    let theme = palette_for(options.theme);
    let view = if options.folded {
        &analysis.folded
    } else {
        &analysis.raw
    };
    let b = &analysis.balance;
    let (w, h, cx, cy) = (1600, 1200, 975, 605);

    let inner = match options.mode {
        ShapeMode::Tower => build_tower_markup(view, b, options.lens, &theme, options.show_edges),
        ShapeMode::City => build_city_markup(view, b, options.lens, &theme, options.show_edges),
        ShapeMode::Polyhedron => {
            build_polyhedron_markup(view, b, options.lens, &theme, options.show_edges)
        }
    };

    let (mode_label, lens_label, subtitle, shape_stat) = build_header_captions(view, b, options);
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

fn build_header_captions(
    view: &ShapeViewData,
    b: &BalanceReport,
    options: DiagramRenderOptions,
) -> (&'static str, &'static str, String, String) {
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
    (mode_label, lens_label, subtitle, shape_stat)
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
