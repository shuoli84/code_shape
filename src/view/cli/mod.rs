pub mod analyze_cmd;
pub mod compare_cmd;
pub mod render_cmd;

use std::path::PathBuf;
use std::sync::Arc;

use clap::{Parser, Subcommand, ValueEnum};

use crate::application::analyze_repo::AnalyzeRepoUseCase;
use crate::application::compare_repos::CompareReposUseCase;
use crate::application::ports::{ImageFormat, LanguageFilter, MetricLens, ThemeId};
use crate::application::render_diagrams::RenderDiagramsUseCase;
use crate::domain::repo_graph::ShapeMode;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CliOutcome {
    Ok,
    Degraded,
}

#[derive(Parser, Debug)]
#[command(
    name = "code-shape",
    version,
    about = "面向 AI 与工程团队的 Rust / C++ 仓库 2D 结构均衡分析与改动劣化检测 CLI"
)]
pub struct CliArgs {
    #[command(subcommand)]
    pub command: CliCommand,
}

#[derive(Subcommand, Debug)]
pub enum CliCommand {
    /// 分析 Rust / C++ 仓库结构均衡性，输出结构化报告（并可选一并输出 2D SVG/PNG 图件）
    Analyze {
        #[arg(default_value = ".")]
        path: PathBuf,
        /// 目标扫描语言（auto=自动全语言混合扫描 | rust | cpp）
        #[arg(long, value_enum, default_value_t = CliLang::Auto)]
        lang: CliLang,
        /// 排除匹配的相对目录或文件（可重复传入，支持目录前缀/目录名/glob，如 --exclude src/include/rapidjson）
        #[arg(short = 'e', long = "exclude")]
        exclude: Vec<String>,
        /// 终端输出格式（text | json | markdown）
        #[arg(short, long, value_enum, default_value_t = ReportFormat::Text)]
        format: ReportFormat,
        /// 快捷参数：以 JSON 输出结构化报告（等价于 --format json）
        #[arg(long)]
        json: bool,
        /// 可选输出目录：写入 report.json、report.md 与 2D 结构图件
        #[arg(short, long)]
        out_dir: Option<PathBuf>,
        /// 配合 --out-dir 生成的 2D 形态（all | tower | city | polyhedron）
        #[arg(short, long, value_enum, default_value_t = CliShapeSelection::All)]
        mode: CliShapeSelection,
        /// 配合 --out-dir 生成的图像格式（both | svg | png | none）
        #[arg(long, value_enum, default_value_t = CliImageOutput::Both)]
        image_format: CliImageOutput,
        /// 2D 图染色透镜
        #[arg(long, value_enum, default_value_t = CliLens::Volume)]
        lens: CliLens,
        /// 2D 图主题色
        #[arg(long, value_enum, default_value_t = CliTheme::SlateCyan)]
        theme: CliTheme,
        /// 不折叠同目录薄接口
        #[arg(long)]
        no_fold: bool,
        /// 隐藏依赖连线
        #[arg(long)]
        no_edges: bool,
        /// PNG 缩放倍率（1=1600x1200, 2=3200x2400）
        #[arg(long, default_value_t = 1)]
        scale: u8,
    },
    /// 仅渲染并输出 Rust / C++ 仓库的 2D 矢量图（SVG）与位图（PNG）
    Render {
        #[arg(default_value = ".")]
        path: PathBuf,
        /// 目标扫描语言（auto=自动全语言混合扫描 | rust | cpp）
        #[arg(long, value_enum, default_value_t = CliLang::Auto)]
        lang: CliLang,
        /// 排除匹配的相对目录或文件（可重复传入，支持目录前缀/目录名/glob）
        #[arg(short = 'e', long = "exclude")]
        exclude: Vec<String>,
        /// 输出目录
        #[arg(short, long, default_value = ".code-shape")]
        out_dir: PathBuf,
        /// 渲染形态（all | tower | city | polyhedron）
        #[arg(short, long, value_enum, default_value_t = CliShapeSelection::All)]
        mode: CliShapeSelection,
        /// 输出格式（both | svg | png）
        #[arg(short, long, value_enum, default_value_t = CliRenderFormat::Both)]
        format: CliRenderFormat,
        /// 染色透镜
        #[arg(long, value_enum, default_value_t = CliLens::Volume)]
        lens: CliLens,
        /// 主题色
        #[arg(long, value_enum, default_value_t = CliTheme::SlateCyan)]
        theme: CliTheme,
        /// 不折叠同目录薄接口
        #[arg(long)]
        no_fold: bool,
        /// 隐藏依赖连线
        #[arg(long)]
        no_edges: bool,
        /// PNG 缩放倍率（1=1600x1200, 2=3200x2400）
        #[arg(long, default_value_t = 1)]
        scale: u8,
    },
    /// 对比基线与改动后的结构指标，判定代码是否发生劣化（improved | stable | degraded）
    Compare {
        /// 基线路径：此前生成的 report.json 或基线仓库目录
        before: PathBuf,
        /// 改动后路径：目标 report.json 或当前仓库目录（默认当前目录）
        #[arg(default_value = ".")]
        after: PathBuf,
        /// 目标扫描语言（auto=自动全语言混合扫描 | rust | cpp）
        #[arg(long, value_enum, default_value_t = CliLang::Auto)]
        lang: CliLang,
        /// 排除匹配的相对目录或文件（可重复传入，支持目录前缀/目录名/glob）
        #[arg(short = 'e', long = "exclude")]
        exclude: Vec<String>,
        /// 终端输出格式（text | json | markdown）
        #[arg(short, long, value_enum, default_value_t = ReportFormat::Text)]
        format: ReportFormat,
        /// 快捷参数：以 JSON 输出对比结论
        #[arg(long)]
        json: bool,
        /// 可选输出目录：写入 diff.json、diff.md，并在 after 为仓库目录时同步输出最新 report.json 与 2D 图
        #[arg(short, long)]
        out_dir: Option<PathBuf>,
        /// 配合 --out-dir 生成的图像格式（png | svg | both | none）
        #[arg(long, value_enum, default_value_t = CliImageOutput::Png)]
        image_format: CliImageOutput,
        /// 判定为 degraded 时以非零退出码（2）返回，供 AI / CI 门禁使用
        #[arg(long)]
        fail_on_degraded: bool,
    },
}

