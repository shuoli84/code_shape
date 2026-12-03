use std::collections::{BTreeMap, HashMap, HashSet};

use crate::domain::repo_graph::{DependencyEdge, GraphNode};

#[derive(Debug, Clone)]
pub struct MutualGroupPair {
    pub group_a: String,
    pub group_b: String,
    pub a_to_b: usize,
    pub b_to_a: usize,
}

#[derive(Debug, Clone, Default)]
pub struct TopologySummary {
    pub max_depth_layer: usize,
    pub cycles: Vec<Vec<String>>,
    pub layer_skip_edges: usize,
    pub cycle_edges: usize,
    pub mutual_group_pairs: Vec<MutualGroupPair>,
}

pub fn analyze_topology(nodes: &mut [GraphNode], edges: &mut [DependencyEdge]) -> TopologySummary {
    let n = nodes.len();
    if n == 0 {
        return TopologySummary::default();
    }

    let id_to_idx: HashMap<String, usize> = nodes
        .iter()
        .enumerate()
        .map(|(idx, node)| (node.id.clone(), idx))
        .collect();

    let (adj, fan_in, fan_out) = build_adjacency(n, edges, &id_to_idx);
    let sccs = tarjan_scc(n, &adj);
    let (node_scc, in_cycle, cycles) = classify_sccs(nodes, &sccs);
    let max_depth_layer =
        assign_node_layers(nodes, &adj, &sccs, &node_scc, &in_cycle, &fan_in, &fan_out);
    let (cycle_edges, layer_skip_edges) =
        annotate_edges(nodes, edges, &id_to_idx, &node_scc, &in_cycle);
    let mutual_group_pairs = detect_mutual_group_pairs(nodes, edges, &id_to_idx);

    TopologySummary {
        max_depth_layer,
        cycles,
        layer_skip_edges,
        cycle_edges,
        mutual_group_pairs,
    }
}

fn detect_mutual_group_pairs(
    nodes: &[GraphNode],
    edges: &[DependencyEdge],
    id_to_idx: &HashMap<String, usize>,
) -> Vec<MutualGroupPair> {
    let mut directed: BTreeMap<(String, String), usize> = BTreeMap::new();
    for edge in edges {
        let (Some(&u), Some(&v)) = (id_to_idx.get(&edge.from_id), id_to_idx.get(&edge.to_id))
        else {
            continue;
        };
        if u == v || nodes[u].is_entry_or_wiring || nodes[v].is_entry_or_wiring {
            continue;
        }
        let ga = &nodes[u].group_name;
        let gb = &nodes[v].group_name;
        if ga != gb {
            *directed.entry((ga.clone(), gb.clone())).or_insert(0) += 1;
        }
    }

    let mut pairs = Vec::new();
    for ((a, b), &a_to_b) in &directed {
        if a < b {
            if let Some(&b_to_a) = directed.get(&(b.clone(), a.clone())) {
                if a_to_b >= 3 && b_to_a >= 3 {
                    pairs.push(MutualGroupPair {
                        group_a: a.clone(),
                        group_b: b.clone(),
                        a_to_b,
                        b_to_a,
                    });
                }
            }
        }
    }
    pairs.sort_by(|x, y| (y.a_to_b + y.b_to_a).cmp(&(x.a_to_b + x.b_to_a)));
    pairs
}

fn build_adjacency(
    n: usize,
    edges: &[DependencyEdge],
    id_to_idx: &HashMap<String, usize>,
) -> (Vec<Vec<usize>>, Vec<usize>, Vec<usize>) {
    let mut adj: Vec<Vec<usize>> = vec![Vec::new(); n];
    let mut fan_in = vec![0usize; n];
    let mut fan_out = vec![0usize; n];

    for edge in edges {
        if let (Some(&u), Some(&v)) = (id_to_idx.get(&edge.from_id), id_to_idx.get(&edge.to_id)) {
            if u != v && !adj[u].contains(&v) {
                adj[u].push(v);
                fan_out[u] += 1;
                fan_in[v] += 1;
            }
        }
    }
    (adj, fan_in, fan_out)
}

fn classify_sccs(
    nodes: &[GraphNode],
    sccs: &[Vec<usize>],
) -> (Vec<usize>, Vec<bool>, Vec<Vec<String>>) {
    let mut node_scc = vec![0usize; nodes.len()];
    let mut in_cycle = vec![false; nodes.len()];
    let mut cycles = Vec::new();

    for (scc_idx, comp) in sccs.iter().enumerate() {
        let cyclic = comp.len() > 1;
        if cyclic {
            let mut cycle_ids: Vec<String> = comp.iter().map(|&idx| nodes[idx].id.clone()).collect();
            cycle_ids.sort();
            cycles.push(cycle_ids);
        }
        for &idx in comp {
            node_scc[idx] = scc_idx;
            if cyclic {
                in_cycle[idx] = true;
            }
        }
    }
    cycles.sort();
    (node_scc, in_cycle, cycles)
}

fn assign_node_layers(
    nodes: &mut [GraphNode],
    adj: &[Vec<usize>],
    sccs: &[Vec<usize>],
    node_scc: &[usize],
    in_cycle: &[bool],
    fan_in: &[usize],
    fan_out: &[usize],
) -> usize {
    let scc_count = sccs.len();
    let mut scc_deps: Vec<HashSet<usize>> = vec![HashSet::new(); scc_count];
    for (u, neighbors) in adj.iter().enumerate() {
        for &v in neighbors {
            let (su, sv) = (node_scc[u], node_scc[v]);
            if su != sv {
                scc_deps[su].insert(sv);
            }
        }
    }

    let mut memo: Vec<Option<usize>> = vec![None; scc_count];
    let mut max_depth_layer = 0usize;

    for idx in 0..nodes.len() {
        let layer = compute_scc_layer(node_scc[idx], &scc_deps, &mut memo);
        max_depth_layer = max_depth_layer.max(layer);
        let (fi, fo) = (fan_in[idx], fan_out[idx]);
        let instability = if fi + fo == 0 {
            0.0
        } else {
            fo as f64 / (fi + fo) as f64
        };
        nodes[idx].metrics.fan_in = fi;
        nodes[idx].metrics.fan_out = fo;
        nodes[idx].metrics.instability = instability;
        nodes[idx].metrics.depth_layer = layer;
        nodes[idx].metrics.in_cycle = in_cycle[idx];
    }
    max_depth_layer
}

