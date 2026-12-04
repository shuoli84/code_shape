use std::cmp::Reverse;
use std::collections::{HashMap, HashSet};

use crate::domain::balance::{FN_COMPLEXITY_WARNING_THRESHOLD, FN_LINES_WARNING_THRESHOLD};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DiffVerdict {
    Improved,
    Stable,
    Degraded,
}

impl DiffVerdict {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Improved => "improved",
            Self::Stable => "stable",
            Self::Degraded => "degraded",
        }
    }
}

#[derive(Debug, Clone)]
pub struct SnapshotFinding {
    pub kind: String,
    pub severity: String,
    pub target_node_id: Option<String>,
    pub file_path: Option<String>,
    pub title: String,
    pub detail: String,
}

impl SnapshotFinding {
    fn canonical_key(&self) -> String {
        match &self.target_node_id {
            Some(id) => format!("{}::{}", self.kind, id),
            None => format!("{}::{}", self.kind, self.title),
        }
    }
}

#[derive(Debug, Clone)]
pub struct SnapshotNode {
    pub id: String,
    pub name: String,
    pub group_name: String,
    pub relative_path: String,
    pub role: String,
    pub code_lines: usize,
    pub test_lines: usize,
    pub test_ratio: f64,
    pub max_fn_lines: usize,
    pub max_fn_complexity: usize,
    pub complexity_score: usize,
    pub unsafe_count: usize,
    pub fan_in: usize,
    pub fan_out: usize,
    pub in_cycle: bool,
}

#[derive(Debug, Clone)]
pub struct AnalysisSnapshot {
    pub repo_name: String,
    pub overall_score: f64,
    pub volume_score: f64,
    pub coupling_score: f64,
    pub complexity_score: f64,
    pub test_score: f64,
    pub volume_gini: f64,
    pub group_volume_gini: f64,
    pub tower_eccentricity: f64,
    pub polyhedron_isotropy: f64,
    pub total_code_lines: usize,
    pub total_test_lines: usize,
    pub prod_file_count: usize,
    pub folded_node_count: usize,
    pub core_node_count: usize,
    pub thin_endpoint_count: usize,
    pub fat_endpoint_count: usize,
    pub cycle_count: usize,
    pub mutual_group_pair_count: usize,
    pub findings: Vec<SnapshotFinding>,
    pub nodes: Vec<SnapshotNode>,
}

