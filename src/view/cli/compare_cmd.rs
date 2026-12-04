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
use crate::view::cli::{CliOutcome, ReportFormat};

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
