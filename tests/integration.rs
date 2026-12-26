use archmap::graph::{analyze, classify_layer};
use archmap::model::{ArchLayer, ScanConfig};
use archmap::report;
use archmap::sample;
use archmap::scan::{from_files, scan_dir};
use std::path::PathBuf;

fn example_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("examples/sample-repo")
}

#[test]
fn planted_sample_matches_hand_derived_numbers() {
    let analysis = analyze(&sample::planted(), "planted shop");
    assert_eq!(analysis.modules.len(), 22);
    assert_eq!(analysis.edges.len(), 22);
    assert_eq!(analysis.cycles.len(), 1);
    assert_eq!(analysis.violations.len(), 2);
    assert_eq!(analysis.health_score, 78);
    assert_eq!(analysis.max_depth, 5);
    assert_eq!(analysis.entrypoints.len(), 4);
}

#[test]
fn example_repository_scans_from_disk() {
    let scan = scan_dir(&example_root(), &ScanConfig::default()).expect("example scans");
    let analysis = analyze(&scan, "sample-repo");
    assert!(analysis.modules.len() >= 6, "{:?}", analysis.modules);
    assert!(analysis.unresolved.is_empty(), "{:?}", analysis.unresolved);
    assert!(analysis.cycles.is_empty(), "{:?}", analysis.cycles);
    assert!(analysis.violations.is_empty(), "{:?}", analysis.violations);
    assert_eq!(analysis.health_score, 100);
}

#[test]
fn missing_root_is_refused() {
    let missing = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("no-such-dir-xyz");
    let result = scan_dir(&missing, &ScanConfig::default());
    assert!(result.is_err());
}

#[test]
fn layer_classification_prefers_directories() {
    assert_eq!(
        classify_layer("src/domain/repository.rs"),
        ArchLayer::Domain
    );
    assert_eq!(
        classify_layer("src/infrastructure/db.rs"),
        ArchLayer::Infrastructure
    );
    assert_eq!(classify_layer("web/ui/page.tsx"), ArchLayer::Presentation);
    assert_eq!(
        classify_layer("web/services/cartService.ts"),
        ArchLayer::Application
    );
    assert_eq!(classify_layer("src/domain.rs"), ArchLayer::Domain);
    assert_eq!(classify_layer("src/legacy/orphan.rs"), ArchLayer::Unclassified);
}

#[test]
fn layer_rules_follow_clean_architecture() {
    assert!(ArchLayer::Presentation.may_depend_on(ArchLayer::Application));
    assert!(ArchLayer::Application.may_depend_on(ArchLayer::Domain));
    assert!(!ArchLayer::Domain.may_depend_on(ArchLayer::Infrastructure));
    assert!(!ArchLayer::Application.may_depend_on(ArchLayer::Infrastructure));
    assert!(ArchLayer::Infrastructure.may_depend_on(ArchLayer::Domain));
    assert!(ArchLayer::Unclassified.may_depend_on(ArchLayer::Domain));
}

#[test]
fn ignore_patterns_drop_modules() {
    let config = ScanConfig {
        ignore: vec!["legacy".to_string()],
        ..ScanConfig::default()
    };
    let scan = from_files(
        vec![
            ("src/main.rs".to_string(), "fn main() {}\n".to_string()),
            (
                "src/legacy/old.rs".to_string(),
                "pub fn old() {}\n".to_string(),
            ),
        ],
        None,
        &config,
    )
    .expect("scan with ignore");
    assert_eq!(scan.files.len(), 1);
    assert_eq!(scan.files[0].path, "src/main.rs");
}

#[test]
fn reports_escape_paths() {
    let scan = from_files(
        vec![(
            "src/<script>.rs".to_string(),
            "pub fn x() {}\n".to_string(),
        )],
        None,
        &ScanConfig::default(),
    )
    .expect("scan");
    let analysis = analyze(&scan, "escape <test>");
    let html = report::html_report(&analysis);
    assert!(!html.contains("<script>.rs"));
    assert!(html.contains("&lt;script&gt;.rs"));
    let json = report::json_report(&analysis);
    assert!(archmap::json::parse(&json).is_ok());
}

#[test]
fn go_package_import_fans_out_to_package_files() {
    let scan = from_files(
        vec![
            (
                "cmd/main.go".to_string(),
                "package main\nimport \"example.com/x/internal/orders\"\nfunc main() { orders.A() }\n"
                    .to_string(),
            ),
            (
                "internal/orders/a.go".to_string(),
                "package orders\nfunc A() {}\n".to_string(),
            ),
            (
                "internal/orders/b.go".to_string(),
                "package orders\nfunc B() {}\n".to_string(),
            ),
            (
                "internal/orders/a_test.go".to_string(),
                "package orders\nfunc TestA() {}\n".to_string(),
            ),
        ],
        Some("example.com/x".to_string()),
        &ScanConfig::default(),
    )
    .expect("scan");
    let analysis = analyze(&scan, "go fan out");
    let targets: Vec<String> = analysis
        .edge_paths()
        .into_iter()
        .map(|(_, to)| to)
        .collect();
    assert_eq!(
        targets,
        vec!["internal/orders/a.go", "internal/orders/b.go"]
    );
}

#[test]
fn imports_inside_strings_and_comments_do_not_invent_edges() {
    let scan = from_files(
        vec![
            (
                "src/main.rs".to_string(),
                "fn main() {\n    let text = \"} use crate::domain::order; {\";\n    println!(\"{text}\");\n}\n// use crate::domain::order;\n".to_string(),
            ),
            (
                "src/domain/order.rs".to_string(),
                "pub struct Order;\n".to_string(),
            ),
        ],
        None,
        &ScanConfig::default(),
    )
    .expect("scan");
    let analysis = analyze(&scan, "string imports");
    assert!(analysis.edges.is_empty(), "{:?}", analysis.edge_paths());
    assert!(analysis.unresolved.is_empty(), "{:?}", analysis.unresolved);
}
