use std::path::PathBuf;

use clap::{Args, Parser, Subcommand, ValueEnum};

use crate::application::ports::{ImageFormat, LanguageFilter, MetricLens, ThemeId};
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
    Analyze(AnalyzeArgs),
    /// 仅渲染并输出 Rust / C++ 仓库的 2D 矢量图（SVG）与位图（PNG）
    Render(RenderArgs),
    /// 对比基线与改动后的结构指标，判定代码是否发生劣化（improved | stable | degraded）
    Compare(CompareArgs),
}

#[derive(Args, Debug)]
pub struct AnalyzeArgs {
    #[arg(default_value = ".")]
    pub path: PathBuf,
    /// 目标扫描语言（auto=自动全语言混合扫描 | rust | cpp）
    #[arg(long, value_enum, default_value_t = CliLang::Auto)]
    pub lang: CliLang,
    /// 排除匹配的相对目录或文件（可重复传入，支持目录前缀/目录名/glob，如 --exclude src/include/rapidjson）
    #[arg(short = 'e', long = "exclude")]
    pub exclude: Vec<String>,
    /// 终端输出格式（text | json | markdown）
    #[arg(short, long, value_enum, default_value_t = ReportFormat::Text)]
    pub format: ReportFormat,
    /// 快捷参数：以 JSON 输出结构化报告（等价于 --format json）
    #[arg(long)]
    pub json: bool,
    /// 可选输出目录：写入 report.json、report.md 与 2D 结构图件
    #[arg(short, long)]
    pub out_dir: Option<PathBuf>,
    /// 配合 --out-dir 生成的 2D 形态（all | tower | city | polyhedron）
    #[arg(short, long, value_enum, default_value_t = CliShapeSelection::All)]
    pub mode: CliShapeSelection,
    /// 配合 --out-dir 生成的图像格式（both | svg | png | none）
    #[arg(long, value_enum, default_value_t = CliImageOutput::Both)]
    pub image_format: CliImageOutput,
    /// 2D 图染色透镜
    #[arg(long, value_enum, default_value_t = CliLens::Volume)]
    pub lens: CliLens,
    /// 2D 图主题色
    #[arg(long, value_enum, default_value_t = CliTheme::SlateCyan)]
    pub theme: CliTheme,
    /// 不折叠同目录薄接口
    #[arg(long)]
    pub no_fold: bool,
    /// 隐藏依赖连线
    #[arg(long)]
    pub no_edges: bool,
    /// PNG 缩放倍率（1=1600x1200, 2=3200x2400）
    #[arg(long, default_value_t = 1)]
    pub scale: u8,
}

#[derive(Args, Debug)]
pub struct RenderArgs {
    #[arg(default_value = ".")]
    pub path: PathBuf,
    /// 目标扫描语言（auto=自动全语言混合扫描 | rust | cpp）
    #[arg(long, value_enum, default_value_t = CliLang::Auto)]
    pub lang: CliLang,
    /// 排除匹配的相对目录或文件（可重复传入，支持目录前缀/目录名/glob）
    #[arg(short = 'e', long = "exclude")]
    pub exclude: Vec<String>,
    /// 输出目录
    #[arg(short, long, default_value = ".code-shape")]
    pub out_dir: PathBuf,
    /// 渲染形态（all | tower | city | polyhedron）
    #[arg(short, long, value_enum, default_value_t = CliShapeSelection::All)]
    pub mode: CliShapeSelection,
    /// 输出格式（both | svg | png）
    #[arg(short, long, value_enum, default_value_t = CliRenderFormat::Both)]
    pub format: CliRenderFormat,
    /// 染色透镜
    #[arg(long, value_enum, default_value_t = CliLens::Volume)]
    pub lens: CliLens,
    /// 主题色
    #[arg(long, value_enum, default_value_t = CliTheme::SlateCyan)]
    pub theme: CliTheme,
    /// 不折叠同目录薄接口
    #[arg(long)]
    pub no_fold: bool,
    /// 隐藏依赖连线
    #[arg(long)]
    pub no_edges: bool,
    /// PNG 缩放倍率（1=1600x1200, 2=3200x2400）
    #[arg(long, default_value_t = 1)]
    pub scale: u8,
}

