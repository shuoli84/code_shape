use std::fs;
use std::path::PathBuf;
use std::sync::Arc;

use crate::application::analyze_repo::AnalyzeRepoUseCase;
use crate::application::ports::{ImageFormat, LanguageFilter, MetricLens, ScanOptions, ThemeId};
use crate::application::render_diagrams::{RenderBatchRequest, RenderDiagramsUseCase};
use crate::application::report_dto::{
    format_report_markdown, format_report_text, StructuredReportDto,
};
use crate::domain::repo_graph::ShapeMode;
use crate::view::cli::options::{AnalyzeArgs, ReportFormat};

pub struct AnalyzeCmdInput {
    pub path: PathBuf,
    pub lang: LanguageFilter,
    pub excludes: Vec<String>,
    pub format: ReportFormat,
    pub out_dir: Option<PathBuf>,
    pub modes: Vec<ShapeMode>,
    pub image_format: Option<ImageFormat>,
    pub lens: MetricLens,
    pub theme: ThemeId,
    pub folded: bool,
    pub show_edges: bool,
    pub png_scale: u8,
}

impl From<AnalyzeArgs> for AnalyzeCmdInput {
    fn from(args: AnalyzeArgs) -> Self {
        Self {
            path: args.path,
            lang: LanguageFilter::from(args.lang),
            excludes: args.exclude,
            format: if args.json { ReportFormat::Json } else { args.format },
            out_dir: args.out_dir,
            modes: args.mode.to_modes(),
            image_format: args.image_format.to_image_format(),
            lens: MetricLens::from(args.lens),
            theme: ThemeId::from(args.theme),
            folded: !args.no_fold,
            show_edges: !args.no_edges,
            png_scale: args.scale,
        }
    }
}

