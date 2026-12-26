use crate::graph::analyze;
use crate::model::ScanConfig;
use crate::report;
use crate::sample;
use crate::scan::from_files;
use std::collections::BTreeSet;

pub struct Gate {
    pub name: String,
    pub passed: bool,
    pub detail: String,
}

fn gate(name: &str, passed: bool, detail: String) -> Gate {
    Gate {
        name: name.to_string(),
        passed,
        detail,
    }
}

fn small(files: Vec<(&str, &str)>) -> crate::model::Analysis {
    let inputs: Vec<(String, String)> = files
        .into_iter()
        .map(|(path, text)| (path.to_string(), text.to_string()))
        .collect();
    let scan = from_files(inputs, None, &ScanConfig::default()).expect("small sample scans");
    analyze(&scan, "eval")
}

/// Labeled gates over the planted shop codebase and small focused
/// cases. Every expected value was derived by hand from the sample
/// sources, so a regression in extraction, resolution, or graph
/// math fails a named gate instead of drifting silently.
pub fn run_eval() -> Vec<Gate> {
    let scan = sample::planted();
    let analysis = analyze(&scan, "planted shop");
    let mut gates = Vec::new();

    gates.push(gate(
        "planted module count",
        analysis.modules.len() == 22,
        format!("{} modules", analysis.modules.len()),
    ));

    let expected_edges: BTreeSet<(String, String)> = [
        ("src/main.rs", "src/api/routes.rs"),
        ("src/main.rs", "src/domain/order.rs"),
        ("src/api/routes.rs", "src/application/checkout.rs"),
        ("src/api/routes.rs", "src/domain/order.rs"),
        ("src/application/checkout.rs", "src/domain/order.rs"),
        ("src/application/checkout.rs", "src/domain/pricing.rs"),
        ("src/application/checkout.rs", "src/domain/repository.rs"),
        ("src/application/checkout.rs", "src/application/notify.rs"),
        ("src/application/notify.rs", "src/application/checkout.rs"),
        ("src/domain/order.rs", "src/domain/pricing.rs"),
        ("src/domain/repository.rs", "src/domain/order.rs"),
        ("src/domain/report.rs", "src/infrastructure/db.rs"),
        ("src/infrastructure/db.rs", "src/domain/order.rs"),
        ("cmd/server/main.go", "internal/orders/orders.go"),
        ("internal/orders/orders.go", "internal/pricing/pricing.go"),
        ("app/main.py", "services/billing.py"),
        ("app/main.py", "domain/invoice.py"),
        ("services/billing.py", "domain/invoice.py"),
        ("web/index.ts", "web/ui/page.tsx"),
        ("web/ui/page.tsx", "web/services/cartService.ts"),
        ("web/services/cartService.ts", "web/domain/cart.ts"),
        ("web/domain/legacy.ts", "web/infrastructure/storage.ts"),
    ]
    .iter()
    .map(|(a, b)| (a.to_string(), b.to_string()))
    .collect();
    let actual_edges: BTreeSet<(String, String)> =
        analysis.edge_paths().into_iter().collect();
    gates.push(gate(
        "planted edge set exact",
        actual_edges == expected_edges,
        format!(
            "{} edges, missing {:?}, extra {:?}",
            actual_edges.len(),
            expected_edges.difference(&actual_edges).collect::<Vec<_>>(),
            actual_edges.difference(&expected_edges).collect::<Vec<_>>()
        ),
    ));

    let external_names: BTreeSet<String> = analysis
        .external
        .iter()
        .map(|dep| format!("{}:{}", dep.language.name(), dep.name))
        .collect();
    let expected_external: BTreeSet<String> = [
        "Rust:std",
        "Rust:serde",
        "Go:fmt",
        "Python:requests",
        "TypeScript:react",
    ]
    .iter()
    .map(|s| s.to_string())
    .collect();
    gates.push(gate(
        "external dependencies exact",
        external_names == expected_external,
        format!("{external_names:?}"),
    ));
    let std_flags_ok = analysis.external.iter().all(|dep| {
        dep.standard_library == matches!(dep.name.as_str(), "std" | "fmt")
    });
    gates.push(gate(
        "standard library flags",
        std_flags_ok,
        "std and fmt are standard, serde requests react are third party".to_string(),
    ));

    gates.push(gate(
        "one cycle with exact members",
        analysis.cycles.len() == 1
            && analysis.cycles[0].members
                == vec![
                    "src/application/checkout.rs".to_string(),
                    "src/application/notify.rs".to_string(),
                ],
        format!("{:?}", analysis.cycles),
    ));
    let cycle_path_ok = analysis.cycles.first().is_some_and(|cycle| {
        cycle.example_path.first() == cycle.example_path.last()
            && cycle.example_path.len() == 3
    });
    gates.push(gate(
        "cycle example path closes",
        cycle_path_ok,
        format!(
            "{:?}",
            analysis
                .cycles
                .first()
                .map(|c| c.example_path.clone())
                .unwrap_or_default()
        ),
    ));

    let depth_of = |path: &str| {
        analysis
            .modules
            .iter()
            .find(|m| m.path == path)
            .map(|m| m.depth)
    };
    gates.push(gate(
        "dependency depths exact",
        depth_of("src/domain/pricing.rs") == Some(0)
            && depth_of("src/domain/order.rs") == Some(1)
            && depth_of("src/domain/repository.rs") == Some(2)
            && depth_of("src/infrastructure/db.rs") == Some(2)
            && depth_of("src/domain/report.rs") == Some(3)
            && depth_of("src/application/checkout.rs") == Some(3)
            && depth_of("src/application/notify.rs") == Some(3)
            && depth_of("src/api/routes.rs") == Some(4)
            && depth_of("src/main.rs") == Some(5)
            && analysis.max_depth == 5,
        format!("max depth {}", analysis.max_depth),
    ));

    let violation_pairs: BTreeSet<(String, String)> = analysis
        .violations
        .iter()
        .map(|v| (v.from.clone(), v.to.clone()))
        .collect();
    let expected_violations: BTreeSet<(String, String)> = [
        ("src/domain/report.rs", "src/infrastructure/db.rs"),
        ("web/domain/legacy.ts", "web/infrastructure/storage.ts"),
    ]
    .iter()
    .map(|(a, b)| (a.to_string(), b.to_string()))
    .collect();
    gates.push(gate(
        "layer violations exact",
        violation_pairs == expected_violations,
        format!("{violation_pairs:?}"),
    ));

    gates.push(gate(
        "entrypoints exact",
        analysis.entrypoints
            == vec![
                "app/main.py".to_string(),
                "cmd/server/main.go".to_string(),
                "src/main.rs".to_string(),
                "web/index.ts".to_string(),
            ],
        format!("{:?}", analysis.entrypoints),
    ));
    gates.push(gate(
        "orphans and isolated exact",
        analysis.orphans
            == vec![
                "src/domain/report.rs".to_string(),
                "web/domain/legacy.ts".to_string(),
            ]
            && analysis.isolated == vec!["src/legacy/orphan.rs".to_string()],
        format!("orphans {:?} isolated {:?}", analysis.orphans, analysis.isolated),
    ));

    gates.push(gate(
        "hotspot ranking head",
        analysis.hotspots.first().map(|s| s.as_str())
            == Some("src/application/checkout.rs")
            && analysis.hotspots.get(1).map(|s| s.as_str())
                == Some("src/domain/order.rs")
            && analysis.hotspots.get(2).map(|s| s.as_str())
                == Some("src/application/notify.rs"),
        format!("{:?}", &analysis.hotspots[..3.min(analysis.hotspots.len())]),
    ));
    let order = analysis
        .modules
        .iter()
        .find(|m| m.path == "src/domain/order.rs")
        .expect("order module");
    gates.push(gate(
        "coupling numbers for order",
        order.fan_in == 5 && order.fan_out == 1 && (order.instability - 1.0 / 6.0).abs() < 0.001,
        format!(
            "fan-in {} fan-out {} instability {:.3}",
            order.fan_in, order.fan_out, order.instability
        ),
    ));

    gates.push(gate(
        "health score exact",
        analysis.health_score == 78,
        format!("{} with notes {:?}", analysis.health_score, analysis.health_notes),
    ));
    gates.push(gate(
        "language and layer counts",
        analysis.language_counts.get("Rust") == Some(&10)
            && analysis.language_counts.get("Go") == Some(&3)
            && analysis.language_counts.get("Python") == Some(&3)
            && analysis.language_counts.get("TypeScript") == Some(&6)
            && analysis.layer_counts.get("domain") == Some(&7)
            && analysis.layer_counts.get("presentation") == Some(&4)
            && analysis.layer_counts.get("application") == Some(&5)
            && analysis.layer_counts.get("infrastructure") == Some(&2)
            && analysis.layer_counts.get("unclassified") == Some(&4),
        format!(
            "languages {:?} layers {:?}",
            analysis.language_counts, analysis.layer_counts
        ),
    ));
    gates.push(gate(
        "no unresolved imports in planted sample",
        analysis.unresolved.is_empty(),
        format!("{:?}", analysis.unresolved),
    ));

    // Diagram exports carry the structure, not just a title.
    let mermaid = report::mermaid_diagram(&analysis);
    gates.push(gate(
        "mermaid diagram structure",
        mermaid.starts_with("flowchart TD")
            && mermaid.contains("subgraph depth5")
            && mermaid.contains("classDef cycle")
            && mermaid.matches(" --> ").count() == analysis.edges.len(),
        format!("{} arrows", mermaid.matches(" --> ").count()),
    ));
    let dot = report::dot_diagram(&analysis);
    gates.push(gate(
        "dot diagram structure",
        dot.starts_with("digraph archmap")
            && dot.contains("cluster_depth0")
            && dot.matches(" -> ").count() == analysis.edges.len(),
        format!("{} arrows", dot.matches(" -> ").count()),
    ));
    let svg = report::svg_diagram(&analysis);
    gates.push(gate(
        "svg diagram structure",
        svg.contains("<svg")
            && svg.contains("src/application/checkout.rs")
            && svg.contains("depth 5")
            && svg.contains("health 78/100"),
        format!("{} bytes", svg.len()),
    ));
    let json_text = report::json_report(&analysis);
    let parsed = crate::json::parse(&json_text);
    gates.push(gate(
        "json report parses with exact counts",
        parsed.as_ref().is_ok_and(|value| {
            value.get("modules").and_then(|v| v.as_number()) == Some(22.0)
                && value.get("internalEdges").and_then(|v| v.as_number()) == Some(22.0)
                && value.get("healthScore").and_then(|v| v.as_number()) == Some(78.0)
        }),
        format!("parse ok: {}", parsed.is_ok()),
    ));
    let html = report::html_report(&analysis);
    gates.push(gate(
        "html report has diagram and no scripts",
        html.contains("<svg") && !html.contains("<script"),
        format!("{} bytes", html.len()),
    ));

    // Determinism: same input, byte identical reports.
    let again = analyze(&sample::planted(), "planted shop");
    gates.push(gate(
        "deterministic reports",
        report::text_report(&analysis) == report::text_report(&again)
            && report::json_report(&analysis) == report::json_report(&again)
            && report::svg_diagram(&analysis) == report::svg_diagram(&again),
        "text, json, and svg identical across runs".to_string(),
    ));

    // Focused extraction cases.
    let brace = small(vec![
        (
            "src/main.rs",
            "use crate::{domain::order, api::routes};\nfn main() {}\n",
        ),
        ("src/domain/order.rs", "pub struct Order;\n"),
        ("src/api/routes.rs", "pub fn serve() {}\n"),
    ]);
    gates.push(gate(
        "rust brace group imports expand",
        brace.edges.len() == 2 && brace.unresolved.is_empty(),
        format!("edges {:?}", brace.edge_paths()),
    ));

    let mods = small(vec![
        ("src/lib.rs", "pub mod domain;\npub mod api;\n"),
        ("src/domain/mod.rs", "pub mod order;\n"),
        ("src/domain/order.rs", "pub struct Order;\n"),
        ("src/api.rs", "pub fn serve() {}\n"),
    ]);
    gates.push(gate(
        "rust mod declarations resolve",
        mods.edges.len() == 3 && mods.unresolved.is_empty(),
        format!("edges {:?}", mods.edge_paths()),
    ));

    let relative_py = small(vec![
        ("pkg/__init__.py", ""),
        ("pkg/a.py", "from . import b\nfrom .b import thing\n"),
        ("pkg/b.py", "thing = 1\n"),
        ("pkg/sub/c.py", "from ..b import thing\n"),
    ]);
    gates.push(gate(
        "python relative imports resolve",
        relative_py
            .edge_paths()
            .contains(&("pkg/a.py".to_string(), "pkg/b.py".to_string()))
            && relative_py
                .edge_paths()
                .contains(&("pkg/sub/c.py".to_string(), "pkg/b.py".to_string())),
        format!("edges {:?}", relative_py.edge_paths()),
    ));

    let ts_case = small(vec![
        (
            "web/index.ts",
            "import { x } from './missing';\nimport fs from 'node:fs';\nimport { y } from '@scope/pkg/sub';\n",
        ),
    ]);
    gates.push(gate(
        "typescript unresolved and external split",
        ts_case.unresolved.len() == 1
            && ts_case.unresolved[0].spec == "./missing"
            && ts_case
                .external
                .iter()
                .any(|d| d.name == "fs" && d.standard_library)
            && ts_case
                .external
                .iter()
                .any(|d| d.name == "@scope/pkg" && !d.standard_library),
        format!(
            "unresolved {:?} external {:?}",
            ts_case.unresolved,
            ts_case.external.iter().map(|d| d.name.clone()).collect::<Vec<_>>()
        ),
    ));

    let self_loop = small(vec![
        ("pkg/__init__.py", ""),
        ("pkg/a.py", "from .a import thing\nthing = 1\n"),
    ]);
    gates.push(gate(
        "self import is a one module cycle",
        self_loop.cycles.len() == 1
            && self_loop.cycles[0].members == vec!["pkg/a.py".to_string()],
        format!("{:?}", self_loop.cycles),
    ));

    let clean = small(vec![
        ("src/main.rs", "use crate::domain::order::Order;\nfn main() {}\n"),
        ("src/domain/order.rs", "pub struct Order;\n"),
    ]);
    gates.push(gate(
        "clean graph scores 100",
        clean.health_score == 100 && clean.cycles.is_empty() && clean.violations.is_empty(),
        format!("score {}", clean.health_score),
    ));

    // Refusals list every problem and never return a partial graph.
    let empty = from_files(Vec::new(), None, &ScanConfig::default());
    gates.push(gate(
        "empty input refused",
        empty.is_err(),
        "no source files".to_string(),
    ));
    let duplicate = from_files(
        vec![
            ("src/a.rs".to_string(), "pub fn a() {}\n".to_string()),
            ("src/a.rs".to_string(), "pub fn b() {}\n".to_string()),
        ],
        None,
        &ScanConfig::default(),
    );
    gates.push(gate(
        "duplicate paths refused",
        duplicate
            .as_ref()
            .is_err_and(|err| err.problems.iter().any(|p| p.contains("duplicate"))),
        format!("{:?}", duplicate.err().map(|e| e.problems)),
    ));
    let binary = from_files(
        vec![("src/a.rs".to_string(), "pub fn a() {}\0\n".to_string())],
        None,
        &ScanConfig::default(),
    );
    gates.push(gate(
        "binary source refused",
        binary
            .as_ref()
            .is_err_and(|err| err.problems.iter().any(|p| p.contains("binary"))),
        "nul byte in source".to_string(),
    ));
    let bad_config = ScanConfig {
        ignore: vec![" ".to_string()],
        max_files: 0,
        max_file_bytes: 10,
    };
    gates.push(gate(
        "invalid config refused with all problems",
        bad_config
            .validate()
            .is_err_and(|err| err.problems.len() == 3),
        "max_files, max_file_bytes, empty ignore".to_string(),
    ));

    gates
}
