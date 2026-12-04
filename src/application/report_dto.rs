use std::collections::HashMap;

use serde::{Deserialize, Serialize};

use crate::domain::analysis::RepoAnalysis;
use crate::domain::balance::{ImbalanceKind, Severity};
use crate::domain::diff::{
    AnalysisSnapshot, DiffReport, NodeChange, ScoreDelta, SnapshotFinding, SnapshotNode,
};
use crate::domain::repo_graph::NodeRole;

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct GeneratedArtifactsDto {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub report_json: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub report_md: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub diagrams: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SummaryMetricsDto {
    pub total_code_lines: usize,
    pub total_test_lines: usize,
    pub prod_file_count: usize,
    pub folded_node_count: usize,
    pub group_count: usize,
    pub core_node_count: usize,
    pub thin_endpoint_count: usize,
    pub folded_cluster_count: usize,
    pub fat_endpoint_count: usize,
    pub max_depth_layer: usize,
    pub cycle_count: usize,
    pub mutual_group_pair_count: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ScoreSummaryDto {
    pub overall: f64,
    pub volume: f64,
    pub coupling: f64,
    pub complexity: f64,
    pub test: f64,
    pub volume_gini: f64,
    pub group_volume_gini: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ShapeMetricsDto {
    pub tower_eccentricity: f64,
    pub tower_group_chords: usize,
    pub city_districts: usize,
    pub polyhedron_isotropy: f64,
    pub polyhedron_group_hulls: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FindingDto {
    pub kind: String,
    pub severity: String,
    pub target_node_id: Option<String>,
    pub file_path: Option<String>,
    pub title: String,
    pub detail: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MutualGroupPairDto {
    pub group_a: String,
    pub group_b: String,
    pub a_to_b: usize,
    pub b_to_a: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GroupReportDto {
    pub name: String,
    pub node_count: usize,
    pub code_lines: usize,
    pub test_lines: usize,
    pub pub_items: usize,
    pub unsafe_count: usize,
    pub cycle_nodes: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NodeReportDto {
    pub id: String,
    pub name: String,
    pub group_name: String,
    pub relative_path: String,
    pub role: String,
    pub code_lines: usize,
    pub test_lines: usize,
    pub test_ratio: f64,
    pub pub_items: usize,
    pub fn_count: usize,
    pub max_fn_lines: usize,
    #[serde(default)]
    pub max_fn_complexity: usize,
    pub complexity_score: usize,
    pub unsafe_count: usize,
    pub fan_in: usize,
    pub fan_out: usize,
    pub instability: f64,
    pub depth_layer: usize,
    pub in_cycle: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StructuredReportDto {
    pub schema_version: String,
    pub repo_name: String,
    pub root_path: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub languages: Vec<String>,
    pub crate_names: Vec<String>,
    pub summary: SummaryMetricsDto,
    pub scores: ScoreSummaryDto,
    pub shape_metrics: ShapeMetricsDto,
    pub findings: Vec<FindingDto>,
    pub cycles: Vec<Vec<String>>,
    pub mutual_group_pairs: Vec<MutualGroupPairDto>,
    pub groups: Vec<GroupReportDto>,
    pub nodes: Vec<NodeReportDto>,
    #[serde(default)]
    pub artifacts: GeneratedArtifactsDto,
}

impl From<&RepoAnalysis> for StructuredReportDto {
    fn from(a: &RepoAnalysis) -> Self {
        let b = &a.balance;
        let path_map: HashMap<&str, &str> = a
            .raw
            .nodes
            .iter()
            .map(|n| (n.id.as_str(), n.relative_path.as_str()))
            .collect();

        let findings = b
            .findings
            .iter()
            .map(|f| FindingDto {
                kind: format_finding_kind(f.kind).to_string(),
                severity: format_severity(f.severity).to_string(),
                target_node_id: f.target_node_id.clone(),
                file_path: f
                    .target_node_id
                    .as_deref()
                    .and_then(|id| path_map.get(id).copied())
                    .map(str::to_string),
                title: f.title.clone(),
                detail: f.detail.clone(),
            })
            .collect();

        let mutual_group_pairs = a
            .raw
            .topology
            .mutual_group_pairs
            .iter()
            .map(|p| MutualGroupPairDto {
                group_a: p.group_a.clone(),
                group_b: p.group_b.clone(),
                a_to_b: p.a_to_b,
                b_to_a: p.b_to_a,
            })
            .collect();

        let groups = a
            .raw
            .groups
            .iter()
            .map(|g| GroupReportDto {
                name: g.name.clone(),
                node_count: g.node_count,
                code_lines: g.code_lines,
                test_lines: g.test_lines,
                pub_items: g.pub_items,
                unsafe_count: g.unsafe_count,
                cycle_nodes: g.cycle_nodes,
            })
            .collect();

        let nodes = a
            .raw
            .nodes
            .iter()
            .map(|n| NodeReportDto {
                id: n.id.clone(),
                name: n.name.clone(),
                group_name: n.group_name.clone(),
                relative_path: n.relative_path.clone(),
                role: format_role(n.role).to_string(),
                code_lines: n.metrics.code_lines,
                test_lines: n.metrics.test_lines,
                test_ratio: round3(n.metrics.test_ratio()),
                pub_items: n.metrics.pub_items,
                fn_count: n.metrics.fn_count,
                max_fn_lines: n.metrics.max_fn_lines,
                max_fn_complexity: n.metrics.max_fn_complexity,
                complexity_score: n.metrics.complexity_score,
                unsafe_count: n.metrics.unsafe_count,
                fan_in: n.metrics.fan_in,
                fan_out: n.metrics.fan_out,
                instability: round3(n.metrics.instability),
                depth_layer: n.metrics.depth_layer,
                in_cycle: n.metrics.in_cycle,
            })
            .collect();

        Self {
            schema_version: "2.0".to_string(),
            repo_name: a.repo_name.clone(),
            root_path: a.root_path.clone(),
            languages: a.languages.clone(),
            crate_names: a.crate_names.clone(),
            summary: SummaryMetricsDto {
                total_code_lines: b.total_code_lines,
                total_test_lines: b.total_test_lines,
                prod_file_count: a.raw.nodes.len(),
                folded_node_count: a.folded.nodes.len(),
                group_count: a.folded.groups.len(),
                core_node_count: b.core_node_count,
                thin_endpoint_count: b.thin_endpoint_count,
                folded_cluster_count: b.folded_cluster_count,
                fat_endpoint_count: b.fat_endpoint_count,
                max_depth_layer: a.folded.topology.max_depth_layer,
                cycle_count: a.raw.topology.cycles.len(),
                mutual_group_pair_count: a.raw.topology.mutual_group_pairs.len(),
            },
            scores: ScoreSummaryDto {
                overall: round1(b.overall_score),
                volume: round1(b.volume_score),
                coupling: round1(b.coupling_score),
                complexity: round1(b.complexity_score),
                test: round1(b.test_score),
                volume_gini: round3(b.volume_gini),
                group_volume_gini: round3(b.group_volume_gini),
            },
            shape_metrics: ShapeMetricsDto {
                tower_eccentricity: round3(a.folded.planar.eccentricity),
                tower_group_chords: a.folded.planar.group_chords.len(),
                city_districts: a.folded.city.districts.len(),
                polyhedron_isotropy: round3(a.folded.planar_polyhedron.isotropy),
                polyhedron_group_hulls: a.folded.planar_polyhedron.group_hulls.len(),
            },
            findings,
            cycles: a.raw.topology.cycles.clone(),
            mutual_group_pairs,
            groups,
            nodes,
            artifacts: GeneratedArtifactsDto::default(),
        }
    }
}

impl From<&StructuredReportDto> for AnalysisSnapshot {
    fn from(dto: &StructuredReportDto) -> Self {
        Self {
            repo_name: dto.repo_name.clone(),
            overall_score: dto.scores.overall,
            volume_score: dto.scores.volume,
            coupling_score: dto.scores.coupling,
            complexity_score: dto.scores.complexity,
            test_score: dto.scores.test,
            volume_gini: dto.scores.volume_gini,
            group_volume_gini: dto.scores.group_volume_gini,
            tower_eccentricity: dto.shape_metrics.tower_eccentricity,
            polyhedron_isotropy: dto.shape_metrics.polyhedron_isotropy,
            total_code_lines: dto.summary.total_code_lines,
            total_test_lines: dto.summary.total_test_lines,
            prod_file_count: dto.summary.prod_file_count,
            folded_node_count: dto.summary.folded_node_count,
            core_node_count: dto.summary.core_node_count,
            thin_endpoint_count: dto.summary.thin_endpoint_count,
            fat_endpoint_count: dto.summary.fat_endpoint_count,
            cycle_count: dto.summary.cycle_count,
            mutual_group_pair_count: dto.summary.mutual_group_pair_count,
            findings: dto
                .findings
                .iter()
                .map(|f| SnapshotFinding {
                    kind: f.kind.clone(),
                    severity: f.severity.clone(),
                    target_node_id: f.target_node_id.clone(),
                    file_path: f.file_path.clone(),
                    title: f.title.clone(),
                    detail: f.detail.clone(),
                })
                .collect(),
            nodes: dto
                .nodes
                .iter()
                .map(|n| SnapshotNode {
                    id: n.id.clone(),
                    name: n.name.clone(),
                    group_name: n.group_name.clone(),
                    relative_path: n.relative_path.clone(),
                    role: n.role.clone(),
                    code_lines: n.code_lines,
                    test_lines: n.test_lines,
                    test_ratio: n.test_ratio,
                    max_fn_lines: n.max_fn_lines,
                    max_fn_complexity: n.max_fn_complexity,
                    complexity_score: n.complexity_score,
                    unsafe_count: n.unsafe_count,
                    fan_in: n.fan_in,
                    fan_out: n.fan_out,
                    in_cycle: n.in_cycle,
                })
                .collect(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ScoreDeltaDto {
    pub overall: f64,
    pub volume: f64,
    pub coupling: f64,
    pub complexity: f64,
    pub test: f64,
    pub volume_gini: f64,
    pub tower_eccentricity: f64,
    pub polyhedron_isotropy: f64,
    pub code_lines: isize,
    pub test_lines: isize,
    pub prod_files: isize,
    pub fat_endpoints: isize,
    pub cycles: isize,
    pub mutual_group_pairs: isize,
}

impl From<&ScoreDelta> for ScoreDeltaDto {
    fn from(d: &ScoreDelta) -> Self {
        Self {
            overall: round1(d.overall),
            volume: round1(d.volume),
            coupling: round1(d.coupling),
            complexity: round1(d.complexity),
            test: round1(d.test),
            volume_gini: round3(d.volume_gini),
            tower_eccentricity: round3(d.tower_eccentricity),
            polyhedron_isotropy: round3(d.polyhedron_isotropy),
            code_lines: d.code_lines,
            test_lines: d.test_lines,
            prod_files: d.prod_files,
            fat_endpoints: d.fat_endpoints,
            cycles: d.cycles,
            mutual_group_pairs: d.mutual_group_pairs,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NodeChangeDto {
    pub node_id: String,
    pub relative_path: String,
    pub is_new_file: bool,
    pub reasons: Vec<String>,
    pub before_code_lines: usize,
    pub after_code_lines: usize,
    pub before_max_fn_lines: usize,
    pub after_max_fn_lines: usize,
    #[serde(default)]
    pub before_max_fn_complexity: usize,
    #[serde(default)]
    pub after_max_fn_complexity: usize,
    pub before_complexity: usize,
    pub after_complexity: usize,
    pub before_test_ratio: f64,
    pub after_test_ratio: f64,
}

impl From<&NodeChange> for NodeChangeDto {
    fn from(c: &NodeChange) -> Self {
        Self {
            node_id: c.node_id.clone(),
            relative_path: c.relative_path.clone(),
            is_new_file: c.is_new_file,
            reasons: c.reasons.clone(),
            before_code_lines: c.before_code_lines,
            after_code_lines: c.after_code_lines,
            before_max_fn_lines: c.before_max_fn_lines,
            after_max_fn_lines: c.after_max_fn_lines,
            before_max_fn_complexity: c.before_max_fn_complexity,
            after_max_fn_complexity: c.after_max_fn_complexity,
            before_complexity: c.before_complexity,
            after_complexity: c.after_complexity,
            before_test_ratio: round3(c.before_test_ratio),
            after_test_ratio: round3(c.after_test_ratio),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DiffReportDto {
    pub schema_version: String,
    pub verdict: String,
    pub degraded: bool,
    pub verdict_reasons: Vec<String>,
    pub before_repo: String,
    pub after_repo: String,
    pub before_overall: f64,
    pub after_overall: f64,
    pub deltas: ScoreDeltaDto,
    pub added_findings: Vec<FindingDto>,
    pub resolved_findings: Vec<FindingDto>,
    pub persisting_findings_count: usize,
    pub node_regressions: Vec<NodeChangeDto>,
    pub node_improvements: Vec<NodeChangeDto>,
    #[serde(default)]
    pub artifacts: GeneratedArtifactsDto,
}

impl From<&DiffReport> for DiffReportDto {
    fn from(r: &DiffReport) -> Self {
        let map_finding = |f: &SnapshotFinding| FindingDto {
            kind: f.kind.clone(),
            severity: f.severity.clone(),
            target_node_id: f.target_node_id.clone(),
            file_path: f.file_path.clone(),
            title: f.title.clone(),
            detail: f.detail.clone(),
        };
        Self {
            schema_version: "2.0".to_string(),
            verdict: r.verdict.as_str().to_string(),
            degraded: r.verdict == crate::domain::diff::DiffVerdict::Degraded,
            verdict_reasons: r.verdict_reasons.clone(),
            before_repo: r.before_repo.clone(),
            after_repo: r.after_repo.clone(),
            before_overall: round1(r.before_overall),
            after_overall: round1(r.after_overall),
            deltas: ScoreDeltaDto::from(&r.deltas),
            added_findings: r.added_findings.iter().map(map_finding).collect(),
            resolved_findings: r.resolved_findings.iter().map(map_finding).collect(),
            persisting_findings_count: r.persisting_findings_count,
            node_regressions: r.node_regressions.iter().map(NodeChangeDto::from).collect(),
            node_improvements: r.node_improvements.iter().map(NodeChangeDto::from).collect(),
            artifacts: GeneratedArtifactsDto::default(),
        }
    }
}

pub fn format_report_text(r: &StructuredReportDto) -> String {
    let mut out = String::new();
    out.push_str("=== code_shape 仓库结构均衡报告 ===\n");
    out.push_str(&format!("仓库名称 : {} ({})\n", r.repo_name, r.root_path));
    if !r.languages.is_empty() {
        out.push_str(&format!("语言类型 : {}\n", r.languages.join(", ")));
    }
    out.push_str(&format!(
        "代码规模 : {} 生产行 / {} 测试行 / {} 文件 (折叠后 {} 节点) / {} 分组\n",
        r.summary.total_code_lines,
        r.summary.total_test_lines,
        r.summary.prod_file_count,
        r.summary.folded_node_count,
        r.summary.group_count
    ));
    out.push_str(&format!(
        "角色分布 : 核心骨架 {} / 健康薄接口 {} (折叠为 {} 簇) / 异常胖接口 {}\n",
        r.summary.core_node_count,
        r.summary.thin_endpoint_count,
        r.summary.folded_cluster_count,
        r.summary.fat_endpoint_count
    ));
    out.push_str(&format!(
        "拓扑特征 : 最大深度 Layer {} / 循环依赖环 {} 组 / 跨域双向耦合 {} 对\n",
        r.summary.max_depth_layer, r.summary.cycle_count, r.summary.mutual_group_pair_count
    ));
    out.push_str("--- 四维均衡评分 (0 - 100) ---\n");
    out.push_str(&format!("综合均衡得分 : {:.1}\n", r.scores.overall));
    out.push_str(&format!(
        "  1. 体量均衡 : {:.1} (核心 Gini = {:.3}, 分组 Gini = {:.3})\n",
        r.scores.volume, r.scores.volume_gini, r.scores.group_volume_gini
    ));
    out.push_str(&format!("  2. 耦合均衡 : {:.1}\n", r.scores.coupling));
    out.push_str(&format!("  3. 复杂均衡 : {:.1}\n", r.scores.complexity));
    let (test_pct, tested_files) = summarize_report_test_coverage(r);
    out.push_str(&format!(
        "  4. 测试均衡 : {:.1} (测试占比 {:.1}%，已关联测试文件 {}/{})\n",
        r.scores.test, test_pct, tested_files, r.summary.prod_file_count
    ));
    out.push_str(&format!(
        "2D 形态指标  : 核心重心偏心率 {:.1}% ({} 组弦) | 街区 {} 个 | 晶格饱满度 {:.0}% ({} 组凸包)\n",
        r.shape_metrics.tower_eccentricity * 100.0,
        r.shape_metrics.tower_group_chords,
        r.shape_metrics.city_districts,
        r.shape_metrics.polyhedron_isotropy * 100.0,
        r.shape_metrics.polyhedron_group_hulls
    ));

    if r.findings.is_empty() {
        out.push_str("诊断结论 : 未发现显著结构失衡热点，整体形态稳固均衡。\n");
    } else {
        out.push_str(&format!("--- 结构失衡诊断发现 ({}) ---\n", r.findings.len()));
        for f in &r.findings {
            let loc = f
                .file_path
                .as_deref()
                .map(|p| format!(" ({p})"))
                .unwrap_or_default();
            out.push_str(&format!(
                "  [{}] {}{} — {}\n",
                f.severity.to_uppercase(),
                f.title,
                loc,
                f.detail
            ));
        }
    }

    if !r.artifacts.diagrams.is_empty() {
        out.push_str("--- 已生成 2D 图形与报告 ---\n");
        if let Some(p) = &r.artifacts.report_json {
            out.push_str(&format!("  JSON : {p}\n"));
        }
        if let Some(p) = &r.artifacts.report_md {
            out.push_str(&format!("  MD   : {p}\n"));
        }
        for d in &r.artifacts.diagrams {
            out.push_str(&format!("  图件 : {d}\n"));
        }
    }
    out
}

pub fn format_report_markdown(r: &StructuredReportDto) -> String {
    let mut md = String::new();
    md.push_str(&format!("# `{}` 结构均衡分析报告\n\n", r.repo_name));
    if !r.languages.is_empty() {
        md.push_str(&format!("- **语言**: `{}`\n", r.languages.join("`, `")));
    }
    md.push_str(&format!(
        "- **路径**: `{}`\n- **规模**: {} 生产代码行 / {} 测试代码行 / {} 生产文件（折叠后 {} 节点）/ {} 个顶层分组\n- **角色分布**: 核心骨架 {} · 健康薄接口 {}（折叠为 {} 簇）· 异常胖接口 {}\n- **拓扑**: 最大深度 `Layer {}` · 循环依赖环 **{}** 组 · 跨域双向耦合 **{}** 对\n\n",
        r.root_path,
        r.summary.total_code_lines,
        r.summary.total_test_lines,
        r.summary.prod_file_count,
        r.summary.folded_node_count,
        r.summary.group_count,
        r.summary.core_node_count,
        r.summary.thin_endpoint_count,
        r.summary.folded_cluster_count,
        r.summary.fat_endpoint_count,
        r.summary.max_depth_layer,
        r.summary.cycle_count,
        r.summary.mutual_group_pair_count
    ));

    md.push_str("## 四维均衡得分\n\n| 维度 | 得分 / 指标 | 说明 |\n| :--- | :---: | :--- |\n");
    md.push_str(&format!("| **综合均衡** | **{:.1} / 100** | 加权总分 |\n", r.scores.overall));
    md.push_str(&format!(
        "| 核心体量 | {:.1} | 核心 Gini = {:.3}，分组 Gini = {:.3} |\n",
        r.scores.volume, r.scores.volume_gini, r.scores.group_volume_gini
    ));
    md.push_str(&format!(
        "| 依赖耦合 | {:.1} | 循环环 {} 组，双向耦合 {} 对 |\n",
        r.scores.coupling, r.summary.cycle_count, r.summary.mutual_group_pair_count
    ));
    md.push_str(&format!("| 内部复杂 | {:.1} | 超长函数 / 分支复杂度 / 非安全操作 |\n", r.scores.complexity));
    let (test_pct, tested_files) = summarize_report_test_coverage(r);
    md.push_str(&format!(
        "| 测试覆盖 | {:.1} | 测试代码 {} 行（占比 {:.1}%），已关联测试文件 {}/{} |\n",
        r.scores.test, r.summary.total_test_lines, test_pct, tested_files, r.summary.prod_file_count
    ));
    md.push_str(&format!(
        "| 2D 形态指标 | 偏心率 {:.1}% / 饱满度 {:.0}% | 街区 {} 个，分组凸包 {} 个 |\n\n",
        r.shape_metrics.tower_eccentricity * 100.0,
        r.shape_metrics.polyhedron_isotropy * 100.0,
        r.shape_metrics.city_districts,
        r.shape_metrics.polyhedron_group_hulls
    ));

    if r.findings.is_empty() {
        md.push_str("## 结构失衡诊断\n\n未发现显著结构失衡热点。\n\n");
    } else {
        md.push_str(&format!("## 结构失衡诊断（{} 项）\n\n", r.findings.len()));
        for f in &r.findings {
            let loc = f
                .file_path
                .as_deref()
                .map(|p| format!(" · `{p}`"))
                .unwrap_or_default();
            md.push_str(&format!(
                "- **[{}]** {}{} — {}\n",
                f.severity.to_uppercase(),
                f.title,
                loc,
                f.detail
            ));
        }
        md.push('\n');
    }

    if !r.artifacts.diagrams.is_empty() {
        md.push_str("## 2D 结构图件\n\n");
        for path in &r.artifacts.diagrams {
            md.push_str(&format!("- `{path}`\n"));
        }
        md.push('\n');
    }
    md
}

pub fn format_diff_text(d: &DiffReportDto) -> String {
    let mut out = String::new();
    let tag = match d.verdict.as_str() {
        "degraded" => "DEGRADED (代码结构劣化)",
        "improved" => "IMPROVED (代码结构改善)",
        _ => "STABLE (代码结构稳定)",
    };
    out.push_str("=== code_shape 改动结构劣化对比报告 ===\n");
    out.push_str(&format!("判定结论 : {tag}\n"));
    out.push_str(&format!(
        "综合得分 : {:.1} -> {:.1} ({:+.1})\n",
        d.before_overall, d.after_overall, d.deltas.overall
    ));
    out.push_str(&format!(
        "分项变动 : 体量 {:+.1} | 耦合 {:+.1} | 复杂 {:+.1} | 测试 {:+.1}\n",
        d.deltas.volume, d.deltas.coupling, d.deltas.complexity, d.deltas.test
    ));
    out.push_str(&format!(
        "结构变化 : 代码 {:+} LOC | 测试 {:+} LOC | 胖接口 {:+} | 循环环 {:+} | 双向耦合 {:+}\n",
        d.deltas.code_lines,
        d.deltas.test_lines,
        d.deltas.fat_endpoints,
        d.deltas.cycles,
        d.deltas.mutual_group_pairs
    ));
    out.push_str("判定依据 :\n");
    for reason in &d.verdict_reasons {
        out.push_str(&format!("  - {reason}\n"));
    }
    if !d.added_findings.is_empty() {
        out.push_str(&format!("--- 新增失衡热点 ({}) ---\n", d.added_findings.len()));
        for f in &d.added_findings {
            let loc = f
                .file_path
                .as_deref()
                .map(|p| format!(" ({p})"))
                .unwrap_or_default();
            out.push_str(&format!("  + [{}] {}{} — {}\n", f.severity.to_uppercase(), f.title, loc, f.detail));
        }
    }
    if !d.resolved_findings.is_empty() {
        out.push_str(&format!("--- 已消除失衡热点 ({}) ---\n", d.resolved_findings.len()));
        for f in &d.resolved_findings {
            out.push_str(&format!("  - [{}] {}\n", f.severity.to_uppercase(), f.title));
        }
    }
    if !d.node_regressions.is_empty() {
        out.push_str(&format!("--- 模块级回归 ({}) ---\n", d.node_regressions.len()));
        for n in d.node_regressions.iter().take(12) {
            out.push_str(&format!(
                "  ! {} ({}) : {}\n",
                n.node_id,
                n.relative_path,
                n.reasons.join("；")
            ));
        }
    }
    out
}

pub fn format_diff_markdown(d: &DiffReportDto) -> String {
    let mut md = String::new();
    let badge = match d.verdict.as_str() {
        "degraded" => "DEGRADED（代码劣化）",
        "improved" => "IMPROVED（结构改善）",
        _ => "STABLE（结构稳定）",
    };
    md.push_str(&format!("# `{}` 结构改动对比报告 — {}\n\n", d.after_repo, badge));
    md.push_str(&format!(
        "- **综合均衡分**: {:.1} -> **{:.1}** (`{:+.1}`)\n- **分项变动**: 核心体量 `{:+.1}` · 依赖耦合 `{:+.1}` · 内部复杂 `{:+.1}` · 测试覆盖 `{:+.1}`\n- **关键计数变化**: 生产代码 `{:+}` LOC · 测试代码 `{:+}` LOC · 异常胖接口 `{:+}` · 循环依赖环 `{:+}` · 跨域双向耦合 `{:+}`\n\n",
        d.before_overall,
        d.after_overall,
        d.deltas.overall,
        d.deltas.volume,
        d.deltas.coupling,
        d.deltas.complexity,
        d.deltas.test,
        d.deltas.code_lines,
        d.deltas.test_lines,
        d.deltas.fat_endpoints,
        d.deltas.cycles,
        d.deltas.mutual_group_pairs
    ));

    md.push_str("## 判定依据\n\n");
    for r in &d.verdict_reasons {
        md.push_str(&format!("- {r}\n"));
    }
    md.push('\n');

    if !d.added_findings.is_empty() {
        md.push_str(&format!("## 新增失衡热点（{}）\n\n", d.added_findings.len()));
        for f in &d.added_findings {
            let loc = f
                .file_path
                .as_deref()
                .map(|p| format!(" · `{p}`"))
                .unwrap_or_default();
            md.push_str(&format!(
                "- **[{}]** {}{} — {}\n",
                f.severity.to_uppercase(),
                f.title,
                loc,
                f.detail
            ));
        }
        md.push('\n');
    }

    if !d.resolved_findings.is_empty() {
        md.push_str(&format!("## 已消除失衡热点（{}）\n\n", d.resolved_findings.len()));
        for f in &d.resolved_findings {
            md.push_str(&format!("- **[{}]** {}\n", f.severity.to_uppercase(), f.title));
        }
        md.push('\n');
    }

    if !d.node_regressions.is_empty() {
        md.push_str(&format!("## 模块级回归（{}）\n\n", d.node_regressions.len()));
        for n in &d.node_regressions {
            md.push_str(&format!(
                "- `{}` (`{}`): {}\n",
                n.node_id,
                n.relative_path,
                n.reasons.join("；")
            ));
        }
        md.push('\n');
    }

    if !d.node_improvements.is_empty() {
        md.push_str(&format!("## 模块级改善（{}）\n\n", d.node_improvements.len()));
        for n in &d.node_improvements {
            md.push_str(&format!(
                "- `{}` (`{}`): {}\n",
                n.node_id,
                n.relative_path,
                n.reasons.join("；")
            ));
        }
        md.push('\n');
    }

    md
}

fn format_finding_kind(kind: ImbalanceKind) -> &'static str {
    match kind {
        ImbalanceKind::GodModule => "god_module",
        ImbalanceKind::FatEndpoint => "fat_endpoint",
        ImbalanceKind::DependencyCycle => "dependency_cycle",
        ImbalanceKind::MutualGroupCoupling => "mutual_group_coupling",
        ImbalanceKind::UnstableFoundation => "unstable_foundation",
        ImbalanceKind::ComplexityHotspot => "complexity_hotspot",
        ImbalanceKind::UnsafeCluster => "unsafe_cluster",
        ImbalanceKind::UntestedModule => "untested_module",
    }
}

fn format_severity(s: Severity) -> &'static str {
    match s {
        Severity::Warning => "warning",
        Severity::Critical => "critical",
    }
}

fn format_role(role: NodeRole) -> &'static str {
    match role {
        NodeRole::Core => "core",
        NodeRole::Wiring => "wiring",
        NodeRole::ThinEndpoint => "thin_endpoint",
        NodeRole::FatEndpoint => "fat_endpoint",
        NodeRole::EndpointCluster => "endpoint_cluster",
    }
}

fn summarize_report_test_coverage(r: &StructuredReportDto) -> (f64, usize) {
    let denom = r.summary.total_code_lines + r.summary.total_test_lines;
    let pct = if denom == 0 {
        0.0
    } else {
        r.summary.total_test_lines as f64 * 100.0 / denom as f64
    };
    let tested_files = r.nodes.iter().filter(|n| n.test_lines > 0).count();
    (pct, tested_files)
}

fn round1(v: f64) -> f64 {
    (v * 10.0).round() / 10.0
}

fn round3(v: f64) -> f64 {
    (v * 1000.0).round() / 1000.0
}
