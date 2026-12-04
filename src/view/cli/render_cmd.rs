use std::path::PathBuf;
use std::sync::Arc;

use crate::application::analyze_repo::AnalyzeRepoUseCase;
use crate::application::ports::{ImageFormat, LanguageFilter, MetricLens, ScanOptions, ThemeId};
use crate::application::render_diagrams::{RenderBatchRequest, RenderDiagramsUseCase};
use crate::domain::repo_graph::ShapeMode;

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
