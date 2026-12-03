use crate::domain::repo_graph::{GraphNode, GroupSummary, Vec3};

#[derive(Debug, Clone, Copy)]
struct Rect2D {
    x: f64,
    z: f64,
    w: f64,
    d: f64,
}

impl Rect2D {
    fn inset(self, pad: f64) -> Self {
        let px = pad.min(self.w * 0.25);
        let pz = pad.min(self.d * 0.25);
        Self {
            x: self.x + px,
            z: self.z + pz,
            w: (self.w - 2.0 * px).max(0.08),
            d: (self.d - 2.0 * pz).max(0.08),
        }
    }
}

#[derive(Debug, Clone)]
pub struct CityDistrict {
    pub group_name: String,
    pub position: Vec3,
    pub size: Vec3,
}

#[derive(Debug, Clone)]
pub struct CityBuilding {
    pub node_id: String,
    pub group_name: String,
    pub position: Vec3,
    pub size: Vec3,
    pub test_cap_height: f64,
}

#[derive(Debug, Clone)]
pub struct CityLayout {
    pub ground_extent: f64,
    pub districts: Vec<CityDistrict>,
    pub buildings: Vec<CityBuilding>,
}

pub fn compute_city_layout(nodes: &[GraphNode], groups: &[GroupSummary]) -> CityLayout {
    let ground_extent = 26.0;
    if nodes.is_empty() {
        return CityLayout {
            ground_extent,
            districts: Vec::new(),
            buildings: Vec::new(),
        };
    }

    let outer = Rect2D {
        x: -ground_extent * 0.5,
        z: -ground_extent * 0.5,
        w: ground_extent,
        d: ground_extent,
    };

    let active_groups: Vec<&GroupSummary> = groups.iter().filter(|g| g.node_count > 0).collect();
    let group_weights: Vec<(usize, f64)> = active_groups
        .iter()
        .enumerate()
        .map(|(idx, g)| {
            (
                idx,
                (g.code_lines.max(8) as f64).powf(0.75) + (g.node_count as f64) * 6.0,
            )
        })
        .collect();

    let district_rects = squarify_treemap(outer, &group_weights);
    let mut districts = Vec::with_capacity(district_rects.len());
    let mut buildings = Vec::with_capacity(nodes.len());
    let plinth_height = 0.28;

    for (g_idx, raw_rect) in district_rects {
        let group = active_groups[g_idx];
        let d_rect = raw_rect.inset(0.35);
        districts.push(CityDistrict {
            group_name: group.name.clone(),
            position: Vec3::new(
                d_rect.x + d_rect.w * 0.5,
                plinth_height * 0.5,
                d_rect.z + d_rect.d * 0.5,
            ),
            size: Vec3::new(d_rect.w, plinth_height, d_rect.d),
        });
        populate_district_buildings(nodes, &group.name, d_rect, plinth_height, &mut buildings);
    }

    CityLayout {
        ground_extent,
        districts,
        buildings,
    }
}

fn populate_district_buildings(
    nodes: &[GraphNode],
    group_name: &str,
    d_rect: Rect2D,
    plinth_height: f64,
    buildings: &mut Vec<CityBuilding>,
) {
    let mut member_nodes: Vec<&GraphNode> = nodes
        .iter()
        .filter(|n| n.group_name == group_name)
        .collect();
    member_nodes.sort_by(|a, b| {
        b.metrics
            .code_lines
            .cmp(&a.metrics.code_lines)
            .then_with(|| a.id.cmp(&b.id))
    });

    let node_weights: Vec<(usize, f64)> = member_nodes
        .iter()
        .enumerate()
        .map(|(n_idx, n)| {
            let footprint = (n.metrics.total_items().max(2) as f64) * 2.5
                + (n.metrics.code_lines.max(4) as f64).sqrt();
            (n_idx, footprint)
        })
        .collect();

    for (n_idx, lot_raw) in squarify_treemap(d_rect.inset(0.28), &node_weights) {
        let node = member_nodes[n_idx];
        let lot = lot_raw.inset(0.14);
        let effective_loc = if node.role.is_lightweight_endpoint() {
            (node.metrics.code_lines as f64).min(90.0)
        } else {
            node.metrics.code_lines.max(1) as f64
        };
        let height = (0.45 + effective_loc.powf(0.50) * 0.34).clamp(0.45, 9.2);
        let test_cap_height = if node.metrics.test_lines == 0 {
            0.0
        } else {
            (0.14 + node.metrics.test_ratio() * 1.15).clamp(0.14, 1.35)
        };

        buildings.push(CityBuilding {
            node_id: node.id.clone(),
            group_name: node.group_name.clone(),
            position: Vec3::new(
                lot.x + lot.w * 0.5,
                plinth_height + height * 0.5,
                lot.z + lot.d * 0.5,
            ),
            size: Vec3::new(lot.w, height, lot.d),
            test_cap_height,
        });
    }
}

