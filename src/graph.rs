use crate::extract;
use crate::model::{
    Analysis, ArchLayer, Cycle, ExternalDep, ModuleNode, UnresolvedImport, Violation,
};
use crate::resolve::{Resolution, Resolver};
use crate::scan::ScanResult;
use std::collections::{BTreeMap, BTreeSet};

/// Classify a module into an architecture layer from its path.
pub fn classify_layer(path: &str) -> ArchLayer {
    let mut parts: Vec<String> = path.split('/').map(|s| s.to_ascii_lowercase()).collect();
    let stem = match parts.pop() {
        Some(last) => match last.rfind('.') {
            Some(idx) => last[..idx].to_string(),
            None => last,
        },
        None => String::new(),
    };
    // Directory segments decide first, deepest match wins, so
    // src/domain/repository.rs is domain even though a bare
    // repository directory would read as infrastructure. The file
    // stem only classifies flat layouts such as src/domain.rs.
    for segment in parts.iter().rev() {
        if let Some(layer) = layer_for_segment(segment) {
            return layer;
        }
    }
    layer_for_segment(&stem).unwrap_or(ArchLayer::Unclassified)
}

fn layer_for_segment(segment: &str) -> Option<ArchLayer> {
    match segment {
        "ui" | "web" | "api" | "handlers" | "handler" | "controllers" | "controller"
        | "routes" | "pages" | "components" | "views" | "view" | "presentation" | "cli"
        | "cmd" | "http" | "rest" | "graphql" | "frontend" => Some(ArchLayer::Presentation),
        "application" | "app" | "services" | "service" | "usecases" | "use_cases"
        | "use-cases" | "jobs" | "workers" | "worker" | "commands" | "queries"
        | "workflows" | "orchestration" => Some(ArchLayer::Application),
        "domain" | "core" | "models" | "model" | "entities" | "entity" | "logic"
        | "business" | "rules" => Some(ArchLayer::Domain),
        "infrastructure" | "infra" | "db" | "database" | "repositories" | "repository"
        | "storage" | "adapters" | "adapter" | "clients" | "client" | "persistence"
        | "cache" | "queue" | "external" | "gateways" | "gateway" => {
            Some(ArchLayer::Infrastructure)
        }
        _ => None,
    }
}

/// Tarjan strongly connected components, iterative so deep graphs do
/// not overflow the stack. Components come back sorted by their
/// smallest member path for deterministic output.
pub fn strongly_connected(adjacency: &[Vec<usize>]) -> Vec<Vec<usize>> {
    let n = adjacency.len();
    let mut index_of = vec![usize::MAX; n];
    let mut lowlink = vec![0usize; n];
    let mut on_stack = vec![false; n];
    let mut stack: Vec<usize> = Vec::new();
    let mut next_index = 0usize;
    let mut components: Vec<Vec<usize>> = Vec::new();

    for root in 0..n {
        if index_of[root] != usize::MAX {
            continue;
        }
        // Work stack of (node, next neighbor position).
        let mut work: Vec<(usize, usize)> = vec![(root, 0)];
        index_of[root] = next_index;
        lowlink[root] = next_index;
        next_index += 1;
        stack.push(root);
        on_stack[root] = true;
        while let Some(&(node, child_pos)) = work.last() {
            if child_pos < adjacency[node].len() {
                let neighbor = adjacency[node][child_pos];
                work.last_mut().expect("work").1 += 1;
                if index_of[neighbor] == usize::MAX {
                    index_of[neighbor] = next_index;
                    lowlink[neighbor] = next_index;
                    next_index += 1;
                    stack.push(neighbor);
                    on_stack[neighbor] = true;
                    work.push((neighbor, 0));
                } else if on_stack[neighbor] {
                    lowlink[node] = lowlink[node].min(index_of[neighbor]);
                }
            } else {
                work.pop();
                if let Some(&(parent, _)) = work.last() {
                    lowlink[parent] = lowlink[parent].min(lowlink[node]);
                }
                if lowlink[node] == index_of[node] {
                    let mut component = Vec::new();
                    loop {
                        let member = stack.pop().expect("component member");
                        on_stack[member] = false;
                        component.push(member);
                        if member == node {
                            break;
                        }
                    }
                    component.sort_unstable();
                    components.push(component);
                }
            }
        }
    }
    components.sort_by(|a, b| a.first().cmp(&b.first()));
    components
}

