use std::collections::{BTreeMap, HashMap};

use crate::domain::balance::FN_LINES_WARNING_THRESHOLD;
use crate::domain::repo_graph::{
    ClusteredMember, DependencyEdge, EdgeKind, GraphNode, NodeKind, NodeMetrics, NodeRole,
};
use crate::domain::topology::{analyze_topology, TopologySummary};

const MAX_THIN_LOC: usize = 120;
const MAX_THIN_FN_LINES: usize = FN_LINES_WARNING_THRESHOLD;
const MAX_THIN_COMPLEXITY: usize = 25;
const INTERFACE_SEGMENTS: &[&str] = &[
    "apis",
    "api",
    "http",
    "cli",
    "commands",
    "handlers",
    "routes",
    "controllers",
    "view",
    "interfaces",
    "rpc",
    "grpc",
    "tui",
];

pub fn classify_node_roles(nodes: &mut [GraphNode], edges: &[DependencyEdge]) {
    if nodes.is_empty() {
        return;
    }

    let id_to_idx: HashMap<String, usize> = nodes
        .iter()
        .enumerate()
        .map(|(i, n)| (n.id.clone(), i))
        .collect();

    let is_wiring: Vec<bool> = nodes.iter().map(is_wiring_node).collect();
    let business_fan_in = compute_business_fan_in(nodes.len(), edges, &id_to_idx, &is_wiring);
    let thin_leaf_dirs = detect_structural_thin_leaf_dirs(nodes, &is_wiring, &business_fan_in);

    for (idx, node) in nodes.iter_mut().enumerate() {
        if is_wiring[idx] {
            node.role = NodeRole::Wiring;
            continue;
        }
        let dir_key = (node.crate_name.clone(), parent_dir(&node.relative_path));
        let is_interface_leaf = business_fan_in[idx] == 0
            && (thin_leaf_dirs.contains(&dir_key) || has_interface_segment(&node.relative_path));

        if is_interface_leaf {
            if is_healthy_thin_endpoint(node) {
                node.role = NodeRole::ThinEndpoint;
            } else {
                node.role = NodeRole::FatEndpoint;
            }
        } else {
            node.role = NodeRole::Core;
        }
    }
}

pub fn build_folded_graph(
    nodes: &[GraphNode],
    edges: &[DependencyEdge],
) -> (Vec<GraphNode>, Vec<DependencyEdge>, TopologySummary) {
    let mut thin_buckets: BTreeMap<(String, String), Vec<&GraphNode>> = BTreeMap::new();
    for node in nodes {
        if node.role == NodeRole::ThinEndpoint {
            let key = (node.crate_name.clone(), parent_dir(&node.relative_path));
            thin_buckets.entry(key).or_default().push(node);
        }
    }

    let mut id_remap: HashMap<String, String> = HashMap::new();
    let mut folded_nodes: Vec<GraphNode> = Vec::with_capacity(nodes.len());

    // Emit clusters for directories with >= 2 thin endpoints
    for ((crate_name, dir), mut members) in thin_buckets {
        if members.len() < 2 {
            continue;
        }
        members.sort_by(|a, b| a.id.cmp(&b.id));
        let cluster = create_endpoint_cluster(&crate_name, &dir, &members);
        for m in &members {
            id_remap.insert(m.id.clone(), cluster.id.clone());
        }
        folded_nodes.push(cluster);
    }

    // Retain all non-clustered nodes
    for node in nodes {
        if !id_remap.contains_key(&node.id) {
            id_remap.insert(node.id.clone(), node.id.clone());
            folded_nodes.push(node.clone());
        }
    }
    folded_nodes.sort_by(|a, b| a.id.cmp(&b.id));

    let mut folded_edges = remap_and_dedup_edges(edges, &id_remap);
    let topology = analyze_topology(&mut folded_nodes, &mut folded_edges);
    (folded_nodes, folded_edges, topology)
}

fn is_wiring_node(node: &GraphNode) -> bool {
    if node.is_entry_or_wiring {
        return true;
    }
    let file_name = node.relative_path.rsplit('/').next().unwrap_or("");
    matches!(
        file_name,
        "mod.rs"
            | "lib.rs"
            | "main.rs"
            | "router.rs"
            | "main.cpp"
            | "main.cc"
            | "main.cxx"
            | "main.c"
            | "dllmain.cpp"
    ) && node.metrics.code_lines <= 60
        && node.metrics.fn_count <= 2
}

