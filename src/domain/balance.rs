use crate::domain::repo_graph::{GraphNode, GroupSummary, NodeRole};
use crate::domain::topology::TopologySummary;

/// Single-function effective body line thresholds, aligned with `clippy::too_many_lines` (100).
pub const FN_LINES_WARNING_THRESHOLD: usize = 100;
pub const FN_LINES_CRITICAL_THRESHOLD: usize = 180;
/// Single-function control-flow branch complexity thresholds.
pub const FN_COMPLEXITY_WARNING_THRESHOLD: usize = 25;
pub const FN_COMPLEXITY_CRITICAL_THRESHOLD: usize = 45;
/// File-level control-flow branch complexity thresholds.
pub const FILE_COMPLEXITY_WARNING_THRESHOLD: usize = 120;
pub const FILE_COMPLEXITY_CRITICAL_THRESHOLD: usize = 220;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ImbalanceKind {
    GodModule,
    FatEndpoint,
    DependencyCycle,
    MutualGroupCoupling,
    UnstableFoundation,
    ComplexityHotspot,
    UnsafeCluster,
    UntestedModule,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Severity {
    Warning,
    Critical,
}

#[derive(Debug, Clone)]
pub struct ImbalanceFinding {
    pub kind: ImbalanceKind,
    pub severity: Severity,
    pub target_node_id: Option<String>,
    pub title: String,
    pub detail: String,
}

#[derive(Debug, Clone)]
pub struct BalanceReport {
    pub overall_score: f64,
    pub volume_score: f64,
    pub coupling_score: f64,
    pub complexity_score: f64,
    pub test_score: f64,
    pub volume_gini: f64,
    pub group_volume_gini: f64,
    pub total_code_lines: usize,
    pub total_test_lines: usize,
    pub core_node_count: usize,
    pub thin_endpoint_count: usize,
    pub fat_endpoint_count: usize,
    pub folded_cluster_count: usize,
    pub findings: Vec<ImbalanceFinding>,
}

pub fn evaluate_balance(
    nodes: &[GraphNode],
    groups: &[GroupSummary],
    topology: &TopologySummary,
    folded_cluster_count: usize,
) -> BalanceReport {
    let total_code_lines: usize = nodes.iter().map(|n| n.metrics.code_lines).sum();
    let total_test_lines: usize = nodes.iter().map(|n| n.metrics.test_lines).sum();
    let core_node_count = nodes.iter().filter(|n| n.role == NodeRole::Core).count();
    let thin_endpoint_count = nodes
        .iter()
        .filter(|n| n.role == NodeRole::ThinEndpoint)
        .count();
    let fat_endpoint_count = nodes
        .iter()
        .filter(|n| n.role == NodeRole::FatEndpoint)
        .count();

    let mut findings: Vec<ImbalanceFinding> = Vec::new();
    let (volume_score, volume_gini, group_volume_gini) =
        score_volume_dimension(nodes, groups, &mut findings);
    let coupling_score = score_coupling_dimension(nodes, topology, &mut findings);
    let complexity_score = score_complexity_dimension(nodes, &mut findings);
    let test_score = score_test_dimension(
        nodes,
        groups,
        total_code_lines,
        total_test_lines,
        &mut findings,
    );

    findings.sort_by_key(|f| match f.severity {
        Severity::Critical => 0,
        Severity::Warning => 1,
    });

    let overall_score =
        (0.32 * volume_score + 0.33 * coupling_score + 0.18 * complexity_score + 0.17 * test_score)
            .clamp(0.0, 100.0);

    BalanceReport {
        overall_score,
        volume_score,
        coupling_score,
        complexity_score,
        test_score,
        volume_gini,
        group_volume_gini,
        total_code_lines,
        total_test_lines,
        core_node_count,
        thin_endpoint_count,
        fat_endpoint_count,
        folded_cluster_count,
        findings,
    }
}

fn score_volume_dimension(
    nodes: &[GraphNode],
    groups: &[GroupSummary],
    findings: &mut Vec<ImbalanceFinding>,
) -> (f64, f64, f64) {
    // Evaluate core backbone volume balance independently of thin leaf endpoints
    let core_nodes: Vec<&GraphNode> = nodes
        .iter()
        .filter(|n| n.role == NodeRole::Core)
        .collect();
    let sample: Vec<&GraphNode> = if core_nodes.len() >= 2 {
        core_nodes
    } else {
        nodes
            .iter()
            .filter(|n| n.role != NodeRole::Wiring || n.metrics.code_lines >= 25)
            .collect()
    };

    let sample_total_loc: usize = sample.iter().map(|n| n.metrics.code_lines).sum();
    let node_locs: Vec<f64> = sample.iter().map(|n| n.metrics.code_lines as f64).collect();
    let volume_gini = gini_coefficient(&node_locs);

    let core_group_locs = collect_core_group_locs(nodes, groups);
    let group_volume_gini = if core_group_locs.len() >= 2 {
        gini_coefficient(&core_group_locs)
    } else {
        volume_gini
    };

    let mut penalty = 0.0;
    if sample.len() >= 4 && sample_total_loc >= 80 {
        for node in &sample {
            let share = node.metrics.code_lines as f64 / sample_total_loc as f64;
            if share > 0.40 {
                penalty += (share - 0.35) * 70.0;
                findings.push(ImbalanceFinding {
                    kind: ImbalanceKind::GodModule,
                    severity: if share > 0.55 {
                        Severity::Critical
                    } else {
                        Severity::Warning
                    },
                    target_node_id: Some(node.id.clone()),
                    title: format!("巨型核心模块偏重：{}", node.qualified_name),
                    detail: format!(
                        "占核心骨架 {:.1}% 代码量（{} LOC），导致结构重心明显偏移",
                        share * 100.0,
                        node.metrics.code_lines
                    ),
                });
            }
        }
    }

    // Penalize fat endpoints (thick logic leaking into interface leaves), never thin endpoint count
    let mut fat_endpoints: Vec<&GraphNode> = nodes
        .iter()
        .filter(|n| n.role == NodeRole::FatEndpoint)
        .collect();
    let total_endpoints = fat_endpoints.len()
        + nodes
            .iter()
            .filter(|n| n.role == NodeRole::ThinEndpoint)
            .count();
    if !fat_endpoints.is_empty() {
        let fat_ratio = fat_endpoints.len() as f64 / total_endpoints.max(1) as f64;
        penalty += (fat_ratio * 22.0).min(18.0);
        fat_endpoints.sort_by_key(|a| std::cmp::Reverse(a.metrics.code_lines));
        for ep in fat_endpoints.into_iter().take(6) {
            findings.push(ImbalanceFinding {
                kind: ImbalanceKind::FatEndpoint,
                severity: if ep.metrics.code_lines > 250 || ep.metrics.max_fn_lines > 140 {
                    Severity::Critical
                } else {
                    Severity::Warning
                },
                target_node_id: Some(ep.id.clone()),
                title: format!("异常膨胀接口：{}", ep.qualified_name),
                detail: format!(
                    "接口文件达 {} LOC（最长函数 {} 行、复杂度 {}），建议下沉业务逻辑保持薄入口",
                    ep.metrics.code_lines, ep.metrics.max_fn_lines, ep.metrics.complexity_score
                ),
            });
        }
    }

    let blended_gini = 0.6 * volume_gini + 0.4 * group_volume_gini;
    let score = ((1.0 - blended_gini) * 100.0 - penalty).clamp(0.0, 100.0);
    (score, volume_gini, group_volume_gini)
}

fn collect_core_group_locs(nodes: &[GraphNode], groups: &[GroupSummary]) -> Vec<f64> {
    let mut locs = Vec::new();
    for g in groups {
        if g.name == "entry" {
            continue;
        }
        let core_sum: usize = nodes
            .iter()
            .filter(|n| n.group_name == g.name && n.role.contributes_to_core_mass())
            .map(|n| n.metrics.code_lines)
            .sum();
        if core_sum > 0 {
            locs.push(core_sum as f64);
        }
    }
    locs
}

fn score_coupling_dimension(
    nodes: &[GraphNode],
    topology: &TopologySummary,
    findings: &mut Vec<ImbalanceFinding>,
) -> f64 {
    let total_nodes = nodes.len().max(1);
    let core_nodes = nodes.iter().filter(|n| n.role == NodeRole::Core).count();
    let (cross_cycle_nodes, intra_cycle_count) =
        record_cycle_findings(nodes, &topology.cycles, findings);
    record_mutual_group_findings(nodes, topology, findings);
    let unstable_weight = record_unstable_foundation_findings(nodes, findings);

    let mut pressure = 0.0;
    if cross_cycle_nodes > 0 {
        let cycle_ratio = (cross_cycle_nodes as f64 / total_nodes as f64).min(1.0);
        pressure += 0.35 + cycle_ratio * 1.45;
    }
    if intra_cycle_count > 0 {
        pressure += 0.35 * (intra_cycle_count as f64 / total_nodes.max(10) as f64);
    }
    if !topology.mutual_group_pairs.is_empty() {
        let pair_count = topology.mutual_group_pairs.len() as f64;
        let group_scale = distinct_group_count(nodes).max(2) as f64;
        pressure += 0.45 * (pair_count / group_scale) + 0.05 * pair_count.ln_1p();
    }
    if unstable_weight > 0.0 {
        let core_scale = core_nodes.max(4) as f64;
        pressure += 1.4 * (unstable_weight / core_scale);
    }
    if topology.layer_skip_edges > 0 {
        let skip_ratio = topology.layer_skip_edges as f64 / total_nodes as f64;
        pressure += 0.12 * skip_ratio / (1.0 + 0.35 * skip_ratio);
    }

    (100.0 / (1.0 + pressure)).clamp(0.0, 100.0)
}

fn record_cycle_findings(
    nodes: &[GraphNode],
    cycles: &[Vec<String>],
    findings: &mut Vec<ImbalanceFinding>,
) -> (usize, usize) {
    let node_map: std::collections::HashMap<&str, &GraphNode> =
        nodes.iter().map(|n| (n.id.as_str(), n)).collect();
    let mut cross_cycle_nodes = 0usize;
    let mut intra_cycle_count = 0usize;
    for cycle in cycles {
        if is_intra_module_cycle(cycle, &node_map) {
            intra_cycle_count += 1;
            findings.push(ImbalanceFinding {
                kind: ImbalanceKind::DependencyCycle,
                severity: Severity::Warning,
                target_node_id: cycle.first().cloned(),
                title: format!("同模块内局部互引用（{} 个文件）", cycle.len()),
                detail: format!(
                    "同一子模块目录内的私有互引用（影响较轻）：{}",
                    cycle.join(" ↔ ")
                ),
            });
        } else {
            cross_cycle_nodes += cycle.len();
            findings.push(ImbalanceFinding {
                kind: ImbalanceKind::DependencyCycle,
                severity: Severity::Critical,
                target_node_id: cycle.first().cloned(),
                title: format!("跨模块循环依赖环（{} 个模块）", cycle.len()),
                detail: format!("跨模块形成双向耦合闭环：{}", cycle.join(" ↔ ")),
            });
        }
    }
    (cross_cycle_nodes, intra_cycle_count)
}

fn record_mutual_group_findings(
    nodes: &[GraphNode],
    topology: &TopologySummary,
    findings: &mut Vec<ImbalanceFinding>,
) {
    for pair in &topology.mutual_group_pairs {
        let target = nodes
            .iter()
            .filter(|n| n.group_name == pair.group_a || n.group_name == pair.group_b)
            .max_by_key(|n| n.metrics.fan_out)
            .map(|n| n.id.clone());
        findings.push(ImbalanceFinding {
            kind: ImbalanceKind::MutualGroupCoupling,
            severity: Severity::Warning,
            target_node_id: target,
            title: format!("跨域双向耦合：{} ↔ {}", pair.group_a, pair.group_b),
            detail: format!(
                "{} → {} ({} 条) 与 {} → {} ({} 条) 双向互相引用，建议恢复单向依赖边界",
                pair.group_a, pair.group_b, pair.a_to_b, pair.group_b, pair.group_a, pair.b_to_a
            ),
        });
    }
}

fn record_unstable_foundation_findings(
    nodes: &[GraphNode],
    findings: &mut Vec<ImbalanceFinding>,
) -> f64 {
    let mut unstable_weight = 0.0;
    for node in nodes {
        if node.role == NodeRole::Core && node.metrics.fan_in >= 3 && node.metrics.instability > 0.60
        {
            unstable_weight += 0.6 + ((node.metrics.instability - 0.60) / 0.40).clamp(0.0, 1.0);
            findings.push(ImbalanceFinding {
                kind: ImbalanceKind::UnstableFoundation,
                severity: Severity::Warning,
                target_node_id: Some(node.id.clone()),
                title: format!("高扇入模块不稳定：{}", node.qualified_name),
                detail: format!(
                    "被 {} 个上游依赖，但自身扇出达 {}（不稳定性 {:.2}）",
                    node.metrics.fan_in, node.metrics.fan_out, node.metrics.instability
                ),
            });
        }
    }
    unstable_weight
}

fn distinct_group_count(nodes: &[GraphNode]) -> usize {
    let mut groups: std::collections::HashSet<&str> = nodes
        .iter()
        .filter(|n| n.group_name != "entry")
        .map(|n| n.group_name.as_str())
        .collect();
    if groups.is_empty() {
        groups = nodes.iter().map(|n| n.group_name.as_str()).collect();
    }
    groups.len()
}

fn is_intra_module_cycle(
    cycle: &[String],
    node_map: &std::collections::HashMap<&str, &GraphNode>,
) -> bool {
    let mut shared_key: Option<(&str, &str, &str)> = None;
    for id in cycle {
        let Some(node) = node_map.get(id.as_str()) else {
            return false;
        };
        let dir = node
            .relative_path
            .rsplit_once('/')
            .map(|(d, _)| d)
            .unwrap_or("");
        let is_nested_mod_dir = !dir.is_empty()
            && dir != "src"
            && !dir.ends_with("/src")
            && dir != "include"
            && !dir.ends_with("/include");
        if !is_nested_mod_dir {
            return false;
        }
        let key = (node.crate_name.as_str(), node.group_name.as_str(), dir);
        match shared_key {
            None => shared_key = Some(key),
            Some(prev) if prev != key => return false,
            _ => {}
        }
    }
    shared_key.is_some()
}

fn score_complexity_dimension(nodes: &[GraphNode], findings: &mut Vec<ImbalanceFinding>) -> f64 {
    if nodes.is_empty() {
        return 100.0;
    }

    let mut eval_nodes: Vec<&GraphNode> = nodes
        .iter()
        .filter(|n| {
            n.role != NodeRole::Wiring
                || n.metrics.code_lines >= 25
                || n.metrics.max_fn_lines > FN_LINES_WARNING_THRESHOLD
                || n.metrics.max_fn_complexity >= FN_COMPLEXITY_WARNING_THRESHOLD
                || n.metrics.complexity_score > 60
                || n.metrics.unsafe_count >= 2
        })
        .collect();
    if eval_nodes.is_empty() {
        eval_nodes = nodes.iter().collect();
    }

    let mut burdens: Vec<f64> = Vec::with_capacity(eval_nodes.len());
    for node in &eval_nodes {
        record_complexity_findings(node, findings);
        burdens.push(node_complexity_burden(node));
    }

    burdens.sort_by(|a, b| b.partial_cmp(a).unwrap_or(std::cmp::Ordering::Equal));
    let n = burdens.len().max(1);
    let mean_burden = burdens.iter().sum::<f64>() / n as f64;
    let tail_k = ((n as f64 * 0.05).ceil() as usize).clamp(1, 5).min(n);
    let tail_burden = burdens.iter().take(tail_k).sum::<f64>() / tail_k as f64;

    let pressure = 3.2 * mean_burden + 0.30 * tail_burden;
    (100.0 / (1.0 + pressure)).clamp(0.0, 100.0)
}

fn node_complexity_burden(node: &GraphNode) -> f64 {
    let mut burden = 0.0;
    if node.metrics.max_fn_lines > FN_LINES_WARNING_THRESHOLD {
        let excess = (node.metrics.max_fn_lines - FN_LINES_WARNING_THRESHOLD) as f64
            / (FN_LINES_CRITICAL_THRESHOLD - FN_LINES_WARNING_THRESHOLD) as f64;
        // Scale long-function penalty by per-function branch complexity so purely declarative
        // long mappings/builders are weighed lighter than deeply branched functions.
        let cx_factor = 0.55 + 0.45 * (node.metrics.max_fn_complexity as f64 / 15.0).min(1.5);
        burden += soft_excess(excess, 3.0) * cx_factor;
    }
    if node.metrics.max_fn_complexity > FN_COMPLEXITY_WARNING_THRESHOLD {
        let excess = (node.metrics.max_fn_complexity - FN_COMPLEXITY_WARNING_THRESHOLD) as f64
            / (FN_COMPLEXITY_CRITICAL_THRESHOLD - FN_COMPLEXITY_WARNING_THRESHOLD) as f64;
        burden += 0.75 * soft_excess(excess, 3.0);
    }
    if node.metrics.complexity_score > 60 {
        let excess = (node.metrics.complexity_score - 60) as f64 / 70.0;
        burden += 0.20 * soft_excess(excess, 3.0);
    }
    if node.metrics.unsafe_count >= 2 {
        let excess = 0.45 + (node.metrics.unsafe_count - 2) as f64 * 0.35;
        burden += soft_excess(excess, 3.0);
    }
    burden
}

fn soft_excess(x: f64, linear_cap: f64) -> f64 {
    if x <= linear_cap {
        x
    } else {
        linear_cap + (x - linear_cap).ln_1p()
    }
}

fn record_complexity_findings(node: &GraphNode, findings: &mut Vec<ImbalanceFinding>) {
    let long_fn = node.metrics.max_fn_lines > FN_LINES_WARNING_THRESHOLD;
    let high_fn_branch = node.metrics.max_fn_complexity >= FN_COMPLEXITY_WARNING_THRESHOLD;
    let high_file_branch = node.metrics.complexity_score >= FILE_COMPLEXITY_WARNING_THRESHOLD;
    if long_fn || high_fn_branch || high_file_branch {
        let severity = if node.metrics.max_fn_lines > FN_LINES_CRITICAL_THRESHOLD
            || node.metrics.max_fn_complexity >= FN_COMPLEXITY_CRITICAL_THRESHOLD
            || node.metrics.complexity_score >= FILE_COMPLEXITY_CRITICAL_THRESHOLD
        {
            Severity::Critical
        } else {
            Severity::Warning
        };
        let title = if long_fn {
            format!("超长函数热点：{}", node.qualified_name)
        } else {
            format!("高分支复杂度热点：{}", node.qualified_name)
        };
        findings.push(ImbalanceFinding {
            kind: ImbalanceKind::ComplexityHotspot,
            severity,
            target_node_id: Some(node.id.clone()),
            title,
            detail: format!(
                "最大单函数有效代码 {} 行（单函数分支复杂度 {}），文件总分支复杂度 {}",
                node.metrics.max_fn_lines,
                node.metrics.max_fn_complexity,
                node.metrics.complexity_score
            ),
        });
    }
    if node.metrics.unsafe_count >= 2 {
        findings.push(ImbalanceFinding {
            kind: ImbalanceKind::UnsafeCluster,
            severity: Severity::Warning,
            target_node_id: Some(node.id.clone()),
            title: format!("unsafe / 非安全底层操作集中区：{}", node.qualified_name),
            detail: format!(
                "包含 {} 处非安全底层操作（unsafe / 强制转换 / 裸内存管理 / 内联汇编），建议收敛隔离边界",
                node.metrics.unsafe_count
            ),
        });
    }
}

fn score_test_dimension(
    nodes: &[GraphNode],
    groups: &[GroupSummary],
    total_code_lines: usize,
    total_test_lines: usize,
    findings: &mut Vec<ImbalanceFinding>,
) -> f64 {
    if total_code_lines == 0 {
        return 100.0;
    }
    let overall_test_ratio =
        total_test_lines as f64 / ((total_code_lines + total_test_lines) as f64);

    let active_groups: Vec<&GroupSummary> = groups
        .iter()
        .filter(|g| g.code_lines >= 40 && g.name != "entry")
        .collect();

    let mut group_coverage_sum = 0.0;
    for group in &active_groups {
        let (group_test_ratio, tested_loc_ratio) = compute_group_test_coverage(nodes, group);
        let density = (group_test_ratio / 0.12).min(1.0);
        group_coverage_sum += 0.5 * density + 0.5 * tested_loc_ratio;
        record_group_test_finding(nodes, group, group_test_ratio, tested_loc_ratio, findings);
    }

    let group_coverage_balance = if active_groups.is_empty() {
        1.0
    } else {
        group_coverage_sum / active_groups.len() as f64
    };

    let ratio_component = (overall_test_ratio / 0.18).min(1.0) * 55.0;
    let spread_component = group_coverage_balance * 45.0;
    (ratio_component + spread_component).clamp(0.0, 100.0)
}

fn compute_group_test_coverage(nodes: &[GraphNode], group: &GroupSummary) -> (f64, f64) {
    let denom = group.code_lines + group.test_lines;
    let group_test_ratio = if denom == 0 {
        0.0
    } else {
        group.test_lines as f64 / denom as f64
    };

    let mut non_wiring_loc = 0usize;
    let mut tested_loc = 0usize;
    for n in nodes
        .iter()
        .filter(|n| n.group_name == group.name && n.role != NodeRole::Wiring)
    {
        non_wiring_loc += n.metrics.code_lines;
        if n.metrics.test_lines > 0 {
            tested_loc += n.metrics.code_lines;
        }
    }
    let tested_loc_ratio = if non_wiring_loc == 0 {
        usize::from(group.test_lines > 0) as f64
    } else {
        tested_loc as f64 / non_wiring_loc as f64
    };
    (group_test_ratio, tested_loc_ratio)
}

fn record_group_test_finding(
    nodes: &[GraphNode],
    group: &GroupSummary,
    group_test_ratio: f64,
    tested_loc_ratio: f64,
    findings: &mut Vec<ImbalanceFinding>,
) {
    let target = nodes
        .iter()
        .filter(|n| n.group_name == group.name && n.metrics.test_lines == 0)
        .max_by_key(|n| n.metrics.code_lines)
        .or_else(|| {
            nodes
                .iter()
                .filter(|n| n.group_name == group.name)
                .max_by_key(|n| n.metrics.code_lines)
        })
        .map(|n| n.id.clone());

    if group.test_lines == 0 && group.code_lines >= 80 {
        findings.push(ImbalanceFinding {
            kind: ImbalanceKind::UntestedModule,
            severity: if group.code_lines >= 500 {
                Severity::Critical
            } else {
                Severity::Warning
            },
            target_node_id: target,
            title: format!("测试盲区模块组：{}", group.name),
            detail: format!("包含 {} 行生产代码但未检测到单元或集成测试", group.code_lines),
        });
    } else if group.code_lines >= 300 && group_test_ratio < 0.04 && tested_loc_ratio < 0.25 {
        let severity = if group.code_lines >= 2000
            && group_test_ratio < 0.025
            && tested_loc_ratio < 0.20
        {
            Severity::Critical
        } else {
            Severity::Warning
        };
        findings.push(ImbalanceFinding {
            kind: ImbalanceKind::UntestedModule,
            severity,
            target_node_id: target,
            title: format!("测试覆盖严重不足：{}", group.name),
            detail: format!(
                "包含 {} 行生产代码但仅关联 {} 行测试（测试占比 {:.1}%，被测代码覆盖面 {:.1}%）",
                group.code_lines,
                group.test_lines,
                group_test_ratio * 100.0,
                tested_loc_ratio * 100.0
            ),
        });
    }
}

pub fn gini_coefficient(values: &[f64]) -> f64 {
    let mut positive: Vec<f64> = values.iter().copied().filter(|&v| v >= 0.0).collect();
    let n = positive.len();
    if n <= 1 {
        return 0.0;
    }
    let sum: f64 = positive.iter().sum();
    if sum <= 1e-9 {
        return 0.0;
    }
    positive.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let n_f = n as f64;
    let weighted_sum: f64 = positive
        .iter()
        .enumerate()
        .map(|(idx, &val)| (2.0 * idx as f64 - n_f + 1.0) * val)
        .sum();
    (weighted_sum / (n_f * sum)).clamp(0.0, 1.0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::repo_graph::{NodeKind, NodeMetrics};
    use crate::domain::topology::MutualGroupPair;

    fn node_with_path(id: &str, group: &str, path: &str) -> GraphNode {
        GraphNode {
            id: id.to_string(),
            name: id.to_string(),
            qualified_name: id.to_string(),
            crate_name: "demo".to_string(),
            group_name: group.to_string(),
            relative_path: path.to_string(),
            kind: NodeKind::File,
            role: NodeRole::Core,
            parent_id: None,
            is_entry_or_wiring: false,
            cluster_members: Vec::new(),
            metrics: NodeMetrics {
                code_lines: 60,
                in_cycle: true,
                ..NodeMetrics::default()
            },
        }
    }

    fn complexity_node(
        id: &str,
        max_fn_lines: usize,
        max_fn_cx: usize,
        cx: usize,
        unsafe_count: usize,
    ) -> GraphNode {
        let mut node = node_with_path(id, "core", &format!("src/core/{id}.rs"));
        node.metrics.in_cycle = false;
        node.metrics.code_lines = max_fn_lines.max(40);
        node.metrics.max_fn_lines = max_fn_lines;
        node.metrics.max_fn_complexity = max_fn_cx;
        node.metrics.complexity_score = cx;
        node.metrics.unsafe_count = unsafe_count;
        node
    }

    #[test]
    fn gini_is_zero_for_equal_distribution_and_high_for_skewed() {
        let equal = vec![100.0, 100.0, 100.0, 100.0];
        assert!(gini_coefficient(&equal) < 1e-9);

        let skewed = vec![1000.0, 20.0, 20.0, 20.0];
        assert!(gini_coefficient(&skewed) > 0.65);
    }

    #[test]
    fn intra_module_cycle_receives_much_lighter_penalty_than_cross_module_cycle() {
        let intra_nodes = vec![
            node_with_path("a", "commands", "src/commands/branch/create.rs"),
            node_with_path("b", "commands", "src/commands/branch/mutate.rs"),
        ];
        let cross_nodes = vec![
            node_with_path("a", "domain", "src/domain/a.rs"),
            node_with_path("b", "app", "src/app/b.rs"),
        ];
        let topo = TopologySummary {
            cycles: vec![vec!["a".to_string(), "b".to_string()]],
            ..TopologySummary::default()
        };

        let mut intra_findings = Vec::new();
        let intra_score = score_coupling_dimension(&intra_nodes, &topo, &mut intra_findings);
        assert!(intra_score >= 95.0);
        assert_eq!(intra_findings[0].severity, Severity::Warning);

        let mut cross_findings = Vec::new();
        let cross_score = score_coupling_dimension(&cross_nodes, &topo, &mut cross_findings);
        assert!(cross_score < 40.0);
        assert_eq!(cross_findings[0].severity, Severity::Critical);
    }

    #[test]
    fn large_legacy_repo_complexity_does_not_floor_at_zero_and_responds_to_single_fix() {
        // 500 nodes with 142 hotspots (44 critical + 98 warning) and 16 unsafe clusters
        let mut nodes = Vec::with_capacity(500);
        for i in 0..342 {
            nodes.push(complexity_node(&format!("clean_{i}"), 45, 6, 15, 0));
        }
        for i in 0..98 {
            nodes.push(complexity_node(&format!("warn_{i}"), 130, 18, 55, 0));
        }
        for i in 0..44 {
            nodes.push(complexity_node(&format!("crit_{i}"), 220, 38, 120, 0));
        }
        for i in 0..16 {
            nodes.push(complexity_node(&format!("unsafe_{i}"), 80, 10, 30, 4));
        }

        let mut before_findings = Vec::new();
        let before_score = score_complexity_dimension(&nodes, &mut before_findings);
        assert!(
            before_score > 15.0 && before_score < 50.0,
            "expected non-zero gradient score for heavy legacy repo, got {before_score}"
        );
        assert_eq!(
            before_findings
                .iter()
                .filter(|f| f.kind == ImbalanceKind::ComplexityHotspot)
                .count(),
            142
        );
        assert_eq!(
            before_findings
                .iter()
                .filter(|f| f.kind == ImbalanceKind::UnsafeCluster)
                .count(),
            16
        );

        // Fix a single critical hotspot -> score must strictly increase (no floor saturation)
        let crit_idx = nodes.iter().position(|n| n.id == "crit_0").unwrap();
        nodes[crit_idx].metrics.max_fn_lines = 55;
        nodes[crit_idx].metrics.max_fn_complexity = 6;
        nodes[crit_idx].metrics.complexity_score = 20;

        let mut after_findings = Vec::new();
        let after_score = score_complexity_dimension(&nodes, &mut after_findings);
        assert!(
            after_score > before_score + 0.1,
            "fixing 1 critical hotspot should lift score visibly: {before_score} -> {after_score}"
        );
    }

    #[test]
    fn complexity_tail_penalty_flags_single_monster_and_branching_hotspots() {
        let mut nodes: Vec<GraphNode> = (0..499)
            .map(|i| complexity_node(&format!("clean_{i}"), 40, 5, 12, 0))
            .collect();
        nodes.push(complexity_node("monster", 350, 42, 130, 0));

        let mut findings = Vec::new();
        let score = score_complexity_dimension(&nodes, &mut findings);
        assert!(
            score < 90.0 && score > 60.0,
            "single extreme monster in large repo should remain visible without collapsing score: {score}"
        );

        // High per-function branching with short body should trigger ComplexityHotspot
        let branchy = vec![
            complexity_node("clean", 30, 4, 10, 0),
            complexity_node("dispatcher", 55, 32, 40, 0),
        ];
        let mut branch_findings = Vec::new();
        let branch_score = score_complexity_dimension(&branchy, &mut branch_findings);
        assert!(branch_score < 85.0);
        assert!(branch_findings
            .iter()
            .any(|f| f.kind == ImbalanceKind::ComplexityHotspot
                && f.target_node_id.as_deref() == Some("dispatcher")));

        // Declarative long builder (low per-fn complexity) should score higher than branched spaghetti of same length
        let declarative = vec![
            complexity_node("clean", 30, 4, 10, 0),
            complexity_node("builder", 130, 2, 12, 0),
        ];
        let spaghetti = vec![
            complexity_node("clean", 30, 4, 10, 0),
            complexity_node("spaghetti", 130, 32, 42, 0),
        ];
        let dec_score = score_complexity_dimension(&declarative, &mut Vec::new());
        let spa_score = score_complexity_dimension(&spaghetti, &mut Vec::new());
        assert!(
            dec_score > spa_score + 15.0,
            "declarative long fn ({dec_score}) should be penalized much lighter than branched fn ({spa_score})"
        );
    }

    #[test]
    fn large_repo_coupling_scales_without_zero_floor_and_rewards_incremental_fixes() {
        let mut nodes = Vec::with_capacity(200);
        for i in 0..200 {
            let group = format!("grp_{}", i % 20);
            let mut n = node_with_path(&format!("n_{i}"), &group, &format!("src/{group}/n_{i}.rs"));
            n.metrics.in_cycle = false;
            if i < 30 {
                n.metrics.fan_in = 6;
                n.metrics.fan_out = 16;
                n.metrics.instability = 16.0 / 22.0;
            }
            nodes.push(n);
        }

        let mutual_pairs: Vec<MutualGroupPair> = (0..15)
            .map(|i| MutualGroupPair {
                group_a: format!("grp_{i}"),
                group_b: format!("grp_{}", i + 1),
                a_to_b: 2,
                b_to_a: 2,
            })
            .collect();
        let mut topo = TopologySummary {
            mutual_group_pairs: mutual_pairs,
            layer_skip_edges: 120,
            ..TopologySummary::default()
        };

        let mut before_findings = Vec::new();
        let before = score_coupling_dimension(&nodes, &topo, &mut before_findings);
        assert!(
            before > 20.0 && before < 75.0,
            "large repo with 15 mutual pairs and 30 unstable nodes should not saturate at 0.0: {before}"
        );

        // Resolve 1 mutual pair -> strictly improves score
        topo.mutual_group_pairs.pop();
        let mut after_pair_findings = Vec::new();
        let after_pair = score_coupling_dimension(&nodes, &topo, &mut after_pair_findings);
        assert!(after_pair > before + 0.5, "{before} -> {after_pair}");

        // Stabilize 1 unstable foundation -> strictly improves score further
        nodes[0].metrics.fan_out = 1;
        nodes[0].metrics.instability = 1.0 / 7.0;
        let mut after_unstable_findings = Vec::new();
        let after_unstable = score_coupling_dimension(&nodes, &topo, &mut after_unstable_findings);
        assert!(
            after_unstable > after_pair,
            "{after_pair} -> {after_unstable}"
        );
    }

    #[test]
    fn sparse_test_coverage_in_large_group_scores_low_and_emits_finding() {
        let mut nodes = Vec::new();
        for i in 0..20 {
            let mut n = node_with_path(&format!("m_{i}"), "modules", &format!("src/modules/m_{i}.cpp"));
            n.metrics.in_cycle = false;
            n.metrics.code_lines = 500;
            n.metrics.test_lines = if i == 0 { 80 } else { 0 };
            nodes.push(n);
        }
        let groups = vec![GroupSummary {
            name: "modules".to_string(),
            node_count: 20,
            code_lines: 10_000,
            test_lines: 80,
            pub_items: 40,
            unsafe_count: 0,
            cycle_nodes: 0,
        }];
        let mut findings = Vec::new();
        let score = score_test_dimension(&nodes, &groups, 10_000, 80, &mut findings);
        assert!(score < 15.0, "expected low test score for 0.8% coverage, got {score}");
        assert!(findings
            .iter()
            .any(|f| f.kind == ImbalanceKind::UntestedModule && f.severity == Severity::Critical));
    }
}