/// One concrete cycle path inside a component, starting and ending at
/// the smallest member. Depth first search over component edges.
fn example_cycle(component: &[usize], adjacency: &[Vec<usize>]) -> Vec<usize> {
    if component.len() == 1 {
        return vec![component[0], component[0]];
    }
    let members: BTreeSet<usize> = component.iter().copied().collect();
    let start = component[0];
    let mut path = vec![start];
    let mut visited: BTreeSet<usize> = BTreeSet::new();
    visited.insert(start);
    fn dfs(
        node: usize,
        start: usize,
        members: &BTreeSet<usize>,
        adjacency: &[Vec<usize>],
        path: &mut Vec<usize>,
        visited: &mut BTreeSet<usize>,
    ) -> bool {
        for &neighbor in &adjacency[node] {
            if !members.contains(&neighbor) {
                continue;
            }
            if neighbor == start && path.len() > 1 {
                path.push(start);
                return true;
            }
            if visited.insert(neighbor) {
                path.push(neighbor);
                if dfs(neighbor, start, members, adjacency, path, visited) {
                    return true;
                }
                path.pop();
                visited.remove(&neighbor);
            }
        }
        false
    }
    if dfs(start, start, &members, adjacency, &mut path, &mut visited) {
        path
    } else {
        let mut fallback = component.to_vec();
        fallback.push(start);
        fallback
    }
}