fn compute_scc_layer(
    scc_id: usize,
    scc_deps: &[HashSet<usize>],
    memo: &mut [Option<usize>],
) -> usize {
    if let Some(cached) = memo[scc_id] {
        return cached;
    }
    let depth = scc_deps[scc_id]
        .iter()
        .map(|&dep| compute_scc_layer(dep, scc_deps, memo) + 1)
        .max()
        .unwrap_or(0);
    memo[scc_id] = Some(depth);
    depth
}

fn annotate_edges(
    nodes: &[GraphNode],
    edges: &mut [DependencyEdge],
    id_to_idx: &HashMap<String, usize>,
    node_scc: &[usize],
    in_cycle: &[bool],
) -> (usize, usize) {
    let mut cycle_edges = 0usize;
    let mut layer_skip_edges = 0usize;
    for edge in edges.iter_mut() {
        if let (Some(&u), Some(&v)) = (id_to_idx.get(&edge.from_id), id_to_idx.get(&edge.to_id)) {
            edge.is_cycle = u != v && node_scc[u] == node_scc[v] && in_cycle[u];
            edge.layer_delta =
                nodes[u].metrics.depth_layer as isize - nodes[v].metrics.depth_layer as isize;
            if edge.is_cycle {
                cycle_edges += 1;
            } else if edge.layer_delta > 1 {
                layer_skip_edges += 1;
            }
        }
    }
    (cycle_edges, layer_skip_edges)
}

fn tarjan_scc(n: usize, adj: &[Vec<usize>]) -> Vec<Vec<usize>> {
    struct TarjanState {
        index: usize,
        indices: Vec<Option<usize>>,
        lowlink: Vec<usize>,
        on_stack: Vec<bool>,
        stack: Vec<usize>,
        sccs: Vec<Vec<usize>>,
    }

    fn strongconnect(v: usize, adj: &[Vec<usize>], state: &mut TarjanState) {
        state.indices[v] = Some(state.index);
        state.lowlink[v] = state.index;
        state.index += 1;
        state.stack.push(v);
        state.on_stack[v] = true;

        for &w in &adj[v] {
            if state.indices[w].is_none() {
                strongconnect(w, adj, state);
                state.lowlink[v] = state.lowlink[v].min(state.lowlink[w]);
            } else if state.on_stack[w] {
                state.lowlink[v] = state.lowlink[v].min(state.indices[w].unwrap_or(0));
            }
        }

        if Some(state.lowlink[v]) == state.indices[v] {
            let mut component = Vec::new();
            while let Some(w) = state.stack.pop() {
                state.on_stack[w] = false;
                component.push(w);
                if w == v {
                    break;
                }
            }
            state.sccs.push(component);
        }
    }

    let mut state = TarjanState {
        index: 0,
        indices: vec![None; n],
        lowlink: vec![0; n],
        on_stack: vec![false; n],
        stack: Vec::new(),
        sccs: Vec::new(),
    };
    for v in 0..n {
        if state.indices[v].is_none() {
            strongconnect(v, adj, &mut state);
        }
    }
    state.sccs
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::repo_graph::{EdgeKind, NodeKind, NodeMetrics, NodeRole};

    fn make_node(id: &str) -> GraphNode {
        GraphNode {
            id: id.to_string(),
            name: id.to_string(),
            qualified_name: id.to_string(),
            crate_name: "demo".to_string(),
            group_name: "demo".to_string(),
            relative_path: format!("src/{id}.rs"),
            kind: NodeKind::File,
            role: NodeRole::Core,
            parent_id: None,
            is_entry_or_wiring: false,
            cluster_members: Vec::new(),
            metrics: NodeMetrics::default(),
        }
    }

    fn make_edge(from: &str, to: &str) -> DependencyEdge {
        DependencyEdge {
            from_id: from.to_string(),
            to_id: to.to_string(),
            weight: 1,
            kind: EdgeKind::ModuleUse,
            is_cycle: false,
            layer_delta: 0,
        }
    }

    #[test]
    fn layered_dag_assigns_foundation_zero_and_increments_upward() {
        let mut nodes = vec![make_node("domain"), make_node("app"), make_node("view")];
        let mut edges = vec![make_edge("view", "app"), make_edge("app", "domain")];

        let summary = analyze_topology(&mut nodes, &mut edges);
        assert!(summary.cycles.is_empty());
        assert_eq!(summary.max_depth_layer, 2);
        assert_eq!(nodes[0].metrics.depth_layer, 0);
        assert_eq!(nodes[1].metrics.depth_layer, 1);
        assert_eq!(nodes[2].metrics.depth_layer, 2);
    }

    #[test]
    fn cyclic_dependencies_are_detected_by_tarjan_scc() {
        let mut nodes = vec![make_node("a"), make_node("b"), make_node("base")];
        let mut edges = vec![
            make_edge("a", "b"),
            make_edge("b", "a"),
            make_edge("b", "base"),
        ];

        let summary = analyze_topology(&mut nodes, &mut edges);
        assert_eq!(summary.cycles.len(), 1);
        assert_eq!(summary.cycle_edges, 2);
    }
}