#[derive(Args, Debug)]
pub struct CompareArgs {
    /// 基线路径：此前生成的 report.json 或基线仓库目录
    pub before: PathBuf,
    /// 改动后路径：目标 report.json 或当前仓库目录（默认当前目录）
    #[arg(default_value = ".")]
    pub after: PathBuf,
    /// 目标扫描语言（auto=自动全语言混合扫描 | rust | cpp）
    #[arg(long, value_enum, default_value_t = CliLang::Auto)]
    pub lang: CliLang,
    /// 排除匹配的相对目录或文件（可重复传入，支持目录前缀/目录名/glob）
    #[arg(short = 'e', long = "exclude")]
    pub exclude: Vec<String>,
    /// 终端输出格式（text | json | markdown）
    #[arg(short, long, value_enum, default_value_t = ReportFormat::Text)]
    pub format: ReportFormat,
    /// 快捷参数：以 JSON 输出对比结论
    #[arg(long)]
    pub json: bool,
    /// 可选输出目录：写入 diff.json、diff.md，并在 after 为仓库目录时同步输出最新 report.json 与 2D 图
    #[arg(short, long)]
    pub out_dir: Option<PathBuf>,
    /// 配合 --out-dir 生成的图像格式（png | svg | both | none）
    #[arg(long, value_enum, default_value_t = CliImageOutput::Png)]
    pub image_format: CliImageOutput,
    /// 判定为 degraded 时以非零退出码（2）返回，供 AI / CI 门禁使用
    #[arg(long)]
    pub fail_on_degraded: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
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

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum ReportFormat {
    Text,
    Json,
    Markdown,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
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

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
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

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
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

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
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

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_analyze_render_and_compare_cli_flags() {
        let parsed = CliArgs::try_parse_from([
            "code-shape",
            "analyze",
            "repo",
            "--lang",
            "cpp",
            "-e",
            "third_party",
            "--json",
            "--mode",
            "city",
            "--image-format",
            "none",
            "--lens",
            "test",
            "--theme",
            "blueprint-indigo",
            "--no-fold",
            "--no-edges",
            "--scale",
            "2",
        ])
        .expect("parse analyze");

        match parsed.command {
            CliCommand::Analyze(args) => {
                assert_eq!(args.path, PathBuf::from("repo"));
                assert_eq!(LanguageFilter::from(args.lang), LanguageFilter::Cpp);
                assert_eq!(args.exclude, vec!["third_party"]);
                assert!(args.json);
                assert_eq!(args.mode.to_modes(), vec![ShapeMode::City]);
                assert_eq!(args.image_format.to_image_format(), None);
                assert_eq!(MetricLens::from(args.lens), MetricLens::Test);
                assert_eq!(ThemeId::from(args.theme), ThemeId::BlueprintIndigo);
                assert!(args.no_fold);
                assert!(args.no_edges);
                assert_eq!(args.scale, 2);
            }
            _ => panic!("expected analyze subcommand"),
        }

        let render = CliArgs::try_parse_from([
            "code-shape",
            "render",
            ".",
            "--format",
            "svg",
            "--mode",
            "polyhedron",
        ])
        .expect("parse render");
        match render.command {
            CliCommand::Render(args) => {
                assert_eq!(ImageFormat::from(args.format), ImageFormat::Svg);
                assert_eq!(args.mode.to_modes(), vec![ShapeMode::Polyhedron]);
            }
            _ => panic!("expected render subcommand"),
        }

        let compare = CliArgs::try_parse_from([
            "code-shape",
            "compare",
            "before.json",
            "after_dir",
            "--fail-on-degraded",
            "--format",
            "markdown",
        ])
        .expect("parse compare");
        match compare.command {
            CliCommand::Compare(args) => {
                assert_eq!(args.before, PathBuf::from("before.json"));
                assert_eq!(args.after, PathBuf::from("after_dir"));
                assert!(args.fail_on_degraded);
                assert_eq!(args.format, ReportFormat::Markdown);
            }
            _ => panic!("expected compare subcommand"),
        }
    }

    #[test]
    fn converts_all_cli_enum_variants() {
        assert_eq!(LanguageFilter::from(CliLang::Auto), LanguageFilter::Auto);
        assert_eq!(LanguageFilter::from(CliLang::Rust), LanguageFilter::Rust);
        assert_eq!(CliShapeSelection::All.to_modes().len(), 3);
        assert_eq!(CliShapeSelection::Tower.to_modes(), vec![ShapeMode::Tower]);
        assert_eq!(ImageFormat::from(CliRenderFormat::Png), ImageFormat::Png);
        assert_eq!(ImageFormat::from(CliRenderFormat::Both), ImageFormat::Both);
        assert_eq!(CliImageOutput::Svg.to_image_format(), Some(ImageFormat::Svg));
        assert_eq!(CliImageOutput::Png.to_image_format(), Some(ImageFormat::Png));
        assert_eq!(
            CliImageOutput::Both.to_image_format(),
            Some(ImageFormat::Both)
        );
        assert_eq!(MetricLens::from(CliLens::Volume), MetricLens::Volume);
        assert_eq!(MetricLens::from(CliLens::Coupling), MetricLens::Coupling);
        assert_eq!(
            MetricLens::from(CliLens::Complexity),
            MetricLens::Complexity
        );
        assert_eq!(ThemeId::from(CliTheme::SlateCyan), ThemeId::SlateCyan);
        assert_eq!(ThemeId::from(CliTheme::CarbonRust), ThemeId::CarbonRust);
    }
}