fn compute_business_fan_in(
    n: usize,
    edges: &[DependencyEdge],
    id_to_idx: &HashMap<String, usize>,
    is_wiring: &[bool],
) -> Vec<usize> {
    let mut fan_in = vec![0usize; n];
    for e in edges {
        if let (Some(&u), Some(&v)) = (id_to_idx.get(&e.from_id), id_to_idx.get(&e.to_id)) {
            if u != v && !is_wiring[u] {
                fan_in[v] += 1;
            }
        }
    }
    fan_in
}

fn detect_structural_thin_leaf_dirs(
    nodes: &[GraphNode],
    is_wiring: &[bool],
    business_fan_in: &[usize],
) -> std::collections::HashSet<(String, String)> {
    let mut locs_by_dir: HashMap<(String, String), Vec<usize>> = HashMap::new();
    for (idx, node) in nodes.iter().enumerate() {
        if !is_wiring[idx] && business_fan_in[idx] == 0 {
            let key = (node.crate_name.clone(), parent_dir(&node.relative_path));
            locs_by_dir
                .entry(key)
                .or_default()
                .push(node.metrics.code_lines);
        }
    }

    let mut result = std::collections::HashSet::new();
    for (key, mut locs) in locs_by_dir {
        if locs.len() >= 3 {
            locs.sort_unstable();
            let median = locs[locs.len() / 2];
            if median <= 80 {
                result.insert(key);
            }
        }
    }
    result
}

fn has_interface_segment(relative_path: &str) -> bool {
    let dir = parent_dir(relative_path);
    dir.split('/').any(|seg| {
        let lower = seg.to_ascii_lowercase();
        INTERFACE_SEGMENTS.iter().any(|&kw| lower == kw)
    })
}

fn is_healthy_thin_endpoint(node: &GraphNode) -> bool {
    let m = &node.metrics;
    m.code_lines <= MAX_THIN_LOC
        && m.max_fn_lines <= MAX_THIN_FN_LINES
        && m.complexity_score <= MAX_THIN_COMPLEXITY
        && m.unsafe_count == 0
        && !m.in_cycle
}

fn parent_dir(relative_path: &str) -> String {
    match relative_path.rsplit_once('/') {
        Some((dir, _)) => dir.to_string(),
        None => String::new(),
    }
}

fn create_endpoint_cluster(
    crate_name: &str,
    dir: &str,
    members: &[&GraphNode],
) -> GraphNode {
    let first = members[0];
    let dir_leaf = dir.rsplit('/').next().filter(|s| !s.is_empty()).unwrap_or(crate_name);
    let mod_prefix = dir
        .strip_prefix("src/")
        .or_else(|| dir.strip_prefix("include/"))
        .or_else(|| dir.strip_prefix("inc/"))
        .or_else(|| dir.strip_prefix("lib/"))
        .unwrap_or(dir)
        .replace('/', "::");
    let crate_ident = crate_name.replace('-', "_");
    let cluster_id = if mod_prefix.is_empty() {
        format!("{crate_ident}::[endpoints]")
    } else {
        format!("{crate_ident}::{mod_prefix}::[endpoints]")
    };
    let qualified = if mod_prefix.is_empty() {
        format!("{crate_ident} (×{} 接口)", members.len())
    } else {
        format!("{crate_ident}::{mod_prefix} (×{} 接口)", members.len())
    };

    let cluster_members: Vec<ClusteredMember> = members
        .iter()
        .map(|m| ClusteredMember {
            id: m.id.clone(),
            name: m.name.clone(),
            relative_path: m.relative_path.clone(),
            code_lines: m.metrics.code_lines,
            max_fn_lines: m.metrics.max_fn_lines,
            test_lines: m.metrics.test_lines,
        })
        .collect();

    let metrics = NodeMetrics {
        code_lines: members.iter().map(|m| m.metrics.code_lines).sum(),
        comment_lines: members.iter().map(|m| m.metrics.comment_lines).sum(),
        test_lines: members.iter().map(|m| m.metrics.test_lines).sum(),
        pub_items: members.iter().map(|m| m.metrics.pub_items).sum(),
        private_items: members.iter().map(|m| m.metrics.private_items).sum(),
        fn_count: members.iter().map(|m| m.metrics.fn_count).sum(),
        max_fn_lines: members
            .iter()
            .map(|m| m.metrics.max_fn_lines)
            .max()
            .unwrap_or(0),
        max_fn_complexity: members
            .iter()
            .map(|m| m.metrics.max_fn_complexity)
            .max()
            .unwrap_or(0),
        complexity_score: members
            .iter()
            .map(|m| m.metrics.complexity_score)
            .max()
            .unwrap_or(0),
        unsafe_count: 0,
        test_fn_count: members.iter().map(|m| m.metrics.test_fn_count).sum(),
        ..NodeMetrics::default()
    };

    GraphNode {
        id: cluster_id,
        name: format!("{dir_leaf} (×{})", members.len()),
        qualified_name: qualified,
        crate_name: crate_name.to_string(),
        group_name: first.group_name.clone(),
        relative_path: dir.to_string(),
        kind: NodeKind::Module,
        role: NodeRole::EndpointCluster,
        parent_id: first.parent_id.clone(),
        is_entry_or_wiring: false,
        cluster_members,
        metrics,
    }
}

