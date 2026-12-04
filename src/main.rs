use std::process::ExitCode;
use std::sync::Arc;

use clap::Parser;

use code_shape::application::analyze_repo::AnalyzeRepoUseCase;
use code_shape::application::compare_repos::CompareReposUseCase;
use code_shape::application::render_diagrams::RenderDiagramsUseCase;
use code_shape::infrastructure::multi_lang_scanner::MultiLangRepoScanner;
use code_shape::infrastructure::svg_renderer::ResvgDiagramRenderer;
use code_shape::view::cli::{dispatch_cli, CliArgs, CliOutcome};

fn main() -> ExitCode {
    let args = CliArgs::parse();

    let scanner = Arc::new(MultiLangRepoScanner::new());
    let analyzer = Arc::new(AnalyzeRepoUseCase::new(scanner));
    let comparer = Arc::new(CompareReposUseCase::new(analyzer.clone()));
    let renderer_adapter = Arc::new(ResvgDiagramRenderer::new());
    let renderer = Arc::new(RenderDiagramsUseCase::new(renderer_adapter));

    match dispatch_cli(args, analyzer, comparer, renderer) {
        Ok(CliOutcome::Ok) => ExitCode::SUCCESS,
        Ok(CliOutcome::Degraded) => ExitCode::from(2),
        Err(err) => {
            eprintln!("错误: {err}");
            ExitCode::FAILURE
        }
    }
}