pub fn analyze(scan: &ScanResult, root_label: &str) -> Analysis {
    let files = &scan.files;
    let resolver = Resolver::new(files, scan.go_module.clone());

    let mut edge_set: BTreeSet<(usize, usize)> = BTreeSet::new();
    let mut self_edges: BTreeSet<usize> = BTreeSet::new();
    let mut external_map: BTreeMap<(String, String), ExternalDep> = BTreeMap::new();
    let mut unresolved_set: BTreeSet<(String, String)> = BTreeSet::new();

    for (idx, file) in files.iter().enumerate() {
        for import in extract::extract(file) {
            match resolver.resolve(idx, &import) {
                Resolution::Internal(targets) => {
                    for target in targets {
                        if target == idx {
                            self_edges.insert(idx);
                        } else {
                            edge_set.insert((idx, target));
                        }
                    }
                }
                Resolution::External {
                    name,
                    standard_library,
                } => {
                    let key = (file.language.name().to_string(), name.clone());
                    let entry = external_map.entry(key).or_insert_with(|| ExternalDep {
                        name: name.clone(),
                        language: file.language,
                        standard_library,
                        used_by: Vec::new(),
                    });
                    if !entry.used_by.contains(&file.path) {
                        entry.used_by.push(file.path.clone());
                    }
                }
                Resolution::Unresolved => {
                    unresolved_set.insert((file.path.clone(), import.spec.clone()));
                }
                Resolution::Ignored => {}
            }
        }
    }

    let n = files.len();
    let mut adjacency: Vec<Vec<usize>> = vec![Vec::new(); n];
    let mut fan_in = vec![0usize; n];
    let mut fan_out = vec![0usize; n];
    for &(from, to) in &edge_set {
        adjacency[from].push(to);
        fan_out[from] += 1;
        fan_in[to] += 1;
    }
    for neighbors in adjacency.iter_mut() {
        neighbors.sort_unstable();
        neighbors.dedup();
    }

    let components = strongly_connected(&adjacency);
    let mut component_of = vec![0usize; n];
    for (cid, component) in components.iter().enumerate() {
        for &member in component {
            component_of[member] = cid;
        }
    }

    // Depth on the condensed graph: leaves with no internal
    // dependencies sit at depth 0, and every other component sits
    // one above its deepest dependency. Postorder over components
    // keeps this linear and iterative.
    let comp_count = components.len();
    let mut comp_deps: Vec<BTreeSet<usize>> = vec![BTreeSet::new(); comp_count];
    for &(from, to) in &edge_set {
        let (a, b) = (component_of[from], component_of[to]);
        if a != b {
            comp_deps[a].insert(b);
        }
    }
    let mut comp_depth = vec![0usize; comp_count];
    let mut state = vec![0u8; comp_count]; // 0 unseen, 1 visiting, 2 done
    for start in 0..comp_count {
        if state[start] == 2 {
            continue;
        }
        let mut work: Vec<(usize, bool)> = vec![(start, false)];
        while let Some((node, expanded)) = work.pop() {
            if expanded {
                state[node] = 2;
                let depth = comp_deps[node]
                    .iter()
                    .map(|dep| comp_depth[*dep] + 1)
                    .max()
                    .unwrap_or(0);
                comp_depth[node] = depth;
                continue;
            }
            if state[node] != 0 {
                continue;
            }
            state[node] = 1;
            work.push((node, true));
            for dep in &comp_deps[node] {
                if state[*dep] == 0 {
                    work.push((*dep, false));
                }
            }
        }
    }

    let mut in_cycle = vec![false; n];
    let mut cycles: Vec<Cycle> = Vec::new();
    for component in &components {
        if component.len() > 1 {
            for &member in component {
                in_cycle[member] = true;
            }
            cycles.push(Cycle {
                members: component.iter().map(|i| files[*i].path.clone()).collect(),
                example_path: example_cycle(component, &adjacency)
                    .iter()
                    .map(|i| files[*i].path.clone())
                    .collect(),
            });
        }
    }
    for &idx in &self_edges {
        in_cycle[idx] = true;
        cycles.push(Cycle {
            members: vec![files[idx].path.clone()],
            example_path: vec![files[idx].path.clone(), files[idx].path.clone()],
        });
    }
    cycles.sort_by(|a, b| a.members.first().cmp(&b.members.first()));

    let layers: Vec<ArchLayer> = files.iter().map(|f| classify_layer(&f.path)).collect();
    let mut violations: Vec<Violation> = Vec::new();
    let mut violation_count = vec![0usize; n];
    for &(from, to) in &edge_set {
        if !layers[from].may_depend_on(layers[to]) {
            violations.push(Violation {
                from: files[from].path.clone(),
                to: files[to].path.clone(),
                from_layer: layers[from],
                to_layer: layers[to],
            });
            violation_count[from] += 1;
            violation_count[to] += 1;
        }
    }
    violations.sort_by(|a, b| (&a.from, &a.to).cmp(&(&b.from, &b.to)));

    let mut modules: Vec<ModuleNode> = Vec::with_capacity(n);
    for idx in 0..n {
        let file = &files[idx];
        let instability = if fan_in[idx] + fan_out[idx] == 0 {
            0.0
        } else {
            fan_out[idx] as f64 / (fan_in[idx] + fan_out[idx]) as f64
        };
        let abstractness = extract::abstractness(file);
        let distance = (abstractness + instability - 1.0).abs();
        let mut reasons: Vec<String> = Vec::new();
        let mut score = fan_in[idx] as f64 * 3.0 + fan_out[idx] as f64 * 2.0;
        if fan_in[idx] >= 3 {
            reasons.push(format!("{} modules depend on it", fan_in[idx]));
        }
        if fan_out[idx] >= 3 {
            reasons.push(format!("depends on {} modules", fan_out[idx]));
        }
        if in_cycle[idx] {
            score += 10.0;
            reasons.push("sits inside a dependency cycle".to_string());
        }
        if violation_count[idx] > 0 {
            score += violation_count[idx] as f64 * 5.0;
            reasons.push(format!(
                "touches {} layer violation(s)",
                violation_count[idx]
            ));
        }
        if file.code_lines >= 300 {
            score += (file.code_lines as f64 / 100.0).min(8.0);
            reasons.push(format!("{} code lines", file.code_lines));
        }
        if distance >= 0.7 && fan_in[idx] + fan_out[idx] >= 2 {
            score += 2.0;
            reasons.push(format!("coupling distance {distance:.2} from the main sequence"));
        }
        modules.push(ModuleNode {
            path: file.path.clone(),
            language: file.language,
            lines: file.lines,
            code_lines: file.code_lines,
            depth: comp_depth[component_of[idx]],
            layer: layers[idx],
            fan_in: fan_in[idx],
            fan_out: fan_out[idx],
            instability,
            abstractness,
            distance,
            entrypoint: extract::entrypoint_reason(file),
            in_cycle: in_cycle[idx],
            hotspot_score: score,
            hotspot_reasons: reasons,
        });
    }

    let entrypoints: Vec<String> = modules
        .iter()
        .filter(|m| m.entrypoint.is_some())
        .map(|m| m.path.clone())
        .collect();
    let orphans: Vec<String> = modules
        .iter()
        .filter(|m| m.fan_in == 0 && m.entrypoint.is_none() && m.fan_out > 0)
        .map(|m| m.path.clone())
        .collect();
    let isolated: Vec<String> = modules
        .iter()
        .filter(|m| m.fan_in == 0 && m.fan_out == 0 && m.entrypoint.is_none())
        .map(|m| m.path.clone())
        .collect();

    let mut hotspot_order: Vec<usize> = (0..n).collect();
    hotspot_order.sort_by(|a, b| {
        modules[*b]
            .hotspot_score
            .partial_cmp(&modules[*a].hotspot_score)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then_with(|| modules[*a].path.cmp(&modules[*b].path))
    });
    let hotspots: Vec<String> = hotspot_order
        .iter()
        .filter(|idx| modules[**idx].hotspot_score > 0.0)
        .take(10)
        .map(|idx| modules[*idx].path.clone())
        .collect();

    let mut language_counts: BTreeMap<String, usize> = BTreeMap::new();
    let mut layer_counts: BTreeMap<String, usize> = BTreeMap::new();
    for module in &modules {
        *language_counts
            .entry(module.language.name().to_string())
            .or_insert(0) += 1;
        *layer_counts
            .entry(module.layer.name().to_string())
            .or_insert(0) += 1;
    }

    let mut external: Vec<ExternalDep> = external_map.into_values().collect();
    for dep in external.iter_mut() {
        dep.used_by.sort();
        dep.used_by.dedup();
    }
    external.sort_by(|a, b| {
        (a.language.name(), &a.name).cmp(&(b.language.name(), &b.name))
    });

    let unresolved: Vec<UnresolvedImport> = unresolved_set
        .into_iter()
        .map(|(from, spec)| UnresolvedImport { from, spec })
        .collect();

    // Health score with named deductions, so the number can be
    // argued with line by line instead of trusted blindly.
    let mut score: i64 = 100;
    let mut notes: Vec<String> = Vec::new();
    let cycle_deduction = (cycles.len() as i64 * 8).min(32);
    if cycle_deduction > 0 {
        score -= cycle_deduction;
        notes.push(format!(
            "-{cycle_deduction} for {} dependency cycle(s)",
            cycles.len()
        ));
    }
    let violation_deduction = (violations.len() as i64 * 4).min(20);
    if violation_deduction > 0 {
        score -= violation_deduction;
        notes.push(format!(
            "-{violation_deduction} for {} layer violation(s)",
            violations.len()
        ));
    }
    let orphan_deduction = ((orphans.len() + isolated.len()) as i64 * 2).min(10);
    if orphan_deduction > 0 {
        score -= orphan_deduction;
        notes.push(format!(
            "-{orphan_deduction} for {} orphan or isolated module(s)",
            orphans.len() + isolated.len()
        ));
    }
    let unresolved_deduction = (unresolved.len() as i64).min(8);
    if unresolved_deduction > 0 {
        score -= unresolved_deduction;
        notes.push(format!(
            "-{unresolved_deduction} for {} unresolved internal import(s)",
            unresolved.len()
        ));
    }
    if notes.is_empty() {
        notes.push("no deductions: no cycles, violations, orphans, or unresolved imports".to_string());
    }
    score = score.clamp(0, 100);

    Analysis {
        root_label: root_label.to_string(),
        max_depth: modules.iter().map(|m| m.depth).max().unwrap_or(0),
        total_lines: modules.iter().map(|m| m.lines).sum(),
        total_code_lines: modules.iter().map(|m| m.code_lines).sum(),
        modules,
        edges: edge_set.into_iter().collect(),
        self_edges: self_edges.into_iter().collect(),
        cycles,
        violations,
        external,
        unresolved,
        entrypoints,
        orphans,
        isolated,
        hotspots,
        language_counts,
        layer_counts,
        health_score: score,
        health_notes: notes,
    }
}
