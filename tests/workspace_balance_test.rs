use std::fs;
use std::path::Path;
use std::sync::Arc;

use tempfile::TempDir;

use code_shape::application::analyze_repo::AnalyzeRepoUseCase;
use code_shape::application::compare_repos::CompareReposUseCase;
use code_shape::application::ports::{ImageFormat, MetricLens, ThemeId};
use code_shape::application::render_diagrams::{RenderBatchRequest, RenderDiagramsUseCase};
use code_shape::application::report_dto::StructuredReportDto;
use code_shape::domain::balance::ImbalanceKind;
use code_shape::domain::repo_graph::{NodeRole, ShapeMode};
use code_shape::infrastructure::cargo_scanner::CargoRepoScanner;
use code_shape::infrastructure::svg_renderer::ResvgDiagramRenderer;

fn write_file(root: &Path, rel: &str, content: &str) {
    let full = root.join(rel);
    if let Some(parent) = full.parent() {
        fs::create_dir_all(parent).expect("create parent dirs");
    }
    fs::write(full, content).expect("write fixture file");
}

#[test]
fn balanced_multi_crate_workspace_scores_high_and_supports_subcrate_scoping() {
    let dir = TempDir::new().expect("tempdir");
    let root = dir.path();

    write_file(
        root,
        "Cargo.toml",
        r#"[workspace]
members = ["crates/domain_core", "crates/app_service", "crates/cli_entry"]
resolver = "2"
"#,
    );

    write_file(
        root,
        "crates/domain_core/Cargo.toml",
        r#"[package]
name = "domain_core"
version = "0.1.0"
edition = "2021"
"#,
    );
    write_file(
        root,
        "crates/domain_core/src/lib.rs",
        r#"pub mod order;
pub mod pricing;
"#,
    );
    write_file(
        root,
        "crates/domain_core/src/order.rs",
        r#"pub struct Order {
    pub id: u64,
    pub amount: u64,
}

impl Order {
    pub fn is_valid(&self) -> bool {
        self.amount > 0 && self.id > 0
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn valid_order() {
        assert!(Order { id: 1, amount: 100 }.is_valid());
    }
}
"#,
    );
    write_file(
        root,
        "crates/domain_core/src/pricing.rs",
        r#"use crate::order::Order;

pub fn discounted(order: &Order, rate: u64) -> u64 {
    if rate >= 100 { 0 } else { order.amount * (100 - rate) / 100 }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn discount_works() {
        let o = Order { id: 1, amount: 200 };
        assert_eq!(discounted(&o, 10), 180);
    }
}
"#,
    );

    write_file(
        root,
        "crates/app_service/Cargo.toml",
        r#"[package]
name = "app_service"
version = "0.1.0"
edition = "2021"

[dependencies]
domain_core = { path = "../domain_core" }
"#,
    );
    write_file(
        root,
        "crates/app_service/src/lib.rs",
        r#"use domain_core::{order::Order, pricing::discounted};

pub struct CheckoutService {
    pub tax_percent: u64,
}

impl CheckoutService {
    pub fn total_for(&self, order: &Order) -> Option<u64> {
        if !order.is_valid() {
            return None;
        }
        let base = discounted(order, 5);
        Some(base + base * self.tax_percent / 100)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn checkout_computes_total() {
        let svc = CheckoutService { tax_percent: 10 };
        let order = Order { id: 2, amount: 100 };
        assert_eq!(svc.total_for(&order), Some(104));
    }
}
"#,
    );

    write_file(
        root,
        "crates/cli_entry/Cargo.toml",
        r#"[package]
name = "cli_entry"
version = "0.1.0"
edition = "2021"

[dependencies]
domain_core = { path = "../domain_core" }
app_service = { path = "../app_service" }
"#,
    );
    write_file(
        root,
        "crates/cli_entry/src/lib.rs",
        r#"use app_service::CheckoutService;
use domain_core::order::Order;

pub fn run_cli_quote(id: u64, amount: u64) -> String {
    let order = Order { id, amount };
    let svc = CheckoutService { tax_percent: 8 };
    match svc.total_for(&order) {
        Some(total) => format!("Order #{id}: {total}"),
        None => "Invalid order".to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn quote_formats_string() {
        assert!(run_cli_quote(7, 100).contains("Order #7"));
    }
}
"#,
    );

    let scanner = Arc::new(CargoRepoScanner::new());
    let analyzer = AnalyzeRepoUseCase::new(scanner);
    let report = analyzer.execute(root).expect("scan balanced workspace");

    assert_eq!(report.crate_names.len(), 3);
    assert!(report.raw.topology.cycles.is_empty());
    assert!(report.balance.volume_gini < 0.30);
    assert!(report.balance.overall_score > 75.0);

    // Sub-crate scoping: scanning crates/domain_core directly should only include domain_core
    let sub = analyzer
        .execute(&root.join("crates/domain_core"))
        .expect("scan single member crate");
    assert_eq!(sub.crate_names, vec!["domain_core".to_string()]);
    assert!(sub.raw.groups.iter().any(|g| g.name == "order"));
    assert!(sub.raw.groups.iter().any(|g| g.name == "pricing"));
}

#[test]
fn imbalanced_repo_detects_god_module_cycles_unsafe_complexity_and_untested_code() {
    let dir = TempDir::new().expect("tempdir");
    let root = dir.path();

    write_file(
        root,
        "Cargo.toml",
        r#"[package]
name = "messy_repo"
version = "0.1.0"
edition = "2021"
"#,
    );
    write_file(
        root,
        "src/lib.rs",
        "pub mod alpha;\npub mod beta;\npub mod god_engine;\npub mod helper;\n",
    );
    write_file(
        root,
        "src/alpha.rs",
        "use crate::beta::beta_step;\npub fn alpha_step(v: i32) -> i32 { if v <= 0 { 0 } else { beta_step(v - 1) } }\n",
    );
    write_file(
        root,
        "src/beta.rs",
        "use crate::alpha::alpha_step;\npub fn beta_step(v: i32) -> i32 { if v <= 0 { 1 } else { alpha_step(v - 1) } }\n",
    );
    write_file(
        root,
        "src/helper.rs",
        "pub fn clamp_pos(v: i32) -> i32 { if v < 0 { 0 } else { v } }\n",
    );

    let mut god_src = String::from(
        "use crate::helper::clamp_pos;\n\npub unsafe fn raw_touch(p: *const i32) -> i32 {\n    unsafe { *p }\n}\n\npub fn mega_monolith(mut x: i32) -> i32 {\n",
    );
    for i in 0..105 {
        god_src.push_str(&format!(
            "    if x == {i} {{ x = clamp_pos(x + {i}); }} else {{ x += 1; }}\n"
        ));
    }
    god_src.push_str("    unsafe { raw_touch(&x as *const i32) }\n}\n");
    write_file(root, "src/god_engine.rs", &god_src);

    let scanner = Arc::new(CargoRepoScanner::new());
    let analyzer = Arc::new(AnalyzeRepoUseCase::new(scanner));
    let report = analyzer.execute(root).expect("scan imbalanced repo");

    assert!(!report.raw.topology.cycles.is_empty());
    assert!(report.balance.volume_gini > 0.50);
    assert!(report.folded.planar.eccentricity > 0.35);
    assert!(report.balance.overall_score < 60.0);

    let kinds: Vec<ImbalanceKind> = report.balance.findings.iter().map(|f| f.kind).collect();
    assert!(kinds.contains(&ImbalanceKind::GodModule));
    assert!(kinds.contains(&ImbalanceKind::DependencyCycle));
    assert!(kinds.contains(&ImbalanceKind::ComplexityHotspot));
    assert!(kinds.contains(&ImbalanceKind::UnsafeCluster));
    assert!(kinds.contains(&ImbalanceKind::UntestedModule));

    let out_dir = root.join("out_diagrams");
    let renderer = RenderDiagramsUseCase::new(Arc::new(ResvgDiagramRenderer::new()));
    let files = renderer
        .render_to_dir(
            &report,
            &out_dir,
            &RenderBatchRequest {
                modes: vec![ShapeMode::Tower, ShapeMode::City, ShapeMode::Polyhedron],
                format: ImageFormat::Both,
                lens: MetricLens::Volume,
                theme: ThemeId::SlateCyan,
                folded: true,
                show_edges: true,
                png_scale: 1,
            },
        )
        .expect("render 2d svg and png diagrams");
    assert_eq!(files.len(), 6);

    for stem in ["tower", "city", "polyhedron"] {
        let svg = fs::read_to_string(out_dir.join(format!("{stem}.svg"))).expect("read svg");
        assert!(svg.contains("<svg "));
        let png = fs::read(out_dir.join(format!("{stem}.png"))).expect("read png");
        assert!(png.starts_with(b"\x89PNG\r\n\x1a\n"));
        assert!(png.len() > 4_000);
    }
}

#[test]
fn compare_detects_degradation_from_saved_baseline_report_json() {
    let dir = TempDir::new().expect("tempdir");
    let root = dir.path();

    write_file(
        root,
        "Cargo.toml",
        "[package]\nname = \"evo_repo\"\nversion = \"0.1.0\"\nedition = \"2021\"\n",
    );
    write_file(root, "src/lib.rs", "pub mod core_a;\npub mod core_b;\n");
    write_file(
        root,
        "src/core_a.rs",
        "pub fn compute_a(v: i32) -> i32 { v + 1 }\n#[cfg(test)]\nmod tests { use super::*; #[test] fn ok() { assert_eq!(compute_a(1), 2); } }\n",
    );
    write_file(
        root,
        "src/core_b.rs",
        "use crate::core_a::compute_a;\npub fn compute_b(v: i32) -> i32 { compute_a(v) * 2 }\n#[cfg(test)]\nmod tests { use super::*; #[test] fn ok() { assert_eq!(compute_b(1), 4); } }\n",
    );

    let analyzer = Arc::new(AnalyzeRepoUseCase::new(Arc::new(CargoRepoScanner::new())));
    let before = analyzer.execute(root).expect("scan before");
    let before_dto = StructuredReportDto::from(&before);
    let baseline_json = root.join("before_report.json");
    fs::write(
        &baseline_json,
        serde_json::to_string_pretty(&before_dto).expect("serialize before"),
    )
    .expect("write before report");

    // Introduce architectural degradation: mutual cycle + 110-line mega function without tests
    let mut degraded_a = String::from("use crate::core_b::compute_b;\npub fn compute_a(mut v: i32) -> i32 {\n");
    for i in 0..105 {
        degraded_a.push_str(&format!("    if v == {i} {{ v = compute_b(v + 1); }}\n"));
    }
    degraded_a.push_str("    v\n}\n");
    write_file(root, "src/core_a.rs", &degraded_a);

    let comparer = CompareReposUseCase::new(analyzer);
    let (diff, after_analysis) = comparer
        .execute(&baseline_json, root)
        .expect("compare baseline json against degraded repo");

    assert!(after_analysis.is_some());
    assert_eq!(diff.verdict, "degraded");
    assert!(diff.degraded);
    assert!(diff.deltas.overall < -2.0);
    assert_eq!(diff.deltas.cycles, 1);
    assert!(!diff.added_findings.is_empty());
    assert!(!diff.node_regressions.is_empty());
}

#[test]
fn thin_endpoints_fold_without_tilting_tower_while_fat_endpoint_breaks_through() {
    let dir = TempDir::new().expect("tempdir");
    let root = dir.path();

    write_file(
        root,
        "Cargo.toml",
        "[package]\nname = \"clean_api\"\nversion = \"0.1.0\"\nedition = \"2021\"\n",
    );
    write_file(
        root,
        "src/lib.rs",
        "pub mod apis;\npub mod domain_a;\npub mod domain_b;\npub mod domain_c;\n",
    );

    for d in ["domain_a", "domain_b", "domain_c"] {
        let mut src = format!("pub struct {d}_state {{ pub n: i32 }}\n");
        for i in 0..8 {
            src.push_str(&format!(
                "pub fn calc_{i}(v: i32) -> i32 {{ if v > {i} {{ v + {i} }} else {{ v }} }}\n"
            ));
        }
        src.push_str("#[cfg(test)]\nmod tests { use super::*; #[test] fn ok() { assert_eq!(calc_0(1), 1); } }\n");
        write_file(root, &format!("src/{d}.rs"), &src);
    }

    let mut apis_mod = String::new();
    for i in 0..12 {
        apis_mod.push_str(&format!("pub mod ep_{i:02};\n"));
        write_file(
            root,
            &format!("src/apis/ep_{i:02}.rs"),
            &format!(
                "use crate::domain_a::calc_0;\npub fn handle_{i:02}(v: i32) -> i32 {{\n    calc_0(v + {i})\n}}\n"
            ),
        );
    }
    apis_mod.push_str("pub mod fat_handler;\n");
    let mut fat_src =
        String::from("use crate::domain_b::calc_0;\npub fn fat_route(mut x: i32) -> i32 {\n");
    for i in 0..115 {
        fat_src.push_str(&format!("    if x == {i} {{ x = calc_0(x + {i}); }}\n"));
    }
    fat_src.push_str("    x\n}\n");
    write_file(root, "src/apis/fat_handler.rs", &fat_src);
    write_file(root, "src/apis/mod.rs", &apis_mod);

    let analyzer = AnalyzeRepoUseCase::new(Arc::new(CargoRepoScanner::new()));
    let report = analyzer.execute(root).expect("scan clean_api");

    assert_eq!(report.balance.thin_endpoint_count, 12);
    assert_eq!(report.balance.fat_endpoint_count, 1);
    assert_eq!(report.balance.folded_cluster_count, 1);

    // Folded view should contain 1 cluster holding 12 thin endpoints, plus fat_handler kept un-folded
    assert!(report
        .folded
        .nodes
        .iter()
        .any(|n| n.role == NodeRole::EndpointCluster && n.cluster_members.len() == 12));
    assert!(report
        .folded
        .nodes
        .iter()
        .any(|n| n.role == NodeRole::FatEndpoint && n.name == "fat_handler"));
    assert!(report
        .balance
        .findings
        .iter()
        .any(|f| f.kind == ImbalanceKind::FatEndpoint));
}

#[test]
fn external_cfg_test_and_tests_dir_files_credit_production_modules() {
    let dir = TempDir::new().expect("tempdir");
    let root = dir.path();

    write_file(
        root,
        "Cargo.toml",
        "[package]\nname = \"ext_tests\"\nversion = \"0.1.0\"\nedition = \"2021\"\n",
    );
    write_file(root, "build.rs", "fn main() { println!(\"cargo:rerun-if-changed=build.rs\"); }\n");
    write_file(root, "src/lib.rs", "pub mod build;\npub mod service;\n");
    write_file(root, "src/build.rs", "pub fn build_target() -> &'static str { \"ok\" }\n");
    write_file(
        root,
        "src/service.rs",
        r#"pub fn run(x: i32) -> i32 {
    if x > 0 { x * 2 } else { 0 }
}

#[cfg(test)]
#[path = "service_tests.rs"]
mod tests;
"#,
    );
    write_file(
        root,
        "src/service_tests.rs",
        r#"use super::run;

#[test]
fn runs_positive() {
    assert_eq!(run(3), 6);
}
"#,
    );
    write_file(
        root,
        "src/tests/helper.rs",
        "pub fn fixture_val() -> i32 { 42 }\n",
    );

    let analyzer = AnalyzeRepoUseCase::new(Arc::new(CargoRepoScanner::new()));
    let report = analyzer.execute(root).expect("scan ext_tests");

    // External test files and crate-root build.rs must not appear as production nodes,
    // while regular source modules named src/build.rs MUST be included.
    assert!(!report.raw.nodes.iter().any(|n| {
        n.relative_path.contains("service_tests.rs")
            || n.relative_path.contains("tests/helper.rs")
            || n.relative_path == "build.rs"
    }));
    assert!(report
        .raw
        .nodes
        .iter()
        .any(|n| n.relative_path == "src/build.rs"));

    // Test lines from service_tests.rs must be credited to src/service.rs
    let svc = report
        .raw
        .nodes
        .iter()
        .find(|n| n.name == "service")
        .expect("service node exists");
    assert!(svc.metrics.test_lines >= 4);
    assert_eq!(svc.metrics.test_fn_count, 1);
}
