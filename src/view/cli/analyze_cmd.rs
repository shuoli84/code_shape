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
use crate::view::cli::ReportFormat;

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
