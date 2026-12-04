use std::fs;
use std::path::Path;
use std::sync::Arc;

use tempfile::TempDir;

use code_shape::application::analyze_repo::AnalyzeRepoUseCase;
use code_shape::application::compare_repos::CompareReposUseCase;
use code_shape::application::ports::{
    ImageFormat, LanguageFilter, MetricLens, ScanOptions, ThemeId,
};
use code_shape::application::render_diagrams::{RenderBatchRequest, RenderDiagramsUseCase};
use code_shape::application::report_dto::StructuredReportDto;
use code_shape::domain::balance::ImbalanceKind;
use code_shape::domain::repo_graph::ShapeMode;
use code_shape::infrastructure::cpp_scanner::CppRepoScanner;
use code_shape::infrastructure::multi_lang_scanner::MultiLangRepoScanner;
use code_shape::infrastructure::svg_renderer::ResvgDiagramRenderer;

fn write_file(root: &Path, rel: &str, content: &str) {
    let full = root.join(rel);
    if let Some(parent) = full.parent() {
        fs::create_dir_all(parent).expect("create parent dirs");
    }
    fs::write(full, content).expect("write fixture file");
}

#[test]
fn balanced_cpp_cmake_repo_models_independent_files_and_credits_external_tests() {
    let dir = TempDir::new().expect("tempdir");
    let root = dir.path();

    write_file(
        root,
        "CMakeLists.txt",
        "cmake_minimum_required(VERSION 3.16)\nproject(shop_cpp)\n",
    );

    write_file(
        root,
        "include/shop_cpp/order/order.hpp",
        r#"#pragma once
#include <cstdint>

namespace shop::order {
struct Order {
    uint64_t id;
    uint64_t amount;
    bool is_valid() const;
};
} // namespace shop::order
"#,
    );
    write_file(
        root,
        "src/order/order.cpp",
        r#"#include "shop_cpp/order/order.hpp"

namespace shop::order {
bool Order::is_valid() const {
    return id > 0 && amount > 0;
}
} // namespace shop::order
"#,
    );

    write_file(
        root,
        "include/shop_cpp/pricing/discount.hpp",
        r#"#pragma once
#include "shop_cpp/order/order.hpp"

namespace shop::pricing {
uint64_t discounted(const shop::order::Order& order, uint64_t rate);
} // namespace shop::pricing
"#,
    );
    write_file(
        root,
        "src/pricing/discount.cpp",
        r#"#include "shop_cpp/pricing/discount.hpp"

namespace shop::pricing {
uint64_t discounted(const shop::order::Order& order, uint64_t rate) {
    if (rate >= 100) {
        return 0;
    }
    return order.amount * (100 - rate) / 100;
}
} // namespace shop::pricing
"#,
    );

    write_file(
        root,
        "src/main.cpp",
        r#"#include "shop_cpp/pricing/discount.hpp"

int main() {
    shop::order::Order o{1, 100};
    return shop::pricing::discounted(o, 10) == 90 ? 0 : 1;
}
"#,
    );

    write_file(
        root,
        "tests/order_test.cpp",
        r#"#include "shop_cpp/order/order.hpp"

TEST(OrderTest, ValidatesPositiveAmount) {
    shop::order::Order o{1, 100};
    if (!o.is_valid()) {
        return;
    }
}
"#,
    );
    write_file(
        root,
        "tests/discount_test.cpp",
        r#"#include "shop_cpp/pricing/discount.hpp"

TEST(PricingTest, AppliesPercentDiscount) {
    shop::order::Order o{1, 200};
    auto res = shop::pricing::discounted(o, 10);
    (void)res;
}
"#,
    );

    let analyzer = AnalyzeRepoUseCase::new(Arc::new(MultiLangRepoScanner::new()));
    let report = analyzer.execute(root).expect("scan balanced cpp repo");

    assert_eq!(report.languages, vec!["cpp".to_string()]);
    assert_eq!(report.crate_names, vec!["shop_cpp".to_string()]);
    // Independent file nodes: order.hpp, order.cpp, discount.hpp, discount.cpp, main.cpp
    assert_eq!(report.raw.nodes.len(), 5);
    assert!(report.raw.topology.cycles.is_empty());
    assert!(report.balance.overall_score > 75.0);

    // Header and cpp files share logical domain groups ("order", "pricing")
    assert!(report.raw.groups.iter().any(|g| g.name == "order" && g.node_count == 2));
    assert!(report.raw.groups.iter().any(|g| g.name == "pricing" && g.node_count == 2));

    // Test crediting through `#include "shop_cpp/order/order.hpp"` must reach both order.hpp and order.cpp
    let order_cpp = report
        .raw
        .nodes
        .iter()
        .find(|n| n.relative_path == "src/order/order.cpp")
        .expect("order.cpp exists");
    assert!(order_cpp.metrics.test_lines > 0);
}

