pub mod analyze_cmd;
pub mod compare_cmd;
pub mod options;
pub mod render_cmd;

use std::sync::Arc;

use crate::application::analyze_repo::AnalyzeRepoUseCase;
use crate::application::compare_repos::CompareReposUseCase;
use crate::application::render_diagrams::RenderDiagramsUseCase;

pub use self::options::{
    AnalyzeArgs, CliArgs, CliCommand, CliImageOutput, CliLang, CliLens, CliOutcome,
    CliRenderFormat, CliShapeSelection, CliTheme, CompareArgs, RenderArgs, ReportFormat,
};

pub fn dispatch_cli(
    args: CliArgs,
    analyzer: Arc<AnalyzeRepoUseCase>,
    comparer: Arc<CompareReposUseCase>,
    renderer: Arc<RenderDiagramsUseCase>,
) -> Result<CliOutcome, String> {
    match args.command {
        CliCommand::Analyze(cmd) => {
            analyze_cmd::run_analyze_cmd(cmd.into(), analyzer, renderer)?;
            Ok(CliOutcome::Ok)
        }
        CliCommand::Render(cmd) => {
            render_cmd::run_render_cmd(cmd.into(), analyzer, renderer)?;
            Ok(CliOutcome::Ok)
        }
        CliCommand::Compare(cmd) => compare_cmd::run_compare_cmd(cmd.into(), comparer, renderer),
    }
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::Path;

    use clap::Parser;
    use tempfile::TempDir;

    use super::*;
    use crate::application::ports::{
        AppError, DiagramRenderOptions, DiagramRendererPort, RepoScannerPort,
    };
    use crate::application::report_dto::StructuredReportDto;
    use crate::domain::analysis::RepoAnalysis;
    use crate::domain::repo_graph::{GraphNode, NodeKind, NodeMetrics, NodeRole, RawScannedRepo};

    struct StubScanner {
        test_lines: usize,
    }

    impl RepoScannerPort for StubScanner {
        fn scan_repo(&self, path: &Path) -> Result<RawScannedRepo, AppError> {
            Ok(RawScannedRepo {
                repo_name: "cli_stub".to_string(),
                root_path: path.display().to_string(),
                languages: vec!["rust".to_string()],
                crate_names: vec!["cli_stub".to_string()],
                nodes: vec![GraphNode {
                    id: "cli_stub::core".to_string(),
                    name: "core".to_string(),
                    qualified_name: "cli_stub::core".to_string(),
                    crate_name: "cli_stub".to_string(),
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
            Ok("<svg></svg>".to_string())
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
    fn dispatch_cli_routes_analyze_render_and_compare_commands() {
        let dir = TempDir::new().expect("tempdir");
        let analyze_out = dir.path().join("analyze_out");
        let render_out = dir.path().join("render_out");
        let compare_out = dir.path().join("compare_out");

        let analyzer = Arc::new(AnalyzeRepoUseCase::new(Arc::new(StubScanner {
            test_lines: 40,
        })));
        let comparer = Arc::new(CompareReposUseCase::new(analyzer.clone()));
        let renderer = Arc::new(RenderDiagramsUseCase::new(Arc::new(StubRenderer)));

        let analyze_args = CliArgs::try_parse_from([
            "code-shape",
            "analyze",
            dir.path().to_str().unwrap(),
            "--json",
            "--out-dir",
            analyze_out.to_str().unwrap(),
            "--mode",
            "tower",
            "--image-format",
            "svg",
        ])
        .expect("parse analyze");
        let outcome = dispatch_cli(
            analyze_args,
            analyzer.clone(),
            comparer.clone(),
            renderer.clone(),
        )
        .expect("dispatch analyze");
        assert_eq!(outcome, CliOutcome::Ok);
        assert!(analyze_out.join("report.json").exists());
        assert!(analyze_out.join("tower.svg").exists());

        let render_args = CliArgs::try_parse_from([
            "code-shape",
            "render",
            dir.path().to_str().unwrap(),
            "--out-dir",
            render_out.to_str().unwrap(),
            "--mode",
            "city",
            "--format",
            "svg",
        ])
        .expect("parse render");
        let outcome = dispatch_cli(
            render_args,
            analyzer.clone(),
            comparer.clone(),
            renderer.clone(),
        )
        .expect("dispatch render");
        assert_eq!(outcome, CliOutcome::Ok);
        assert!(render_out.join("city.svg").exists());

        let before_dto = StructuredReportDto::from(&analyzer.execute(dir.path()).expect("before"));
        let before_json = dir.path().join("before.json");
        fs::write(
            &before_json,
            serde_json::to_string(&before_dto).expect("serialize"),
        )
        .expect("write before");

        let degraded_analyzer = Arc::new(AnalyzeRepoUseCase::new(Arc::new(StubScanner {
            test_lines: 0,
        })));
        let degraded_comparer = Arc::new(CompareReposUseCase::new(degraded_analyzer.clone()));
        let compare_args = CliArgs::try_parse_from([
            "code-shape",
            "compare",
            before_json.to_str().unwrap(),
            dir.path().to_str().unwrap(),
            "--out-dir",
            compare_out.to_str().unwrap(),
            "--image-format",
            "none",
            "--fail-on-degraded",
        ])
        .expect("parse compare");
        let outcome = dispatch_cli(
            compare_args,
            degraded_analyzer,
            degraded_comparer,
            renderer,
        )
        .expect("dispatch compare");
        assert_eq!(outcome, CliOutcome::Degraded);
        assert!(compare_out.join("diff.json").exists());
    }
}