pub fn run_analyze_cmd(
    input: AnalyzeCmdInput,
    analyzer: Arc<AnalyzeRepoUseCase>,
    renderer: Arc<RenderDiagramsUseCase>,
) -> Result<(), String> {
    let options = ScanOptions {
        lang: input.lang,
        excludes: input.excludes,
    };
    let analysis = analyzer
        .execute_with_options(&input.path, &options)
        .map_err(|e| e.to_string())?;
    let mut dto = StructuredReportDto::from(&analysis);

    if let Some(dir) = &input.out_dir {
        fs::create_dir_all(dir)
            .map_err(|e| format!("无法创建输出目录 {}: {e}", dir.display()))?;

        if let Some(img_fmt) = input.image_format {
            let paths = renderer
                .render_to_dir(
                    &analysis,
                    dir,
                    &RenderBatchRequest {
                        modes: input.modes,
                        format: img_fmt,
                        lens: input.lens,
                        theme: input.theme,
                        folded: input.folded,
                        show_edges: input.show_edges,
                        png_scale: input.png_scale,
                    },
                )
                .map_err(|e| e.to_string())?;
            dto.artifacts.diagrams = paths.into_iter().map(|p| p.display().to_string()).collect();
        }

        let json_path = dir.join("report.json");
        let md_path = dir.join("report.md");
        dto.artifacts.report_json = Some(json_path.display().to_string());
        dto.artifacts.report_md = Some(md_path.display().to_string());

        let json_text =
            serde_json::to_string_pretty(&dto).map_err(|e| format!("JSON 序列化失败: {e}"))?;
        let md_text = format_report_markdown(&dto);
        fs::write(&json_path, json_text)
            .map_err(|e| format!("写入 {} 失败: {e}", json_path.display()))?;
        fs::write(&md_path, md_text)
            .map_err(|e| format!("写入 {} 失败: {e}", md_path.display()))?;
    }

    match input.format {
        ReportFormat::Json => {
            let text =
                serde_json::to_string_pretty(&dto).map_err(|e| format!("JSON 序列化失败: {e}"))?;
            println!("{text}");
        }
        ReportFormat::Markdown => {
            print!("{}", format_report_markdown(&dto));
        }
        ReportFormat::Text => {
            print!("{}", format_report_text(&dto));
        }
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use tempfile::TempDir;

    use super::*;
    use crate::application::ports::{
        AppError, DiagramRenderOptions, DiagramRendererPort, RepoScannerPort,
    };
    use crate::domain::analysis::RepoAnalysis;
    use crate::domain::repo_graph::{GraphNode, NodeKind, NodeMetrics, NodeRole, RawScannedRepo};

    struct StubScanner;
    impl RepoScannerPort for StubScanner {
        fn scan_repo(&self, path: &Path) -> Result<RawScannedRepo, AppError> {
            Ok(RawScannedRepo {
                repo_name: "analyze_cmd_test".to_string(),
                root_path: path.display().to_string(),
                languages: vec!["rust".to_string()],
                crate_names: vec!["analyze_cmd_test".to_string()],
                nodes: vec![GraphNode {
                    id: "analyze_cmd_test::core".to_string(),
                    name: "core".to_string(),
                    qualified_name: "analyze_cmd_test::core".to_string(),
                    crate_name: "analyze_cmd_test".to_string(),
                    group_name: "core".to_string(),
                    relative_path: "src/core.rs".to_string(),
                    kind: NodeKind::File,
                    role: NodeRole::Core,
                    parent_id: None,
                    is_entry_or_wiring: false,
                    cluster_members: Vec::new(),
                    metrics: NodeMetrics {
                        code_lines: 60,
                        test_lines: 20,
                        pub_items: 2,
                        fn_count: 2,
                        max_fn_lines: 15,
                        ..NodeMetrics::default()
                    },
                }],
                edges: Vec::new(),
            })
        }
    }

    struct StubRenderer;
    impl DiagramRendererPort for StubRenderer {
        fn render_svg(
            &self,
            _analysis: &RepoAnalysis,
            _options: DiagramRenderOptions,
        ) -> Result<String, AppError> {
            Ok("<svg/>".to_string())
        }

        fn render_png(
            &self,
            _analysis: &RepoAnalysis,
            _options: DiagramRenderOptions,
        ) -> Result<Vec<u8>, AppError> {
            Ok(vec![137, 80, 78, 71])
        }
    }

    #[test]
    fn run_analyze_cmd_writes_reports_and_diagrams() {
        let dir = TempDir::new().expect("tempdir");
        let out_dir = dir.path().join("out");
        let analyzer = Arc::new(AnalyzeRepoUseCase::new(Arc::new(StubScanner)));
        let renderer = Arc::new(RenderDiagramsUseCase::new(Arc::new(StubRenderer)));

        for fmt in [ReportFormat::Text, ReportFormat::Markdown, ReportFormat::Json] {
            run_analyze_cmd(
                AnalyzeCmdInput {
                    path: dir.path().to_path_buf(),
                    lang: LanguageFilter::Auto,
                    excludes: Vec::new(),
                    format: fmt,
                    out_dir: Some(out_dir.clone()),
                    modes: vec![ShapeMode::Tower],
                    image_format: Some(ImageFormat::Svg),
                    lens: MetricLens::Volume,
                    theme: ThemeId::SlateCyan,
                    folded: true,
                    show_edges: true,
                    png_scale: 1,
                },
                analyzer.clone(),
                renderer.clone(),
            )
            .expect("run analyze cmd");
        }

        let report_json = fs::read_to_string(out_dir.join("report.json")).expect("read json");
        let parsed: StructuredReportDto =
            serde_json::from_str(&report_json).expect("valid report json");
        assert_eq!(parsed.repo_name, "analyze_cmd_test");
        assert_eq!(parsed.artifacts.diagrams.len(), 1);
        assert!(out_dir.join("report.md").exists());
        assert!(out_dir.join("tower.svg").exists());
    }
}
