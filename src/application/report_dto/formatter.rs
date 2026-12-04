use crate::application::report_dto::analysis_dto::{FindingDto, StructuredReportDto};
use crate::application::report_dto::diff_dto::{DiffReportDto, NodeChangeDto};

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

    append_report_findings_text(&mut out, &r.findings);
    append_report_artifacts_text(&mut out, r);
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
    md.push_str(&format!(
        "| 内部复杂 | {:.1} | 超长函数 / 分支复杂度 / 非安全操作 |\n",
        r.scores.complexity
    ));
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

    append_report_findings_markdown(&mut md, &r.findings);
    append_report_artifacts_markdown(&mut md, r);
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
    append_diff_findings_text(&mut out, &d.added_findings, &d.resolved_findings);
    append_node_regressions_text(&mut out, &d.node_regressions);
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

    append_diff_findings_markdown(&mut md, &d.added_findings, &d.resolved_findings);
    append_node_changes_markdown(&mut md, "模块级回归", &d.node_regressions);
    append_node_changes_markdown(&mut md, "模块级改善", &d.node_improvements);
    md
}

fn append_report_findings_text(out: &mut String, findings: &[FindingDto]) {
    if findings.is_empty() {
        out.push_str("诊断结论 : 未发现显著结构失衡热点，整体形态稳固均衡。\n");
        return;
    }
    out.push_str(&format!("--- 结构失衡诊断发现 ({}) ---\n", findings.len()));
    for f in findings {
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

fn append_report_artifacts_text(out: &mut String, r: &StructuredReportDto) {
    if r.artifacts.diagrams.is_empty() {
        return;
    }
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

fn append_report_findings_markdown(md: &mut String, findings: &[FindingDto]) {
    if findings.is_empty() {
        md.push_str("## 结构失衡诊断\n\n未发现显著结构失衡热点。\n\n");
        return;
    }
    md.push_str(&format!("## 结构失衡诊断（{} 项）\n\n", findings.len()));
    for f in findings {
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

fn append_report_artifacts_markdown(md: &mut String, r: &StructuredReportDto) {
    if r.artifacts.diagrams.is_empty() {
        return;
    }
    md.push_str("## 2D 结构图件\n\n");
    for path in &r.artifacts.diagrams {
        md.push_str(&format!("- `{path}`\n"));
    }
    md.push('\n');
}

fn append_diff_findings_text(out: &mut String, added: &[FindingDto], resolved: &[FindingDto]) {
    if !added.is_empty() {
        out.push_str(&format!("--- 新增失衡热点 ({}) ---\n", added.len()));
        for f in added {
            let loc = f
                .file_path
                .as_deref()
                .map(|p| format!(" ({p})"))
                .unwrap_or_default();
            out.push_str(&format!(
                "  + [{}] {}{} — {}\n",
                f.severity.to_uppercase(),
                f.title,
                loc,
                f.detail
            ));
        }
    }
    if !resolved.is_empty() {
        out.push_str(&format!("--- 已消除失衡热点 ({}) ---\n", resolved.len()));
        for f in resolved {
            out.push_str(&format!("  - [{}] {}\n", f.severity.to_uppercase(), f.title));
        }
    }
}

fn append_node_regressions_text(out: &mut String, regressions: &[NodeChangeDto]) {
    if regressions.is_empty() {
        return;
    }
    out.push_str(&format!("--- 模块级回归 ({}) ---\n", regressions.len()));
    for n in regressions.iter().take(12) {
        out.push_str(&format!(
            "  ! {} ({}) : {}\n",
            n.node_id,
            n.relative_path,
            n.reasons.join("；")
        ));
    }
}

fn append_diff_findings_markdown(md: &mut String, added: &[FindingDto], resolved: &[FindingDto]) {
    if !added.is_empty() {
        md.push_str(&format!("## 新增失衡热点（{}）\n\n", added.len()));
        for f in added {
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
    if !resolved.is_empty() {
        md.push_str(&format!("## 已消除失衡热点（{}）\n\n", resolved.len()));
        for f in resolved {
            md.push_str(&format!("- **[{}]** {}\n", f.severity.to_uppercase(), f.title));
        }
        md.push('\n');
    }
}

fn append_node_changes_markdown(md: &mut String, heading: &str, changes: &[NodeChangeDto]) {
    if changes.is_empty() {
        return;
    }
    md.push_str(&format!("## {heading}（{}）\n\n", changes.len()));
    for n in changes {
        md.push_str(&format!(
            "- `{}` (`{}`): {}\n",
            n.node_id,
            n.relative_path,
            n.reasons.join("；")
        ));
    }
    md.push('\n');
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::application::report_dto::analysis_dto::{
        GeneratedArtifactsDto, ScoreSummaryDto, ShapeMetricsDto, SummaryMetricsDto,
    };
    use crate::application::report_dto::diff_dto::ScoreDeltaDto;

    fn sample_report() -> StructuredReportDto {
        StructuredReportDto {
            schema_version: "2.0".to_string(),
            repo_name: "demo".to_string(),
            root_path: "/tmp/demo".to_string(),
            languages: vec!["rust".to_string()],
            crate_names: vec!["demo".to_string()],
            summary: SummaryMetricsDto {
                total_code_lines: 400,
                total_test_lines: 100,
                prod_file_count: 4,
                folded_node_count: 4,
                group_count: 2,
                core_node_count: 4,
                thin_endpoint_count: 0,
                folded_cluster_count: 0,
                fat_endpoint_count: 0,
                max_depth_layer: 2,
                cycle_count: 0,
                mutual_group_pair_count: 0,
            },
            scores: ScoreSummaryDto {
                overall: 85.0,
                volume: 82.0,
                coupling: 90.0,
                complexity: 88.0,
                test: 80.0,
                volume_gini: 0.18,
                group_volume_gini: 0.12,
            },
            shape_metrics: ShapeMetricsDto {
                tower_eccentricity: 0.04,
                tower_group_chords: 2,
                city_districts: 2,
                polyhedron_isotropy: 0.96,
                polyhedron_group_hulls: 2,
            },
            findings: vec![FindingDto {
                kind: "complexity_hotspot".to_string(),
                severity: "warning".to_string(),
                target_node_id: Some("demo::a".to_string()),
                file_path: Some("src/a.rs".to_string()),
                title: "超长函数热点".to_string(),
                detail: "110 行".to_string(),
            }],
            cycles: Vec::new(),
            mutual_group_pairs: Vec::new(),
            groups: Vec::new(),
            nodes: Vec::new(),
            artifacts: GeneratedArtifactsDto {
                report_json: Some("/tmp/report.json".to_string()),
                report_md: Some("/tmp/report.md".to_string()),
                diagrams: vec!["/tmp/tower.png".to_string()],
            },
        }
    }

    #[test]
    fn formats_report_and_diff_in_text_and_markdown() {
        let report = sample_report();
        let text = format_report_text(&report);
        let md = format_report_markdown(&report);
        assert!(text.contains("code_shape 仓库结构均衡报告"));
        assert!(text.contains("/tmp/tower.png"));
        assert!(md.contains("# `demo` 结构均衡分析报告"));
        assert!(md.contains("[WARNING]"));

        let diff = DiffReportDto {
            schema_version: "2.0".to_string(),
            verdict: "improved".to_string(),
            degraded: false,
            verdict_reasons: vec!["消除 1 项失衡热点".to_string()],
            before_repo: "demo".to_string(),
            after_repo: "demo".to_string(),
            before_overall: 78.0,
            after_overall: 85.0,
            deltas: ScoreDeltaDto {
                overall: 7.0,
                volume: 3.0,
                coupling: 5.0,
                complexity: 4.0,
                test: 8.0,
                volume_gini: -0.05,
                tower_eccentricity: -0.02,
                polyhedron_isotropy: 0.01,
                code_lines: 20,
                test_lines: 80,
                prod_files: 1,
                fat_endpoints: 0,
                cycles: 0,
                mutual_group_pairs: 0,
            },
            added_findings: Vec::new(),
            resolved_findings: report.findings,
            persisting_findings_count: 0,
            node_regressions: Vec::new(),
            node_improvements: vec![NodeChangeDto {
                node_id: "demo::a".to_string(),
                relative_path: "src/a.rs".to_string(),
                is_new_file: false,
                reasons: vec!["最长函数缩短".to_string()],
                before_code_lines: 200,
                after_code_lines: 140,
                before_max_fn_lines: 118,
                after_max_fn_lines: 42,
                before_max_fn_complexity: 12,
                after_max_fn_complexity: 5,
                before_complexity: 40,
                after_complexity: 22,
                before_test_ratio: 0.1,
                after_test_ratio: 0.3,
            }],
            artifacts: GeneratedArtifactsDto::default(),
        };

        let diff_text = format_diff_text(&diff);
        let diff_md = format_diff_markdown(&diff);
        assert!(diff_text.contains("IMPROVED"));
        assert!(diff_text.contains("已消除失衡热点"));
        assert!(diff_md.contains("模块级改善"));
    }
}