#[test]
fn imbalanced_cpp_repo_detects_cycles_god_module_complexity_unsafe_and_renders_diagrams() {
    let dir = TempDir::new().expect("tempdir");
    let root = dir.path();

    write_file(root, "CMakeLists.txt", "project(messy_cpp)\n");
    write_file(
        root,
        "include/alpha.hpp",
        "#pragma once\n#include \"beta.hpp\"\nint alpha_step(int v);\n",
    );
    write_file(
        root,
        "include/beta.hpp",
        "#pragma once\n#include \"alpha.hpp\"\nint beta_step(int v);\n",
    );
    write_file(
        root,
        "src/helper.cpp",
        "int clamp_pos(int v) { return v < 0 ? 0 : v; }\n",
    );

    let mut god_src = String::from(
        r#"#include <cstdlib>
#include "alpha.hpp"

int mega_monolith(int x, const void* raw) {
    int* p1 = reinterpret_cast<int*>(const_cast<void*>(raw));
    int* p2 = new int[4];
    delete[] p2;
    void* buf = std::malloc(32);
    free(buf);
    asm volatile("nop");
    (void)p1;
"#,
    );
    for i in 0..110 {
        god_src.push_str(&format!(
            "    if (x == {i}) {{ x += {i}; }} else {{ x += 1; }}\n"
        ));
    }
    god_src.push_str("    return x;\n}\n");
    write_file(root, "src/god_engine.cpp", &god_src);

    let analyzer = AnalyzeRepoUseCase::new(Arc::new(CppRepoScanner::new()));
    let report = analyzer.execute(root).expect("scan imbalanced cpp repo");

    assert!(!report.raw.topology.cycles.is_empty());
    assert!(report.balance.volume_gini > 0.50);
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
                lens: MetricLens::Complexity,
                theme: ThemeId::SlateCyan,
                folded: true,
                show_edges: true,
                png_scale: 1,
            },
        )
        .expect("render cpp diagrams");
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
fn cpp_compare_detects_degradation_from_baseline_report_json() {
    let dir = TempDir::new().expect("tempdir");
    let root = dir.path();

    write_file(root, "CMakeLists.txt", "project(evo_cpp)\n");
    write_file(
        root,
        "include/core_a.hpp",
        "#pragma once\nint compute_a(int v);\n",
    );
    write_file(
        root,
        "src/core_a.cpp",
        "#include \"core_a.hpp\"\nint compute_a(int v) { return v + 1; }\n",
    );
    write_file(
        root,
        "include/core_b.hpp",
        "#pragma once\n#include \"core_a.hpp\"\nint compute_b(int v);\n",
    );
    write_file(
        root,
        "src/core_b.cpp",
        "#include \"core_b.hpp\"\nint compute_b(int v) { return compute_a(v) * 2; }\n",
    );
    write_file(
        root,
        "tests/core_test.cpp",
        "#include \"core_a.hpp\"\n#include \"core_b.hpp\"\nTEST(Core, Ok) { (void)compute_b(1); }\n",
    );

    let analyzer = Arc::new(AnalyzeRepoUseCase::new(Arc::new(MultiLangRepoScanner::new())));
    let before = analyzer.execute(root).expect("scan before");
    let baseline_json = root.join("before_report.json");
    fs::write(
        &baseline_json,
        serde_json::to_string_pretty(&StructuredReportDto::from(&before)).expect("serialize"),
    )
    .expect("write baseline");

    // Introduce header include cycle + 110-line mega function
    write_file(
        root,
        "include/core_a.hpp",
        "#pragma once\n#include \"core_b.hpp\"\nint compute_a(int v);\n",
    );
    let mut degraded_a = String::from("#include \"core_a.hpp\"\nint compute_a(int v) {\n");
    for i in 0..110 {
        degraded_a.push_str(&format!("    if (v == {i}) {{ v += 1; }}\n"));
    }
    degraded_a.push_str("    return v;\n}\n");
    write_file(root, "src/core_a.cpp", &degraded_a);

    let comparer = CompareReposUseCase::new(analyzer);
    let (diff, after_analysis) = comparer
        .execute_with_lang(&baseline_json, root, LanguageFilter::Cpp)
        .expect("compare cpp repo");

    assert!(after_analysis.is_some());
    assert_eq!(diff.verdict, "degraded");
    assert!(diff.degraded);
    assert!(diff.deltas.cycles > 0);
    assert!(!diff.node_regressions.is_empty());
}