#[derive(Debug, Clone, Copy, ValueEnum)]
pub enum CliLang {
    Auto,
    Rust,
    Cpp,
}

impl From<CliLang> for LanguageFilter {
    fn from(v: CliLang) -> Self {
        match v {
            CliLang::Auto => LanguageFilter::Auto,
            CliLang::Rust => LanguageFilter::Rust,
            CliLang::Cpp => LanguageFilter::Cpp,
        }
    }
}

#[derive(Debug, Clone, Copy, ValueEnum)]
pub enum ReportFormat {
    Text,
    Json,
    Markdown,
}

#[derive(Debug, Clone, Copy, ValueEnum)]
pub enum CliShapeSelection {
    All,
    Tower,
    City,
    Polyhedron,
}

impl CliShapeSelection {
    pub fn to_modes(self) -> Vec<ShapeMode> {
        match self {
            Self::All => vec![ShapeMode::Tower, ShapeMode::City, ShapeMode::Polyhedron],
            Self::Tower => vec![ShapeMode::Tower],
            Self::City => vec![ShapeMode::City],
            Self::Polyhedron => vec![ShapeMode::Polyhedron],
        }
    }
}

#[derive(Debug, Clone, Copy, ValueEnum)]
pub enum CliRenderFormat {
    Svg,
    Png,
    Both,
}

impl From<CliRenderFormat> for ImageFormat {
    fn from(value: CliRenderFormat) -> Self {
        match value {
            CliRenderFormat::Svg => ImageFormat::Svg,
            CliRenderFormat::Png => ImageFormat::Png,
            CliRenderFormat::Both => ImageFormat::Both,
        }
    }
}