fn remap_and_dedup_edges(
    edges: &[DependencyEdge],
    id_remap: &HashMap<String, String>,
) -> Vec<DependencyEdge> {
    let mut merged: BTreeMap<(String, String), (usize, EdgeKind)> = BTreeMap::new();
    for e in edges {
        let Some(from_id) = id_remap.get(&e.from_id) else {
            continue;
        };
        let Some(to_id) = id_remap.get(&e.to_id) else {
            continue;
        };
        if from_id == to_id {
            continue;
        }
        merged
            .entry((from_id.clone(), to_id.clone()))
            .or_insert((0, e.kind))
            .0 += e.weight;
    }

    merged
        .into_iter()
        .map(|((from_id, to_id), (weight, kind))| DependencyEdge {
            from_id,
            to_id,
            weight,
            kind,
            is_cycle: false,
            layer_delta: 0,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_node(id: &str, path: &str, group: &str, loc: usize, max_fn: usize) -> GraphNode {
        GraphNode {
            id: id.to_string(),
            name: id.to_string(),
            qualified_name: id.to_string(),
            crate_name: "app".to_string(),
            group_name: group.to_string(),
            relative_path: path.to_string(),
            kind: NodeKind::File,
            role: NodeRole::Core,
            parent_id: None,
            is_entry_or_wiring: false,
            cluster_members: Vec::new(),
            metrics: NodeMetrics {
                code_lines: loc,
                max_fn_lines: max_fn,
                ..NodeMetrics::default()
            },
        }
    }

    #[test]
    fn classifies_thin_vs_fat_endpoints_and_folds_only_thin_siblings() {
        let mut nodes = vec![
            make_node("app::domain", "src/domain/model.rs", "domain", 200, 30),
            make_node("app::apis::a", "src/apis/a.rs", "apis", 30, 20),
            make_node("app::apis::b", "src/apis/b.rs", "apis", 28, 18),
            make_node("app::apis::c", "src/apis/c.rs", "apis", 35, 22),
            make_node("app::apis::fat", "src/apis/fat.rs", "apis", 240, 120),
        ];
        let edges = vec![
            DependencyEdge {
                from_id: "app::apis::a".to_string(),
                to_id: "app::domain".to_string(),
                weight: 1,
                kind: EdgeKind::ModuleUse,
                is_cycle: false,
                layer_delta: 1,
            },
            DependencyEdge {
                from_id: "app::apis::fat".to_string(),
                to_id: "app::domain".to_string(),
                weight: 1,
                kind: EdgeKind::ModuleUse,
                is_cycle: false,
                layer_delta: 1,
            },
        ];

        classify_node_roles(&mut nodes, &edges);
        assert_eq!(nodes[0].role, NodeRole::Core);
        assert_eq!(nodes[1].role, NodeRole::ThinEndpoint);
        assert_eq!(nodes[2].role, NodeRole::ThinEndpoint);
        assert_eq!(nodes[3].role, NodeRole::ThinEndpoint);
        assert_eq!(nodes[4].role, NodeRole::FatEndpoint);

        let (folded, _, _) = build_folded_graph(&nodes, &edges);
        assert_eq!(folded.len(), 3); // domain + 1 cluster + 1 fat endpoint
        assert!(folded
            .iter()
            .any(|n| n.role == NodeRole::EndpointCluster && n.cluster_members.len() == 3));
        assert!(folded.iter().any(|n| n.role == NodeRole::FatEndpoint));
    }
}
