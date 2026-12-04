use std::fs;
use std::path::PathBuf;
use std::sync::Arc;

use crate::application::compare_repos::CompareReposUseCase;
use crate::application::ports::{ImageFormat, LanguageFilter, MetricLens, ScanOptions, ThemeId};
use crate::application::render_diagrams::{RenderBatchRequest, RenderDiagramsUseCase};
use crate::application::report_dto::{
    format_diff_markdown, format_diff_text, StructuredReportDto,
};
use crate::domain::repo_graph::ShapeMode;
use crate::view::cli::options::{CliOutcome, CompareArgs, ReportFormat};

pub struct CompareCmdInput {
    pub before: PathBuf,
    pub after: PathBuf,
    pub lang: LanguageFilter,
    pub excludes: Vec<String>,
    pub format: ReportFormat,
    pub out_dir: Option<PathBuf>,
    pub image_format: Option<ImageFormat>,
    pub fail_on_degraded: bool,
}

impl From<CompareArgs> for CompareCmdInput {
    fn from(args: CompareArgs) -> Self {
        Self {
            before: args.before,
            after: args.after,
            lang: LanguageFilter::from(args.lang),
            excludes: args.exclude,
            format: if args.json { ReportFormat::Json } else { args.format },
            out_dir: args.out_dir,
            image_format: args.image_format.to_image_format(),
            fail_on_degraded: args.fail_on_degraded,
        }
    }
}