#[derive(Debug, Clone)]
pub struct ScoreDelta {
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

#[derive(Debug, Clone)]
pub struct NodeChange {
    pub node_id: String,
    pub relative_path: String,
    pub is_new_file: bool,
    pub reasons: Vec<String>,
    pub before_code_lines: usize,
    pub after_code_lines: usize,
    pub before_max_fn_lines: usize,
    pub after_max_fn_lines: usize,
    pub before_max_fn_complexity: usize,
    pub after_max_fn_complexity: usize,
    pub before_complexity: usize,
    pub after_complexity: usize,
    pub before_test_ratio: f64,
    pub after_test_ratio: f64,
}

#[derive(Debug, Clone)]
pub struct DiffReport {
    pub verdict: DiffVerdict,
    pub verdict_reasons: Vec<String>,
    pub before_repo: String,
    pub after_repo: String,
    pub before_overall: f64,
    pub after_overall: f64,
    pub deltas: ScoreDelta,
    pub added_findings: Vec<SnapshotFinding>,
    pub resolved_findings: Vec<SnapshotFinding>,
    pub persisting_findings_count: usize,
    pub node_regressions: Vec<NodeChange>,
    pub node_improvements: Vec<NodeChange>,
}

pub fn compare_snapshots(before: &AnalysisSnapshot, after: &AnalysisSnapshot) -> DiffReport {
    let deltas = ScoreDelta {
        overall: after.overall_score - before.overall_score,
        volume: after.volume_score - before.volume_score,
        coupling: after.coupling_score - before.coupling_score,
        complexity: after.complexity_score - before.complexity_score,
        test: after.test_score - before.test_score,
        volume_gini: after.volume_gini - before.volume_gini,
        tower_eccentricity: after.tower_eccentricity - before.tower_eccentricity,
        polyhedron_isotropy: after.polyhedron_isotropy - before.polyhedron_isotropy,
        code_lines: after.total_code_lines as isize - before.total_code_lines as isize,
        test_lines: after.total_test_lines as isize - before.total_test_lines as isize,
        prod_files: after.prod_file_count as isize - before.prod_file_count as isize,
        fat_endpoints: after.fat_endpoint_count as isize - before.fat_endpoint_count as isize,
        cycles: after.cycle_count as isize - before.cycle_count as isize,
        mutual_group_pairs: after.mutual_group_pair_count as isize
            - before.mutual_group_pair_count as isize,
    };

    let (added_findings, resolved_findings, persisting_findings_count) =
        diff_findings(&before.findings, &after.findings);
    let (node_regressions, node_improvements) = diff_nodes(&before.nodes, &after.nodes);
    let (verdict, verdict_reasons) = evaluate_verdict(
        &deltas,
        &added_findings,
        &resolved_findings,
        &node_regressions,
    );

    DiffReport {
        verdict,
        verdict_reasons,
        before_repo: before.repo_name.clone(),
        after_repo: after.repo_name.clone(),
        before_overall: before.overall_score,
        after_overall: after.overall_score,
        deltas,
        added_findings,
        resolved_findings,
        persisting_findings_count,
        node_regressions,
        node_improvements,
    }
}

fn diff_findings(
    before: &[SnapshotFinding],
    after: &[SnapshotFinding],
) -> (Vec<SnapshotFinding>, Vec<SnapshotFinding>, usize) {
    let before_keys: HashSet<String> = before.iter().map(SnapshotFinding::canonical_key).collect();
    let after_keys: HashSet<String> = after.iter().map(SnapshotFinding::canonical_key).collect();

    let added: Vec<SnapshotFinding> = after
        .iter()
        .filter(|f| !before_keys.contains(&f.canonical_key()))
        .cloned()
        .collect();
    let resolved: Vec<SnapshotFinding> = before
        .iter()
        .filter(|f| !after_keys.contains(&f.canonical_key()))
        .cloned()
        .collect();
    let persisting = after
        .iter()
        .filter(|f| before_keys.contains(&f.canonical_key()))
        .count();

    (added, resolved, persisting)
}

fn diff_nodes(before: &[SnapshotNode], after: &[SnapshotNode]) -> (Vec<NodeChange>, Vec<NodeChange>) {
    let before_map: HashMap<&str, &SnapshotNode> =
        before.iter().map(|n| (n.id.as_str(), n)).collect();
    let mut regressions = Vec::new();
    let mut improvements = Vec::new();

    for cur in after {
        if let Some(prev) = before_map.get(cur.id.as_str()) {
            let (reg_reasons, imp_reasons) = compare_existing_node(prev, cur);
            if !reg_reasons.is_empty() {
                regressions.push(build_node_change(Some(prev), cur, reg_reasons));
            }
            if !imp_reasons.is_empty() {
                improvements.push(build_node_change(Some(prev), cur, imp_reasons));
            }
        } else {
            let new_reg = evaluate_new_node(cur);
            if !new_reg.is_empty() {
                regressions.push(build_node_change(None, cur, new_reg));
            }
        }
    }

    regressions.sort_by(|a, b| {
        b.reasons
            .len()
            .cmp(&a.reasons.len())
            .then_with(|| b.after_code_lines.cmp(&a.after_code_lines))
    });
    improvements.sort_by_key(|a| Reverse(a.reasons.len()));
    (regressions, improvements)
}

fn compare_existing_node(prev: &SnapshotNode, cur: &SnapshotNode) -> (Vec<String>, Vec<String>) {
    let mut reg_reasons = Vec::new();
    let mut imp_reasons = Vec::new();

    if !prev.in_cycle && cur.in_cycle {
        reg_reasons.push("新卷入循环依赖环".to_string());
    } else if prev.in_cycle && !cur.in_cycle {
        imp_reasons.push("已脱离循环依赖环".to_string());
    }

    if prev.role != "fat_endpoint" && cur.role == "fat_endpoint" {
        reg_reasons.push("膨胀为异常胖接口".to_string());
    } else if prev.role == "fat_endpoint" && cur.role != "fat_endpoint" {
        imp_reasons.push("已瘦身脱离异常胖接口".to_string());
    }

    let loc_diff = cur.code_lines as isize - prev.code_lines as isize;
    if loc_diff >= 60 && cur.code_lines >= 220 {
        reg_reasons.push(format!("体量膨胀 +{loc_diff} LOC（当前 {} LOC）", cur.code_lines));
    } else if loc_diff <= -60 && prev.code_lines >= 220 {
        imp_reasons.push(format!("体量瘦身 {loc_diff} LOC（当前 {} LOC）", cur.code_lines));
    }

    let fn_diff = cur.max_fn_lines as isize - prev.max_fn_lines as isize;
    let fn_watch_floor = FN_LINES_WARNING_THRESHOLD.saturating_sub(10);
    if fn_diff >= 20 && cur.max_fn_lines >= fn_watch_floor {
        reg_reasons.push(format!(
            "最长函数增长 +{fn_diff} 行（当前 {} 行）",
            cur.max_fn_lines
        ));
    } else if fn_diff <= -20 && prev.max_fn_lines >= fn_watch_floor {
        imp_reasons.push(format!(
            "最长函数拆分 {fn_diff} 行（当前 {} 行）",
            cur.max_fn_lines
        ));
    }

    let fn_cx_diff = cur.max_fn_complexity as isize - prev.max_fn_complexity as isize;
    if fn_cx_diff >= 8 && cur.max_fn_complexity >= FN_COMPLEXITY_WARNING_THRESHOLD {
        reg_reasons.push(format!(
            "单函数分支复杂度上升 +{fn_cx_diff}（当前 {}）",
            cur.max_fn_complexity
        ));
    } else if fn_cx_diff <= -8 && prev.max_fn_complexity >= FN_COMPLEXITY_WARNING_THRESHOLD {
        imp_reasons.push(format!(
            "单函数分支复杂度下降 {fn_cx_diff}（当前 {}）",
            cur.max_fn_complexity
        ));
    }

    let cx_diff = cur.complexity_score as isize - prev.complexity_score as isize;
    if cx_diff >= 15 && cur.complexity_score >= 30 {
        reg_reasons.push(format!(
            "文件分支复杂度上升 +{cx_diff}（当前 {}）",
            cur.complexity_score
        ));
    } else if cx_diff <= -15 && prev.complexity_score >= 30 {
        imp_reasons.push(format!(
            "文件分支复杂度下降 {cx_diff}（当前 {}）",
            cur.complexity_score
        ));
    }

    if cur.unsafe_count > prev.unsafe_count {
        reg_reasons.push(format!(
            "新增 unsafe +{}（当前 {}）",
            cur.unsafe_count - prev.unsafe_count,
            cur.unsafe_count
        ));
    }

    let tr_diff = cur.test_ratio - prev.test_ratio;
    if tr_diff <= -0.10 && cur.code_lines >= 80 && cur.test_ratio < 0.20 {
        reg_reasons.push(format!(
            "测试占比下降 {:.0}% -> {:.0}%",
            prev.test_ratio * 100.0,
            cur.test_ratio * 100.0
        ));
    } else if tr_diff >= 0.12 && cur.code_lines >= 60 {
        imp_reasons.push(format!(
            "测试占比提升 {:.0}% -> {:.0}%",
            prev.test_ratio * 100.0,
            cur.test_ratio * 100.0
        ));
    }

    (reg_reasons, imp_reasons)
}

fn evaluate_new_node(cur: &SnapshotNode) -> Vec<String> {
    let mut new_reg = Vec::new();
    if cur.in_cycle {
        new_reg.push("新增文件卷入循环依赖环".to_string());
    }
    if cur.role == "fat_endpoint" {
        new_reg.push(format!("新增异常胖接口（{} LOC）", cur.code_lines));
    }
    if cur.max_fn_lines > FN_LINES_WARNING_THRESHOLD {
        new_reg.push(format!("新增文件含超长函数（{} 行）", cur.max_fn_lines));
    }
    if cur.max_fn_complexity >= FN_COMPLEXITY_WARNING_THRESHOLD {
        new_reg.push(format!(
            "新增文件含高分支复杂度函数（单函数分支复杂度 {}）",
            cur.max_fn_complexity
        ));
    }
    if cur.code_lines >= 120 && cur.test_lines == 0 && cur.role == "core" {
        new_reg.push(format!("新增 {} LOC 核心模块缺少测试", cur.code_lines));
    }
    new_reg
}

fn build_node_change(
    prev: Option<&SnapshotNode>,
    cur: &SnapshotNode,
    reasons: Vec<String>,
) -> NodeChange {
    NodeChange {
        node_id: cur.id.clone(),
        relative_path: cur.relative_path.clone(),
        is_new_file: prev.is_none(),
        reasons,
        before_code_lines: prev.map_or(0, |p| p.code_lines),
        after_code_lines: cur.code_lines,
        before_max_fn_lines: prev.map_or(0, |p| p.max_fn_lines),
        after_max_fn_lines: cur.max_fn_lines,
        before_max_fn_complexity: prev.map_or(0, |p| p.max_fn_complexity),
        after_max_fn_complexity: cur.max_fn_complexity,
        before_complexity: prev.map_or(0, |p| p.complexity_score),
        after_complexity: cur.complexity_score,
        before_test_ratio: prev.map_or(0.0, |p| p.test_ratio),
        after_test_ratio: cur.test_ratio,
    }
}

fn evaluate_verdict(
    deltas: &ScoreDelta,
    added_findings: &[SnapshotFinding],
    resolved_findings: &[SnapshotFinding],
    node_regressions: &[NodeChange],
) -> (DiffVerdict, Vec<String>) {
    let mut degrade_reasons = Vec::new();
    let mut improve_reasons = Vec::new();

    if deltas.overall <= -2.0 {
        degrade_reasons.push(format!("综合均衡分下降 {:.1} 分", deltas.overall));
    }
    if deltas.cycles > 0 {
        degrade_reasons.push(format!("新增 {} 组循环依赖环", deltas.cycles));
    }
    if deltas.mutual_group_pairs > 0 {
        degrade_reasons.push(format!("新增 {} 对跨域双向耦合", deltas.mutual_group_pairs));
    }
    if deltas.fat_endpoints > 0 {
        degrade_reasons.push(format!("新增 {} 个异常胖接口", deltas.fat_endpoints));
    }
    let added_critical = added_findings
        .iter()
        .filter(|f| f.severity == "critical")
        .count();
    if added_critical > 0 {
        degrade_reasons.push(format!("新增 {added_critical} 项严重失衡诊断"));
    }
    for (label, delta) in [
        ("核心体量", deltas.volume),
        ("依赖耦合", deltas.coupling),
        ("内部复杂", deltas.complexity),
        ("测试覆盖", deltas.test),
    ] {
        if delta <= -5.0 {
            degrade_reasons.push(format!("{label}分显著下降 {delta:.1} 分"));
        }
    }
    if added_findings.len() > resolved_findings.len() && deltas.overall < -0.5 {
        degrade_reasons.push(format!(
            "失衡诊断净增 +{} 项（新增 {} / 消除 {}）",
            added_findings.len() - resolved_findings.len(),
            added_findings.len(),
            resolved_findings.len()
        ));
    }

    if !degrade_reasons.is_empty() {
        return (DiffVerdict::Degraded, degrade_reasons);
    }

    if deltas.overall >= 1.5 {
        improve_reasons.push(format!("综合均衡分提升 +{:.1} 分", deltas.overall));
    }
    if deltas.cycles < 0 {
        improve_reasons.push(format!("消除 {} 组循环依赖环", -deltas.cycles));
    }
    if deltas.mutual_group_pairs < 0 {
        improve_reasons.push(format!("消除 {} 对跨域双向耦合", -deltas.mutual_group_pairs));
    }
    if deltas.fat_endpoints < 0 {
        improve_reasons.push(format!("减少 {} 个异常胖接口", -deltas.fat_endpoints));
    }
    if resolved_findings.len() > added_findings.len() {
        improve_reasons.push(format!(
            "失衡诊断净减 -{} 项（消除 {} / 新增 {}）",
            resolved_findings.len() - added_findings.len(),
            resolved_findings.len(),
            added_findings.len()
        ));
    }

    if !improve_reasons.is_empty() {
        return (DiffVerdict::Improved, improve_reasons);
    }

    let mut stable_notes = vec![format!("综合均衡分变动 {:+.1} 分，无新增严重结构失衡", deltas.overall)];
    if !node_regressions.is_empty() {
        stable_notes.push(format!(
            "注意：检测到 {} 个局部模块指标回退，建议关注回归列表",
            node_regressions.len()
        ));
    }
    (DiffVerdict::Stable, stable_notes)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_snapshot(overall: f64, cycles: usize, fat: usize) -> AnalysisSnapshot {
        AnalysisSnapshot {
            repo_name: "demo".to_string(),
            overall_score: overall,
            volume_score: 80.0,
            coupling_score: 85.0,
            complexity_score: 80.0,
            test_score: 75.0,
            volume_gini: 0.32,
            group_volume_gini: 0.28,
            tower_eccentricity: 0.14,
            polyhedron_isotropy: 0.88,
            total_code_lines: 1000,
            total_test_lines: 300,
            prod_file_count: 10,
            folded_node_count: 8,
            core_node_count: 6,
            thin_endpoint_count: 4,
            fat_endpoint_count: fat,
            cycle_count: cycles,
            mutual_group_pair_count: 0,
            findings: Vec::new(),
            nodes: vec![SnapshotNode {
                id: "demo::svc".to_string(),
                name: "svc".to_string(),
                group_name: "svc".to_string(),
                relative_path: "src/svc.rs".to_string(),
                role: "core".to_string(),
                code_lines: 180,
                test_lines: 60,
                test_ratio: 0.25,
                max_fn_lines: 45,
                max_fn_complexity: 8,
                complexity_score: 12,
                unsafe_count: 0,
                fan_in: 1,
                fan_out: 2,
                in_cycle: false,
            }],
        }
    }

    #[test]
    fn detects_degradation_when_cycle_or_score_drop_occurs() {
        let before = sample_snapshot(82.0, 0, 0);
        let mut after = sample_snapshot(76.5, 1, 1);
        after.nodes[0].code_lines = 260;
        after.nodes[0].max_fn_lines = 95;
        after.nodes[0].in_cycle = true;

        let diff = compare_snapshots(&before, &after);
        assert_eq!(diff.verdict, DiffVerdict::Degraded);
        assert!(!diff.verdict_reasons.is_empty());
        assert_eq!(diff.node_regressions.len(), 1);
        assert!(diff.node_regressions[0].reasons.len() >= 3);
    }

    #[test]
    fn detects_improvement_when_cycle_resolved_and_score_rises() {
        let before = sample_snapshot(70.0, 1, 1);
        let after = sample_snapshot(82.0, 0, 0);

        let diff = compare_snapshots(&before, &after);
        assert_eq!(diff.verdict, DiffVerdict::Improved);
        assert!(diff.deltas.overall > 10.0);
        assert_eq!(diff.deltas.cycles, -1);
    }

    #[test]
    fn detects_per_function_complexity_regression_and_improvement() {
        let mut before = sample_snapshot(82.0, 0, 0);
        let mut after = sample_snapshot(81.0, 0, 0);
        after.nodes[0].max_fn_complexity = 30;
        after.nodes.push(SnapshotNode {
            id: "demo::branchy_new".to_string(),
            name: "branchy_new".to_string(),
            group_name: "svc".to_string(),
            relative_path: "src/branchy_new.rs".to_string(),
            role: "core".to_string(),
            code_lines: 70,
            test_lines: 20,
            test_ratio: 0.22,
            max_fn_lines: 50,
            max_fn_complexity: 28,
            complexity_score: 28,
            unsafe_count: 0,
            fan_in: 0,
            fan_out: 1,
            in_cycle: false,
        });

        let reg_diff = compare_snapshots(&before, &after);
        assert_eq!(reg_diff.node_regressions.len(), 2);
        assert!(reg_diff
            .node_regressions
            .iter()
            .any(|c| c.node_id == "demo::svc" && c.after_max_fn_complexity == 30));
        assert!(reg_diff
            .node_regressions
            .iter()
            .any(|c| c.node_id == "demo::branchy_new" && c.is_new_file));

        before.nodes[0].max_fn_complexity = 32;
        after.nodes.pop();
        after.nodes[0].max_fn_complexity = 12;
        let imp_diff = compare_snapshots(&before, &after);
        assert_eq!(imp_diff.node_improvements.len(), 1);
        assert_eq!(imp_diff.node_improvements[0].before_max_fn_complexity, 32);
        assert_eq!(imp_diff.node_improvements[0].after_max_fn_complexity, 12);
    }
}