#[test]
fn hybrid_rust_and_cpp_repo_merges_by_default_and_supports_lang_filtering() {
    let dir = TempDir::new().expect("tempdir");
    let root = dir.path();

    write_file(
        root,
        "Cargo.toml",
        "[package]\nname = \"hybrid_app\"\nversion = \"0.1.0\"\nedition = \"2021\"\n",
    );
    write_file(root, "src/lib.rs", "pub mod bridge;\n");
    write_file(
        root,
        "src/bridge.rs",
        "pub fn rust_side(x: i32) -> i32 { if x > 0 { x + 1 } else { 0 } }\n",
    );

    write_file(
        root,
        "native/include/dsp.hpp",
        "#pragma once\nint cpp_filter(int x);\n",
    );
    write_file(
        root,
        "native/src/dsp.cpp",
        "#include \"dsp.hpp\"\nint cpp_filter(int x) { return x > 0 ? x * 2 : 0; }\n",
    );

    let analyzer = AnalyzeRepoUseCase::new(Arc::new(MultiLangRepoScanner::new()));

    let auto_report = analyzer
        .execute_with_lang(root, LanguageFilter::Auto)
        .expect("scan hybrid auto");
    assert_eq!(
        auto_report.languages,
        vec!["cpp".to_string(), "rust".to_string()]
    );
    assert!(auto_report
        .raw
        .nodes
        .iter()
        .any(|n| n.relative_path.ends_with(".rs")));
    assert!(auto_report
        .raw
        .nodes
        .iter()
        .any(|n| n.relative_path.ends_with(".cpp")));

    let rust_only = analyzer
        .execute_with_lang(root, LanguageFilter::Rust)
        .expect("scan rust only");
    assert_eq!(rust_only.languages, vec!["rust".to_string()]);
    assert!(rust_only
        .raw
        .nodes
        .iter()
        .all(|n| n.relative_path.ends_with(".rs")));

    let cpp_only = analyzer
        .execute_with_lang(root, LanguageFilter::Cpp)
        .expect("scan cpp only");
    assert_eq!(cpp_only.languages, vec!["cpp".to_string()]);
    assert!(cpp_only
        .raw
        .nodes
        .iter()
        .all(|n| n.relative_path.ends_with(".cpp") || n.relative_path.ends_with(".hpp")));
}

#[test]
fn exclude_options_skip_vendored_third_party_directories_in_cpp_and_rust() {
    let dir = TempDir::new().expect("tempdir");
    let root = dir.path();

    write_file(root, "CMakeLists.txt", "project(app_with_vendor)\n");
    write_file(
        root,
        "src/core/engine.hpp",
        "#pragma once\nint run_engine(int x);\n",
    );
    write_file(
        root,
        "src/core/engine.cpp",
        "#include \"core/engine.hpp\"\nint run_engine(int x) { return x + 1; }\n",
    );
    write_file(
        root,
        "src/include/rapidjson/document.h",
        "#pragma once\nint huge_vendor_fn(int x) { return x; }\n",
    );
    write_file(
        root,
        "src/include/tomlplusplus/toml.hpp",
        "#pragma once\nint huge_toml_fn(int x) { return x; }\n",
    );
    write_file(
        root,
        "src/proto/msg.pb.cc",
        "int generated_proto() { return 0; }\n",
    );

    let analyzer = AnalyzeRepoUseCase::new(Arc::new(MultiLangRepoScanner::new()));
    let full = analyzer.execute(root).expect("scan full");
    assert_eq!(full.raw.nodes.len(), 5);

    let filtered = analyzer
        .execute_with_options(
            root,
            &ScanOptions {
                lang: LanguageFilter::Auto,
                excludes: vec![
                    "src/include/rapidjson".to_string(),
                    "tomlplusplus".to_string(),
                    "*.pb.cc".to_string(),
                ],
            },
        )
        .expect("scan filtered");

    assert_eq!(filtered.raw.nodes.len(), 2);
    assert!(filtered
        .raw
        .nodes
        .iter()
        .all(|n| n.relative_path.starts_with("src/core/")));
}

#[test]
fn unmatched_cpp_test_scripts_do_not_broadcast_fake_test_lines_to_untested_modules() {
    let dir = TempDir::new().expect("tempdir");
    let root = dir.path();

    write_file(root, "CMakeLists.txt", "project(sparse_tests)\n");
    write_file(
        root,
        "src/tested/calc.hpp",
        "#pragma once\nint calc(int x);\n",
    );
    write_file(
        root,
        "src/tested/calc.cpp",
        "#include \"tested/calc.hpp\"\nint calc(int x) { return x * 2; }\n",
    );

    let mut untested_body = String::from("int big_untested(int x) {\n");
    for i in 0..90 {
        untested_body.push_str(&format!("    x += {i};\n"));
    }
    untested_body.push_str("    return x;\n}\n");
    write_file(root, "src/untested/big.cpp", &untested_body);

    // Matches `tested/calc`
    write_file(
        root,
        "src/tests/calc_test.cpp",
        "#include \"tested/calc.hpp\"\nTEST(Calc, Works) { (void)calc(2); }\n",
    );
    // External SDK test script that does NOT include any local repo header
    write_file(
        root,
        "src/tests/sdk_ping_test.cpp",
        "#include <iostream>\nTEST(Sdk, Ping) { std::cout << 1; }\n",
    );

    let analyzer = AnalyzeRepoUseCase::new(Arc::new(MultiLangRepoScanner::new()));
    let report = analyzer.execute(root).expect("scan sparse_tests");

    let big_node = report
        .raw
        .nodes
        .iter()
        .find(|n| n.relative_path == "src/untested/big.cpp")
        .expect("big.cpp exists");
    assert_eq!(
        big_node.metrics.test_lines, 0,
        "unmatched SDK test must not fabricate test lines on unrelated production files"
    );
    assert!(report
        .balance
        .findings
        .iter()
        .any(|f| f.kind == ImbalanceKind::UntestedModule && f.title.contains("untested")));
}