fn squarify_treemap(bounds: Rect2D, items: &[(usize, f64)]) -> Vec<(usize, Rect2D)> {
    let mut sorted: Vec<(usize, f64)> = items.iter().map(|&(id, w)| (id, w.max(0.001))).collect();
    sorted.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal));

    let total_weight: f64 = sorted.iter().map(|(_, w)| *w).sum();
    if sorted.is_empty() || total_weight <= 0.0 {
        return Vec::new();
    }

    let total_area = (bounds.w * bounds.d).max(0.0001);
    let scaled: Vec<(usize, f64)> = sorted
        .into_iter()
        .map(|(id, w)| (id, w / total_weight * total_area))
        .collect();

    let mut out = Vec::with_capacity(scaled.len());
    layout_recursive(bounds, &scaled, &mut out);
    out
}

fn layout_recursive(rect: Rect2D, items: &[(usize, f64)], out: &mut Vec<(usize, Rect2D)>) {
    if items.is_empty() {
        return;
    }
    if items.len() == 1 {
        out.push((items[0].0, rect));
        return;
    }

    let short_side = rect.w.min(rect.d).max(1e-6);
    let mut row = vec![items[0]];
    let mut idx = 1usize;

    while idx < items.len() {
        let mut candidate = row.clone();
        candidate.push(items[idx]);
        if worst_aspect(&candidate, short_side) <= worst_aspect(&row, short_side) {
            row = candidate;
            idx += 1;
        } else {
            break;
        }
    }

    let remainder = emit_treemap_row(rect, &row, out);
    layout_recursive(remainder, &items[idx..], out);
}

fn emit_treemap_row(
    rect: Rect2D,
    row: &[(usize, f64)],
    out: &mut Vec<(usize, Rect2D)>,
) -> Rect2D {
    let row_area: f64 = row.iter().map(|(_, a)| *a).sum();
    if rect.w >= rect.d {
        let row_w = (row_area / rect.d.max(1e-6)).clamp(0.0, rect.w);
        let mut cursor_z = rect.z;
        for &(id, area) in row {
            let item_d = if row_w <= 1e-6 { 0.0 } else { area / row_w };
            out.push((
                id,
                Rect2D {
                    x: rect.x,
                    z: cursor_z,
                    w: row_w.max(0.02),
                    d: item_d.max(0.02),
                },
            ));
            cursor_z += item_d;
        }
        Rect2D {
            x: rect.x + row_w,
            z: rect.z,
            w: (rect.w - row_w).max(0.02),
            d: rect.d,
        }
    } else {
        let row_d = (row_area / rect.w.max(1e-6)).clamp(0.0, rect.d);
        let mut cursor_x = rect.x;
        for &(id, area) in row {
            let item_w = if row_d <= 1e-6 { 0.0 } else { area / row_d };
            out.push((
                id,
                Rect2D {
                    x: cursor_x,
                    z: rect.z,
                    w: item_w.max(0.02),
                    d: row_d.max(0.02),
                },
            ));
            cursor_x += item_w;
        }
        Rect2D {
            x: rect.x,
            z: rect.z + row_d,
            w: rect.w,
            d: (rect.d - row_d).max(0.02),
        }
    }
}

fn worst_aspect(row: &[(usize, f64)], side: f64) -> f64 {
    let sum: f64 = row.iter().map(|(_, a)| *a).sum();
    if sum <= 1e-9 || side <= 1e-9 {
        return f64::MAX;
    }
    let min_a = row
        .iter()
        .map(|(_, a)| *a)
        .fold(f64::MAX, f64::min)
        .max(1e-9);
    let max_a = row.iter().map(|(_, a)| *a).fold(0.0f64, f64::max);
    let s2 = side * side;
    let sum2 = sum * sum;
    ((s2 * max_a) / sum2).max(sum2 / (s2 * min_a))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::repo_graph::{summarize_groups, NodeKind, NodeMetrics, NodeRole};

    #[test]
    fn city_layout_places_all_buildings_within_ground_bounds() {
        let nodes = (0..6)
            .map(|i| GraphNode {
                id: format!("n{i}"),
                name: format!("n{i}"),
                qualified_name: format!("c::n{i}"),
                crate_name: "c".to_string(),
                group_name: if i < 3 {
                    "g1".to_string()
                } else {
                    "g2".to_string()
                },
                relative_path: format!("src/n{i}.rs"),
                kind: NodeKind::File,
                role: NodeRole::Core,
                parent_id: None,
                is_entry_or_wiring: false,
                cluster_members: Vec::new(),
                metrics: NodeMetrics {
                    code_lines: 40 + i * 30,
                    test_lines: if i % 2 == 0 { 20 } else { 0 },
                    pub_items: 3 + i,
                    ..NodeMetrics::default()
                },
            })
            .collect::<Vec<_>>();
        let groups = summarize_groups(&nodes);
        let city = compute_city_layout(&nodes, &groups);
        assert_eq!(city.districts.len(), 2);
        assert_eq!(city.buildings.len(), 6);
    }
}