pub fn run_compare_cmd(
    input: CompareCmdInput,
    comparer: Arc<CompareReposUseCase>,
    renderer: Arc<RenderDiagramsUseCase>,
) -> Result<CliOutcome, String> {
    let options = ScanOptions {
        lang: input.lang,
        excludes: input.excludes,
    };
    let (mut diff, after_analysis) = comparer
        .execute_with_options(&input.before, &input.after, &options)
        .map_err(|e| e.to_string())?;

    if let Some(dir) = &input.out_dir {
        fs::create_dir_all(dir)
            .map_err(|e| format!("无法创建输出目录 {}: {e}", dir.display()))?;

        if let Some(analysis) = &after_analysis {
            let after_report = StructuredReportDto::from(analysis);
            let after_report_path = dir.join("report.json");
            let report_json = serde_json::to_string_pretty(&after_report)
                .map_err(|e| format!("JSON 序列化失败: {e}"))?;
            fs::write(&after_report_path, report_json)
                .map_err(|e| format!("写入 {} 失败: {e}", after_report_path.display()))?;

            if let Some(img_fmt) = input.image_format {
                let paths = renderer
                    .render_to_dir(
                        analysis,
                        dir,
                        &RenderBatchRequest {
                            modes: vec![ShapeMode::Tower, ShapeMode::City, ShapeMode::Polyhedron],
                            format: img_fmt,
                            lens: MetricLens::Volume,
                            theme: ThemeId::SlateCyan,
                            folded: true,
                            show_edges: true,
                            png_scale: 1,
                        },
                    )
                    .map_err(|e| e.to_string())?;
                diff.artifacts.diagrams = paths.into_iter().map(|p| p.display().to_string()).collect();
            }
        }

        let diff_json_path = dir.join("diff.json");
        let diff_md_path = dir.join("diff.md");
        diff.artifacts.report_json = Some(diff_json_path.display().to_string());
        diff.artifacts.report_md = Some(diff_md_path.display().to_string());

        let diff_json =
            serde_json::to_string_pretty(&diff).map_err(|e| format!("JSON 序列化失败: {e}"))?;
        let diff_md = format_diff_markdown(&diff);
        fs::write(&diff_json_path, diff_json)
            .map_err(|e| format!("写入 {} 失败: {e}", diff_json_path.display()))?;
        fs::write(&diff_md_path, diff_md)
            .map_err(|e| format!("写入 {} 失败: {e}", diff_md_path.display()))?;
    }

    match input.format {
        ReportFormat::Json => {
            let text =
                serde_json::to_string_pretty(&diff).map_err(|e| format!("JSON 序列化失败: {e}"))?;
            println!("{text}");
        }
        ReportFormat::Markdown => {
            print!("{}", format_diff_markdown(&diff));
        }
        ReportFormat::Text => {
            print!("{}", format_diff_text(&diff));
        }
    }

    if input.fail_on_degraded && diff.degraded {
        Ok(CliOutcome::Degraded)
    } else {
        Ok(CliOutcome::Ok)
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use tempfile::TempDir;

    use super::*;
    use crate::application::analyze_repo::AnalyzeRepoUseCase;
    use crate::application::ports::{
        AppError, DiagramRenderOptions, DiagramRendererPort, RepoScannerPort,
    };
    use crate::domain::analysis::RepoAnalysis;
    use crate::domain::repo_graph::{GraphNode, NodeKind, NodeMetrics, NodeRole, RawScannedRepo};

    struct StubScanner {
        test_lines: usize,
    }

    impl RepoScannerPort for StubScanner {
        fn scan_repo(&self, path: &Path) -> Result<RawScannedRepo, AppError> {
            Ok(RawScannedRepo {
                repo_name: "compare_cmd_test".to_string(),
                root_path: path.display().to_string(),
                languages: vec!["rust".to_string()],
                crate_names: vec!["compare_cmd_test".to_string()],
                nodes: vec![GraphNode {
                    id: "compare_cmd_test::core".to_string(),
                    name: "core".to_string(),
                    qualified_name: "compare_cmd_test::core".to_string(),
                    crate_name: "compare_cmd_test".to_string(),
                    group_name: "core".to_string(),
                    relative_path: "src/core.rs".to_string(),
                    kind: NodeKind::File,
                    role: NodeRole::Core,
                    parent_id: None,
                    is_entry_or_wiring: false,
                    cluster_members: Vec::new(),
                    metrics: NodeMetrics {
                        code_lines: 120,
                        test_lines: self.test_lines,
                        pub_items: 2,
                        fn_count: 2,
                        max_fn_lines: 20,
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
    fn run_compare_cmd_writes_diff_artifacts_and_honors_fail_on_degraded() {
        let dir = TempDir::new().expect("tempdir");
        let out_dir = dir.path().join("out");

        let before_analyzer = AnalyzeRepoUseCase::new(Arc::new(StubScanner { test_lines: 40 }));
        let before_dto =
            StructuredReportDto::from(&before_analyzer.execute(dir.path()).expect("before"));
        let before_json = dir.path().join("before.json");
        fs::write(
            &before_json,
            serde_json::to_string(&before_dto).expect("serialize"),
        )
        .expect("write before");

        let after_analyzer = Arc::new(AnalyzeRepoUseCase::new(Arc::new(StubScanner {
            test_lines: 0,
        })));
        let comparer = Arc::new(CompareReposUseCase::new(after_analyzer));
        let renderer = Arc::new(RenderDiagramsUseCase::new(Arc::new(StubRenderer)));

        let degraded = run_compare_cmd(
            CompareCmdInput {
                before: before_json.clone(),
                after: dir.path().to_path_buf(),
                lang: LanguageFilter::Auto,
                excludes: Vec::new(),
                format: ReportFormat::Json,
                out_dir: Some(out_dir.clone()),
                image_format: Some(ImageFormat::Svg),
                fail_on_degraded: true,
            },
            comparer.clone(),
            renderer.clone(),
        )
        .expect("compare degraded");
        assert_eq!(degraded, CliOutcome::Degraded);
        assert!(out_dir.join("diff.json").exists());
        assert!(out_dir.join("diff.md").exists());
        assert!(out_dir.join("report.json").exists());
        assert!(out_dir.join("tower.svg").exists());

        let allowed = run_compare_cmd(
            CompareCmdInput {
                before: before_json,
                after: dir.path().to_path_buf(),
                lang: LanguageFilter::Auto,
                excludes: Vec::new(),
                format: ReportFormat::Text,
                out_dir: None,
                image_format: None,
                fail_on_degraded: false,
            },
            comparer,
            renderer,
        )
        .expect("compare allowed");
        assert_eq!(allowed, CliOutcome::Ok);
    }
}
