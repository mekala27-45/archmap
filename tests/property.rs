use archmap::graph::analyze;
use archmap::model::ScanConfig;
use archmap::report;
use archmap::scan::from_files;

/// Small deterministic generator so property failures reproduce.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }

    fn below(&mut self, bound: usize) -> usize {
        (self.next() % bound as u64) as usize
    }
}

#[test]
fn random_graphs_keep_graph_invariants() {
    for seed in 1..=60u64 {
        let mut rng = Rng(seed.wrapping_mul(0x9e3779b97f4a7c15).max(1));
        let count = 4 + rng.below(14);
        let mut files: Vec<(String, String)> = Vec::new();
        files.push(("pkg/__init__.py".to_string(), String::new()));
        for i in 0..count {
            let mut text = String::new();
            let imports = rng.below(4);
            for _ in 0..imports {
                let target = rng.below(count);
                if target != i {
                    text.push_str(&format!("from .m{target} import value{target}\n"));
                }
            }
            text.push_str(&format!("value{i} = {i}\n"));
            files.push((format!("pkg/m{i}.py"), text));
        }
        let scan = from_files(files, None, &ScanConfig::default()).expect("scan");
        let analysis = analyze(&scan, "property");

        // Fan counts always add up to the edge count.
        let fan_in_sum: usize = analysis.modules.iter().map(|m| m.fan_in).sum();
        let fan_out_sum: usize = analysis.modules.iter().map(|m| m.fan_out).sum();
        assert_eq!(fan_in_sum, analysis.edges.len(), "seed {seed}");
        assert_eq!(fan_out_sum, analysis.edges.len(), "seed {seed}");

        // Depth strictly increases along every edge whose ends sit in
        // different components. Cycle members share one depth.
        let cycle_members: std::collections::BTreeSet<&str> = analysis
            .cycles
            .iter()
            .flat_map(|cycle| cycle.members.iter().map(|m| m.as_str()))
            .collect();
        for &(from, to) in &analysis.edges {
            let a = &analysis.modules[from];
            let b = &analysis.modules[to];
            if cycle_members.contains(a.path.as_str())
                && cycle_members.contains(b.path.as_str())
                && analysis.cycles.iter().any(|cycle| {
                    cycle.members.contains(&a.path) && cycle.members.contains(&b.path)
                })
            {
                assert_eq!(a.depth, b.depth, "seed {seed} cycle depth");
            } else {
                assert!(
                    a.depth > b.depth,
                    "seed {seed}: {} depth {} should exceed {} depth {}",
                    a.path,
                    a.depth,
                    b.path,
                    b.depth
                );
            }
        }

        // Metrics stay in range and the score stays a score.
        for module in &analysis.modules {
            assert!((0.0..=1.0).contains(&module.instability), "seed {seed}");
            assert!((0.0..=1.0).contains(&module.abstractness), "seed {seed}");
            assert!((0.0..=1.0).contains(&module.distance), "seed {seed}");
        }
        assert!((0..=100).contains(&analysis.health_score), "seed {seed}");

        // Every cycle example path closes on itself.
        for cycle in &analysis.cycles {
            assert_eq!(
                cycle.example_path.first(),
                cycle.example_path.last(),
                "seed {seed}"
            );
        }

        // Reports are deterministic and JSON always parses.
        let again = analyze(&scan, "property");
        assert_eq!(
            report::text_report(&analysis),
            report::text_report(&again),
            "seed {seed}"
        );
        assert!(
            archmap::json::parse(&report::json_report(&analysis)).is_ok(),
            "seed {seed}"
        );
        let mermaid = report::mermaid_diagram(&analysis);
        assert_eq!(
            mermaid.matches(" --> ").count(),
            analysis.edges.len() + analysis.self_edges.len(),
            "seed {seed}"
        );
    }
}

#[test]
fn acyclic_random_graphs_have_no_cycles() {
    for seed in 1..=40u64 {
        let mut rng = Rng(seed.wrapping_mul(0x2545f4914f6cdd1d).max(1));
        let count = 5 + rng.below(12);
        let mut files: Vec<(String, String)> = Vec::new();
        files.push(("pkg/__init__.py".to_string(), String::new()));
        for i in 0..count {
            let mut text = String::new();
            // Only import lower numbered modules: a DAG by construction.
            if i > 0 {
                for _ in 0..rng.below(3) {
                    let target = rng.below(i);
                    text.push_str(&format!("from .m{target} import value{target}\n"));
                }
            }
            text.push_str(&format!("value{i} = {i}\n"));
            files.push((format!("pkg/m{i}.py"), text));
        }
        let scan = from_files(files, None, &ScanConfig::default()).expect("scan");
        let analysis = analyze(&scan, "dag");
        assert!(analysis.cycles.is_empty(), "seed {seed}: {:?}", analysis.cycles);
        assert!(analysis.self_edges.is_empty(), "seed {seed}");
    }
}