#[derive(Debug, Clone, Copy, ValueEnum)]
pub enum CliImageOutput {
    Svg,
    Png,
    Both,
    None,
}

impl CliImageOutput {
    pub fn to_image_format(self) -> Option<ImageFormat> {
        match self {
            Self::Svg => Some(ImageFormat::Svg),
            Self::Png => Some(ImageFormat::Png),
            Self::Both => Some(ImageFormat::Both),
            Self::None => None,
        }
    }
}

#[derive(Debug, Clone, Copy, ValueEnum)]
pub enum CliLens {
    Volume,
    Coupling,
    Complexity,
    Test,
}

impl From<CliLens> for MetricLens {
    fn from(v: CliLens) -> Self {
        match v {
            CliLens::Volume => MetricLens::Volume,
            CliLens::Coupling => MetricLens::Coupling,
            CliLens::Complexity => MetricLens::Complexity,
            CliLens::Test => MetricLens::Test,
        }
    }
}

#[derive(Debug, Clone, Copy, ValueEnum)]
pub enum CliTheme {
    SlateCyan,
    BlueprintIndigo,
    CarbonRust,
}

impl From<CliTheme> for ThemeId {
    fn from(v: CliTheme) -> Self {
        match v {
            CliTheme::SlateCyan => ThemeId::SlateCyan,
            CliTheme::BlueprintIndigo => ThemeId::BlueprintIndigo,
            CliTheme::CarbonRust => ThemeId::CarbonRust,
        }
    }
}

pub fn dispatch_cli(
    args: CliArgs,
    analyzer: Arc<AnalyzeRepoUseCase>,
    comparer: Arc<CompareReposUseCase>,
    renderer: Arc<RenderDiagramsUseCase>,
) -> Result<CliOutcome, String> {
    match args.command {
        CliCommand::Analyze {
            path,
            lang,
            exclude,
            format,
            json,
            out_dir,
            mode,
            image_format,
            lens,
            theme,
            no_fold,
            no_edges,
            scale,
        } => {
            let effective_fmt = if json { ReportFormat::Json } else { format };
            analyze_cmd::run_analyze_cmd(
                analyze_cmd::AnalyzeCmdInput {
                    path,
                    lang: LanguageFilter::from(lang),
                    excludes: exclude,
                    format: effective_fmt,
                    out_dir,
                    modes: mode.to_modes(),
                    image_format: image_format.to_image_format(),
                    lens: MetricLens::from(lens),
                    theme: ThemeId::from(theme),
                    folded: !no_fold,
                    show_edges: !no_edges,
                    png_scale: scale,
                },
                analyzer,
                renderer,
            )?;
            Ok(CliOutcome::Ok)
        }
        CliCommand::Render {
            path,
            lang,
            exclude,
            out_dir,
            mode,
            format,
            lens,
            theme,
            no_fold,
            no_edges,
            scale,
        } => {
            render_cmd::run_render_cmd(
                render_cmd::RenderCmdInput {
                    path,
                    lang: LanguageFilter::from(lang),
                    excludes: exclude,
                    out_dir,
                    modes: mode.to_modes(),
                    format: ImageFormat::from(format),
                    lens: MetricLens::from(lens),
                    theme: ThemeId::from(theme),
                    folded: !no_fold,
                    show_edges: !no_edges,
                    png_scale: scale,
                },
                analyzer,
                renderer,
            )?;
            Ok(CliOutcome::Ok)
        }
        CliCommand::Compare {
            before,
            after,
            lang,
            exclude,
            format,
            json,
            out_dir,
            image_format,
            fail_on_degraded,
        } => {
            let effective_fmt = if json { ReportFormat::Json } else { format };
            compare_cmd::run_compare_cmd(
                compare_cmd::CompareCmdInput {
                    before,
                    after,
                    lang: LanguageFilter::from(lang),
                    excludes: exclude,
                    format: effective_fmt,
                    out_dir,
                    image_format: image_format.to_image_format(),
                    fail_on_degraded,
                },
                comparer,
                renderer,
            )
        }
    }
}
