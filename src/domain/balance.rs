use crate::domain::repo_graph::{GraphNode, GroupSummary, NodeRole};
use crate::domain::topology::TopologySummary;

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
        fat_endpoints.sort_by(|a, b| b.metrics.code_lines.cmp(&a.metrics.code_lines));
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
    let mut penalty = 0.0;
    let total_nodes = nodes.len().max(1);
    let node_map: std::collections::HashMap<&str, &GraphNode> =
        nodes.iter().map(|n| (n.id.as_str(), n)).collect();

    let mut cross_cycle_nodes = 0usize;
    let mut intra_cycle_count = 0usize;
    for cycle in &topology.cycles {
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

    if cross_cycle_nodes > 0 {
        let cycle_ratio = (cross_cycle_nodes as f64 / total_nodes as f64).min(1.0);
        penalty += 25.0 + cycle_ratio * 55.0;
    }
    if intra_cycle_count > 0 {
        penalty += (intra_cycle_count as f64 * 3.0).min(12.0);
    }

    for pair in &topology.mutual_group_pairs {
        penalty += 8.0;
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

    for node in nodes {
        if node.role == NodeRole::Core && node.metrics.fan_in >= 3 && node.metrics.instability > 0.60
        {
            penalty += 8.0;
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

    let skip_ratio = topology.layer_skip_edges as f64 / (total_nodes as f64);
    penalty += (skip_ratio * 6.0).min(14.0);
    (100.0 - penalty).clamp(0.0, 100.0)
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
        let is_nested_mod_dir = !dir.is_empty() && dir != "src" && !dir.ends_with("/src");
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
    let mut penalty = 0.0;
    for node in nodes {
        if node.metrics.max_fn_lines > 90 {
            let excess = (node.metrics.max_fn_lines - 90) as f64 * 0.25;
            penalty += excess.min(20.0);
            findings.push(ImbalanceFinding {
                kind: ImbalanceKind::ComplexityHotspot,
                severity: if node.metrics.max_fn_lines > 160 {
                    Severity::Critical
                } else {
                    Severity::Warning
                },
                target_node_id: Some(node.id.clone()),
                title: format!("超长函数热点：{}", node.qualified_name),
                detail: format!(
                    "最大单函数达 {} 行，控制流分支复杂度 {}",
                    node.metrics.max_fn_lines, node.metrics.complexity_score
                ),
            });
        }
        if node.metrics.unsafe_count >= 2 {
            penalty += (node.metrics.unsafe_count as f64 * 4.0).min(18.0);
            findings.push(ImbalanceFinding {
                kind: ImbalanceKind::UnsafeCluster,
                severity: Severity::Warning,
                target_node_id: Some(node.id.clone()),
                title: format!("unsafe 集中区：{}", node.qualified_name),
                detail: format!(
                    "包含 {} 处 unsafe 块或签名，建议确认隔离边界",
                    node.metrics.unsafe_count
                ),
            });
        }
    }
    (100.0 - penalty).clamp(0.0, 100.0)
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
    let tested_groups = active_groups.iter().filter(|g| g.test_lines > 0).count();
    let group_coverage_balance = if active_groups.is_empty() {
        1.0
    } else {
        tested_groups as f64 / active_groups.len() as f64
    };

    for group in &active_groups {
        if group.test_lines == 0 && group.code_lines >= 80 {
            let target = nodes
                .iter()
                .filter(|n| n.group_name == group.name)
                .max_by_key(|n| n.metrics.code_lines)
                .map(|n| n.id.clone());
            findings.push(ImbalanceFinding {
                kind: ImbalanceKind::UntestedModule,
                severity: Severity::Warning,
                target_node_id: target,
                title: format!("测试盲区模块组：{}", group.name),
                detail: format!("包含 {} 行生产代码但未检测到单元或集成测试", group.code_lines),
            });
        }
    }

    let ratio_component = (overall_test_ratio / 0.18).min(1.0) * 55.0;
    let spread_component = group_coverage_balance * 45.0;
    (ratio_component + spread_component).clamp(0.0, 100.0)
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
}
