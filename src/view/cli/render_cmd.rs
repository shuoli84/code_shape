use std::path::PathBuf;
use std::sync::Arc;

use crate::application::analyze_repo::AnalyzeRepoUseCase;
use crate::application::ports::{ImageFormat, LanguageFilter, MetricLens, ScanOptions, ThemeId};
use crate::application::render_diagrams::{RenderBatchRequest, RenderDiagramsUseCase};
use crate::domain::repo_graph::ShapeMode;
use crate::view::cli::options::RenderArgs;

pub struct RenderCmdInput {
    pub path: PathBuf,
    pub lang: LanguageFilter,
    pub excludes: Vec<String>,
    pub out_dir: PathBuf,
    pub modes: Vec<ShapeMode>,
    pub format: ImageFormat,
    pub lens: MetricLens,
    pub theme: ThemeId,
    pub folded: bool,
    pub show_edges: bool,
    pub png_scale: u8,
}

impl From<RenderArgs> for RenderCmdInput {
    fn from(args: RenderArgs) -> Self {
        Self {
            path: args.path,
            lang: LanguageFilter::from(args.lang),
            excludes: args.exclude,
            out_dir: args.out_dir,
            modes: args.mode.to_modes(),
            format: ImageFormat::from(args.format),
            lens: MetricLens::from(args.lens),
            theme: ThemeId::from(args.theme),
            folded: !args.no_fold,
            show_edges: !args.no_edges,
            png_scale: args.scale,
        }
    }
}

pub fn run_render_cmd(
    input: RenderCmdInput,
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
    let paths = renderer
        .render_to_dir(
            &analysis,
            &input.out_dir,
            &RenderBatchRequest {
                modes: input.modes,
                format: input.format,
                lens: input.lens,
                theme: input.theme,
                folded: input.folded,
                show_edges: input.show_edges,
                png_scale: input.png_scale,
            },
        )
        .map_err(|e| e.to_string())?;

    println!(
        "已为 [{}] 生成 {} 份 2D 图件（输出目录: {}）：",
        analysis.repo_name,
        paths.len(),
        input.out_dir.display()
    );
    for p in paths {
        println!("  - {}", p.display());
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
                repo_name: "render_cmd_test".to_string(),
                root_path: path.display().to_string(),
                languages: vec!["rust".to_string()],
                crate_names: vec!["render_cmd_test".to_string()],
                nodes: vec![GraphNode {
                    id: "render_cmd_test::core".to_string(),
                    name: "core".to_string(),
                    qualified_name: "render_cmd_test::core".to_string(),
                    crate_name: "render_cmd_test".to_string(),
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
    fn run_render_cmd_writes_requested_diagrams() {
        let dir = TempDir::new().expect("tempdir");
        let out_dir = dir.path().join("diagrams");
        let analyzer = Arc::new(AnalyzeRepoUseCase::new(Arc::new(StubScanner)));
        let renderer = Arc::new(RenderDiagramsUseCase::new(Arc::new(StubRenderer)));

        run_render_cmd(
            RenderCmdInput {
                path: dir.path().to_path_buf(),
                lang: LanguageFilter::Auto,
                excludes: Vec::new(),
                out_dir: out_dir.clone(),
                modes: vec![ShapeMode::Tower, ShapeMode::City],
                format: ImageFormat::Both,
                lens: MetricLens::Volume,
                theme: ThemeId::SlateCyan,
                folded: true,
                show_edges: true,
                png_scale: 1,
            },
            analyzer,
            renderer,
        )
        .expect("run render cmd");

        assert!(out_dir.join("tower.svg").exists());
        assert!(out_dir.join("tower.png").exists());
        assert!(out_dir.join("city.svg").exists());
        assert!(out_dir.join("city.png").exists());
    }
}
