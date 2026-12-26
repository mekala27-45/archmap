use crate::json;
use crate::model::Analysis;
use std::collections::{BTreeMap, BTreeSet};

pub fn escape_html(value: &str) -> String {
    value
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

fn summary_lines(analysis: &Analysis) -> Vec<String> {
    let mut lines = Vec::new();
    lines.push(format!("archmap report for {}", analysis.root_label));
    lines.push(format!(
        "modules {} | internal edges {} | external dependencies {} | cycles {} | layer violations {}",
        analysis.modules.len(),
        analysis.edges.len(),
        analysis.external.len(),
        analysis.cycles.len(),
        analysis.violations.len()
    ));
    lines.push(format!(
        "lines {} | code lines {} | max dependency depth {} | health score {}/100",
        analysis.total_lines, analysis.total_code_lines, analysis.max_depth,
        analysis.health_score
    ));
    let languages: Vec<String> = analysis
        .language_counts
        .iter()
        .map(|(name, count)| format!("{name} {count}"))
        .collect();
    lines.push(format!("languages: {}", languages.join(", ")));
    let layers: Vec<String> = analysis
        .layer_counts
        .iter()
        .map(|(name, count)| format!("{name} {count}"))
        .collect();
    lines.push(format!("layers: {}", layers.join(", ")));
    for note in &analysis.health_notes {
        lines.push(format!("health {note}"));
    }
    lines
}

fn depth_bands(analysis: &Analysis) -> BTreeMap<usize, Vec<String>> {
    let mut bands: BTreeMap<usize, Vec<String>> = BTreeMap::new();
    for module in &analysis.modules {
        bands
            .entry(module.depth)
            .or_default()
            .push(module.path.clone());
    }
    bands
}

pub fn text_report(analysis: &Analysis) -> String {
    let mut out = String::new();
    for line in summary_lines(analysis) {
        out.push_str(&line);
        out.push('\n');
    }

    out.push_str("\ndependency layers (depth 0 is foundation, higher depends on lower)\n");
    for (depth, paths) in depth_bands(analysis).iter().rev() {
        out.push_str(&format!("depth {depth}: {}\n", paths.join(", ")));
    }

    out.push_str("\nentrypoints\n");
    if analysis.entrypoints.is_empty() {
        out.push_str("- none detected\n");
    }
    for path in &analysis.entrypoints {
        let reason = analysis
            .modules
            .iter()
            .find(|m| &m.path == path)
            .and_then(|m| m.entrypoint.clone())
            .unwrap_or_default();
        out.push_str(&format!("- {path} ({reason})\n"));
    }

    out.push_str("\ncycles\n");
    if analysis.cycles.is_empty() {
        out.push_str("- none\n");
    }
    for cycle in &analysis.cycles {
        out.push_str(&format!(
            "- {} module(s): {}\n",
            cycle.members.len(),
            cycle.example_path.join(" -> ")
        ));
    }

    out.push_str("\nlayer violations\n");
    if analysis.violations.is_empty() {
        out.push_str("- none\n");
    }
    for violation in &analysis.violations {
        out.push_str(&format!(
            "- {} ({}) depends on {} ({})\n",
            violation.from,
            violation.from_layer.name(),
            violation.to,
            violation.to_layer.name()
        ));
    }

    out.push_str("\ncoupling hotspots\n");
    for path in &analysis.hotspots {
        if let Some(module) = analysis.modules.iter().find(|m| &m.path == path) {
            out.push_str(&format!(
                "- {} score {:.1} fan-in {} fan-out {} instability {:.2} abstractness {:.2} distance {:.2}",
                module.path,
                module.hotspot_score,
                module.fan_in,
                module.fan_out,
                module.instability,
                module.abstractness,
                module.distance
            ));
            if !module.hotspot_reasons.is_empty() {
                out.push_str(&format!("; {}", module.hotspot_reasons.join("; ")));
            }
            out.push('\n');
        }
    }

    out.push_str("\norphans (nothing depends on them, not entrypoints)\n");
    if analysis.orphans.is_empty() && analysis.isolated.is_empty() {
        out.push_str("- none\n");
    }
    for path in &analysis.orphans {
        out.push_str(&format!("- {path}\n"));
    }
    for path in &analysis.isolated {
        out.push_str(&format!("- {path} (isolated, no internal edges)\n"));
    }

    out.push_str("\nexternal dependencies\n");
    if analysis.external.is_empty() {
        out.push_str("- none\n");
    }
    for dep in &analysis.external {
        out.push_str(&format!(
            "- {} {} ({}) used by {}\n",
            dep.language.name(),
            dep.name,
            if dep.standard_library {
                "standard library"
            } else {
                "third party"
            },
            dep.used_by.join(", ")
        ));
    }

    if !analysis.unresolved.is_empty() {
        out.push_str("\nunresolved internal imports\n");
        for item in &analysis.unresolved {
            out.push_str(&format!("- {} imports {}\n", item.from, item.spec));
        }
    }
    out
}

pub fn markdown_report(analysis: &Analysis) -> String {
    let mut out = String::new();
    out.push_str(&format!("# Architecture map: {}\n\n", analysis.root_label));
    for line in summary_lines(analysis).into_iter().skip(1) {
        out.push_str(&format!("- {line}\n"));
    }
    out.push_str("\n## Dependency layers\n\n");
    out.push_str("Depth 0 is foundation. Higher depth depends on lower depth.\n\n");
    for (depth, paths) in depth_bands(analysis).iter().rev() {
        out.push_str(&format!("- Depth {depth}: {}\n", paths.join(", ")));
    }
    out.push_str("\n## Cycles\n\n");
    if analysis.cycles.is_empty() {
        out.push_str("None.\n");
    }
    for cycle in &analysis.cycles {
        out.push_str(&format!("- {}\n", cycle.example_path.join(" -> ")));
    }
    out.push_str("\n## Layer violations\n\n");
    if analysis.violations.is_empty() {
        out.push_str("None.\n");
    }
    for violation in &analysis.violations {
        out.push_str(&format!(
            "- `{}` ({}) depends on `{}` ({})\n",
            violation.from,
            violation.from_layer.name(),
            violation.to,
            violation.to_layer.name()
        ));
    }
    out.push_str("\n## Coupling hotspots\n\n");
    out.push_str("| Module | Score | Fan-in | Fan-out | Instability | Abstractness | Distance |\n");
    out.push_str("| --- | ---: | ---: | ---: | ---: | ---: | ---: |\n");
    for path in &analysis.hotspots {
        if let Some(m) = analysis.modules.iter().find(|m| &m.path == path) {
            out.push_str(&format!(
                "| `{}` | {:.1} | {} | {} | {:.2} | {:.2} | {:.2} |\n",
                m.path, m.hotspot_score, m.fan_in, m.fan_out, m.instability, m.abstractness,
                m.distance
            ));
        }
    }
    out.push_str("\n## Entrypoints, orphans, external dependencies\n\n");
    out.push_str(&format!(
        "- Entrypoints: {}\n",
        join_or_none(&analysis.entrypoints)
    ));
    out.push_str(&format!("- Orphans: {}\n", join_or_none(&analysis.orphans)));
    out.push_str(&format!(
        "- Isolated: {}\n",
        join_or_none(&analysis.isolated)
    ));
    for dep in &analysis.external {
        out.push_str(&format!(
            "- External {} `{}` ({}) used by {}\n",
            dep.language.name(),
            dep.name,
            if dep.standard_library {
                "standard library"
            } else {
                "third party"
            },
            dep.used_by.join(", ")
        ));
    }
    if !analysis.unresolved.is_empty() {
        out.push_str("\n## Unresolved internal imports\n\n");
        for item in &analysis.unresolved {
            out.push_str(&format!("- `{}` imports `{}`\n", item.from, item.spec));
        }
    }
    out.push_str("\n## Diagram\n\n```mermaid\n");
    out.push_str(&mermaid_diagram(analysis));
    out.push_str("```\n");
    out
}

fn join_or_none(values: &[String]) -> String {
    if values.is_empty() {
        "none".to_string()
    } else {
        values.join(", ")
    }
}

pub fn json_report(analysis: &Analysis) -> String {
    let mut out = String::new();
    out.push_str("{\n");
    out.push_str(&format!(
        "  \"root\": {},\n  \"healthScore\": {},\n  \"modules\": {},\n  \"internalEdges\": {},\n  \"maxDepth\": {},\n",
        json::quoted(&analysis.root_label),
        analysis.health_score,
        analysis.modules.len(),
        analysis.edges.len(),
        analysis.max_depth
    ));
    out.push_str("  \"moduleList\": [");
    let module_items: Vec<String> = analysis
        .modules
        .iter()
        .map(|m| {
            format!(
                "{{\"path\":{},\"language\":{},\"depth\":{},\"layer\":{},\"fanIn\":{},\"fanOut\":{},\"instability\":{:.3},\"abstractness\":{:.3},\"distance\":{:.3},\"codeLines\":{},\"inCycle\":{},\"hotspotScore\":{:.1}}}",
                json::quoted(&m.path),
                json::quoted(m.language.name()),
                m.depth,
                json::quoted(m.layer.name()),
                m.fan_in,
                m.fan_out,
                m.instability,
                m.abstractness,
                m.distance,
                m.code_lines,
                m.in_cycle,
                m.hotspot_score
            )
        })
        .collect();
    out.push_str(&module_items.join(","));
    out.push_str("],\n  \"edges\": [");
    let edge_items: Vec<String> = analysis
        .edge_paths()
        .iter()
        .map(|(a, b)| format!("[{},{}]", json::quoted(a), json::quoted(b)))
        .collect();
    out.push_str(&edge_items.join(","));
    out.push_str("],\n  \"cycles\": [");
    let cycle_items: Vec<String> = analysis
        .cycles
        .iter()
        .map(|cycle| {
            let members: Vec<String> =
                cycle.members.iter().map(|m| json::quoted(m)).collect();
            format!("[{}]", members.join(","))
        })
        .collect();
    out.push_str(&cycle_items.join(","));
    out.push_str("],\n  \"violations\": [");
    let violation_items: Vec<String> = analysis
        .violations
        .iter()
        .map(|v| {
            format!(
                "{{\"from\":{},\"to\":{},\"fromLayer\":{},\"toLayer\":{}}}",
                json::quoted(&v.from),
                json::quoted(&v.to),
                json::quoted(v.from_layer.name()),
                json::quoted(v.to_layer.name())
            )
        })
        .collect();
    out.push_str(&violation_items.join(","));
    out.push_str("],\n  \"entrypoints\": [");
    out.push_str(
        &analysis
            .entrypoints
            .iter()
            .map(|p| json::quoted(p))
            .collect::<Vec<_>>()
            .join(","),
    );
    out.push_str("],\n  \"orphans\": [");
    out.push_str(
        &analysis
            .orphans
            .iter()
            .map(|p| json::quoted(p))
            .collect::<Vec<_>>()
            .join(","),
    );
    out.push_str("],\n  \"isolated\": [");
    out.push_str(
        &analysis
            .isolated
            .iter()
            .map(|p| json::quoted(p))
            .collect::<Vec<_>>()
            .join(","),
    );
    out.push_str("],\n  \"external\": [");
    let external_items: Vec<String> = analysis
        .external
        .iter()
        .map(|dep| {
            format!(
                "{{\"name\":{},\"language\":{},\"standardLibrary\":{},\"usedBy\":[{}]}}",
                json::quoted(&dep.name),
                json::quoted(dep.language.name()),
                dep.standard_library,
                dep.used_by
                    .iter()
                    .map(|p| json::quoted(p))
                    .collect::<Vec<_>>()
                    .join(",")
            )
        })
        .collect();
    out.push_str(&external_items.join(","));
    out.push_str("],\n  \"unresolved\": [");
    let unresolved_items: Vec<String> = analysis
        .unresolved
        .iter()
        .map(|item| {
            format!(
                "{{\"from\":{},\"spec\":{}}}",
                json::quoted(&item.from),
                json::quoted(&item.spec)
            )
        })
        .collect();
    out.push_str(&unresolved_items.join(","));
    out.push_str("]\n}\n");
    out
}

fn node_id(index: usize) -> String {
    format!("n{index}")
}

/// Mermaid flowchart grouped by dependency depth. Cycle members get
/// a red class and entrypoints a green class.
pub fn mermaid_diagram(analysis: &Analysis) -> String {
    let mut out = String::from("flowchart TD\n");
    let bands = depth_bands(analysis);
    for (depth, paths) in bands.iter().rev() {
        out.push_str(&format!("  subgraph depth{depth}[\"depth {depth}\"]\n"));
        for path in paths {
            if let Some(idx) = analysis.module_index(path) {
                out.push_str(&format!(
                    "    {}[\"{}\"]\n",
                    node_id(idx),
                    path.replace('"', "'")
                ));
            }
        }
        out.push_str("  end\n");
    }
    for &(from, to) in &analysis.edges {
        out.push_str(&format!("  {} --> {}\n", node_id(from), node_id(to)));
    }
    for &idx in &analysis.self_edges {
        out.push_str(&format!("  {} --> {}\n", node_id(idx), node_id(idx)));
    }
    out.push_str("  classDef cycle fill:#fde2e2,stroke:#c0392b,color:#641e16;\n");
    out.push_str("  classDef entry fill:#dcf5e5,stroke:#1e8449,color:#145a32;\n");
    let cycle_nodes: Vec<String> = analysis
        .modules
        .iter()
        .enumerate()
        .filter(|(_, m)| m.in_cycle)
        .map(|(idx, _)| node_id(idx))
        .collect();
    if !cycle_nodes.is_empty() {
        out.push_str(&format!("  class {} cycle;\n", cycle_nodes.join(",")));
    }
    let entry_nodes: Vec<String> = analysis
        .modules
        .iter()
        .enumerate()
        .filter(|(_, m)| m.entrypoint.is_some() && !m.in_cycle)
        .map(|(idx, _)| node_id(idx))
        .collect();
    if !entry_nodes.is_empty() {
        out.push_str(&format!("  class {} entry;\n", entry_nodes.join(",")));
    }
    out
}

/// Graphviz DOT with one cluster per dependency depth.
pub fn dot_diagram(analysis: &Analysis) -> String {
    let mut out = String::from("digraph archmap {\n  rankdir=TB;\n  node [shape=box, style=rounded];\n");
    for (depth, paths) in depth_bands(analysis).iter().rev() {
        out.push_str(&format!(
            "  subgraph cluster_depth{depth} {{\n    label=\"depth {depth}\";\n"
        ));
        for path in paths {
            if let Some(idx) = analysis.module_index(path) {
                let module = &analysis.modules[idx];
                let color = if module.in_cycle {
                    ", color=\"#c0392b\", fillcolor=\"#fde2e2\", style=\"rounded,filled\""
                } else if module.entrypoint.is_some() {
                    ", color=\"#1e8449\", fillcolor=\"#dcf5e5\", style=\"rounded,filled\""
                } else {
                    ""
                };
                out.push_str(&format!(
                    "    {} [label=\"{}\"{color}];\n",
                    node_id(idx),
                    path.replace('"', "'")
                ));
            }
        }
        out.push_str("  }\n");
    }
    for &(from, to) in &analysis.edges {
        out.push_str(&format!("  {} -> {};\n", node_id(from), node_id(to)));
    }
    for &idx in &analysis.self_edges {
        out.push_str(&format!("  {} -> {};\n", node_id(idx), node_id(idx)));
    }
    out.push_str("}\n");
    out
}

const SVG_NODE_CAP: usize = 60;

/// Standalone SVG architecture diagram. Rows are dependency depths
/// with entrypoints near the top and foundation modules at the
/// bottom. At most 60 modules are drawn, chosen by hotspot score,
/// and the caption says when the drawing is trimmed.
pub fn svg_diagram(analysis: &Analysis) -> String {
    let mut order: Vec<usize> = (0..analysis.modules.len()).collect();
    order.sort_by(|a, b| {
        analysis.modules[*b]
            .hotspot_score
            .partial_cmp(&analysis.modules[*a].hotspot_score)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then_with(|| analysis.modules[*a].path.cmp(&analysis.modules[*b].path))
    });
    let shown: BTreeSet<usize> = order.into_iter().take(SVG_NODE_CAP).collect();
    let trimmed = analysis.modules.len() > shown.len();

    let mut rows: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
    for &idx in &shown {
        rows.entry(analysis.modules[idx].depth)
            .or_default()
            .push(idx);
    }
    for row in rows.values_mut() {
        row.sort_by(|a, b| analysis.modules[*a].path.cmp(&analysis.modules[*b].path));
    }
    let depths_desc: Vec<usize> = rows.keys().rev().copied().collect();
    let max_cols = rows.values().map(|row| row.len()).max().unwrap_or(1);
    let node_w = 210usize;
    let node_h = 36usize;
    let gap_x = 18usize;
    let gap_y = 54usize;
    let margin = 24usize;
    let width = margin * 2 + max_cols * node_w + (max_cols - 1) * gap_x;
    let height = margin * 2 + 30 + depths_desc.len() * (node_h + gap_y);

    let mut positions: BTreeMap<usize, (usize, usize)> = BTreeMap::new();
    for (row_idx, depth) in depths_desc.iter().enumerate() {
        let row = &rows[depth];
        let row_width = row.len() * node_w + (row.len() - 1) * gap_x;
        let start_x = (width - row_width) / 2;
        let y = margin + 30 + row_idx * (node_h + gap_y);
        for (col, idx) in row.iter().enumerate() {
            positions.insert(*idx, (start_x + col * (node_w + gap_x), y));
        }
    }

    let cycle_pairs: BTreeSet<(usize, usize)> = {
        let mut pairs = BTreeSet::new();
        for cycle in &analysis.cycles {
            let members: BTreeSet<usize> = cycle
                .members
                .iter()
                .filter_map(|path| analysis.module_index(path))
                .collect();
            for &(from, to) in &analysis.edges {
                if members.contains(&from) && members.contains(&to) {
                    pairs.insert((from, to));
                }
            }
        }
        pairs
    };

    let mut out = String::new();
    out.push_str(&format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{width}\" height=\"{height}\" viewBox=\"0 0 {width} {height}\" role=\"img\" aria-label=\"Architecture diagram for {}\">\n",
        escape_html(&analysis.root_label)
    ));
    out.push_str("<defs><marker id=\"arrow\" viewBox=\"0 0 10 10\" refX=\"9\" refY=\"5\" markerWidth=\"7\" markerHeight=\"7\" orient=\"auto-start-reverse\"><path d=\"M 0 0 L 10 5 L 0 10 z\" fill=\"#5b6b8c\"/></marker>");
    out.push_str("<marker id=\"arrowCycle\" viewBox=\"0 0 10 10\" refX=\"9\" refY=\"5\" markerWidth=\"7\" markerHeight=\"7\" orient=\"auto-start-reverse\"><path d=\"M 0 0 L 10 5 L 0 10 z\" fill=\"#c0392b\"/></marker></defs>\n");
    out.push_str(&format!(
        "<rect width=\"{width}\" height=\"{height}\" fill=\"#f7f9ff\"/>\n"
    ));
    out.push_str(&format!(
        "<text x=\"{margin}\" y=\"{}\" font-family=\"system-ui, sans-serif\" font-size=\"16\" font-weight=\"700\" fill=\"#16213e\">{} architecture, health {}/100{}</text>\n",
        margin + 6,
        escape_html(&analysis.root_label),
        analysis.health_score,
        if trimmed {
            format!(" (top {} of {} modules)", shown.len(), analysis.modules.len())
        } else {
            String::new()
        }
    ));

    for (row_idx, depth) in depths_desc.iter().enumerate() {
        let y = margin + 30 + row_idx * (node_h + gap_y);
        out.push_str(&format!(
            "<text x=\"{margin}\" y=\"{}\" font-family=\"system-ui, sans-serif\" font-size=\"11\" fill=\"#5b6b8c\">depth {depth}</text>\n",
            y - 6
        ));
    }

    for &(from, to) in &analysis.edges {
        if let (Some(&(x1, y1)), Some(&(x2, y2))) = (positions.get(&from), positions.get(&to)) {
            let cycle = cycle_pairs.contains(&(from, to));
            out.push_str(&format!(
                "<line x1=\"{}\" y1=\"{}\" x2=\"{}\" y2=\"{}\" stroke=\"{}\" stroke-width=\"{}\" marker-end=\"url(#{})\" opacity=\"0.75\"/>\n",
                x1 + node_w / 2,
                y1 + node_h,
                x2 + node_w / 2,
                y2,
                if cycle { "#c0392b" } else { "#5b6b8c" },
                if cycle { 2 } else { 1 },
                if cycle { "arrowCycle" } else { "arrow" }
            ));
        }
    }

    for &idx in &shown {
        let module = &analysis.modules[idx];
        let (x, y) = positions[&idx];
        let (fill, stroke) = if module.in_cycle {
            ("#fde2e2", "#c0392b")
        } else if module.entrypoint.is_some() {
            ("#dcf5e5", "#1e8449")
        } else {
            ("#ffffff", "#8ea2c9")
        };
        let label: String = module.path.chars().take(30).collect();
        out.push_str(&format!(
            "<g><rect x=\"{x}\" y=\"{y}\" width=\"{node_w}\" height=\"{node_h}\" rx=\"8\" fill=\"{fill}\" stroke=\"{stroke}\"/><text x=\"{}\" y=\"{}\" text-anchor=\"middle\" font-family=\"ui-monospace, monospace\" font-size=\"11\" fill=\"#16213e\">{}</text><title>{} fan-in {} fan-out {}</title></g>\n",
            x + node_w / 2,
            y + node_h / 2 + 4,
            escape_html(&label),
            escape_html(&module.path),
            module.fan_in,
            module.fan_out
        ));
    }
    out.push_str("</svg>\n");
    out
}

/// Self contained HTML report with the SVG diagram inline and no
/// scripts. All module paths are escaped.
pub fn html_report(analysis: &Analysis) -> String {
    let mut out = String::new();
    out.push_str("<!doctype html>\n<html lang=\"en\">\n<head>\n<meta charset=\"utf-8\">\n");
    out.push_str(&format!(
        "<title>archmap report: {}</title>\n",
        escape_html(&analysis.root_label)
    ));
    out.push_str("<style>body{font-family:system-ui,sans-serif;margin:2rem;color:#16213e;background:#f7f9ff}table{border-collapse:collapse;background:#fff}th,td{border:1px solid #d5ddf2;padding:.4rem .6rem;text-align:left}code{font-family:ui-monospace,monospace}.card{background:#fff;border:1px solid #d5ddf2;border-radius:12px;padding:1rem;margin:1rem 0;overflow-x:auto}</style>\n</head>\n<body>\n");
    out.push_str(&format!(
        "<h1>Architecture map: {}</h1>\n",
        escape_html(&analysis.root_label)
    ));
    out.push_str("<div class=\"card\">\n");
    for line in summary_lines(analysis).into_iter().skip(1) {
        out.push_str(&format!("<p>{}</p>\n", escape_html(&line)));
    }
    out.push_str("</div>\n<div class=\"card\">\n");
    out.push_str(&svg_diagram(analysis));
    out.push_str("</div>\n");

    out.push_str("<div class=\"card\"><h2>Coupling hotspots</h2>\n<table>\n<tr><th>Module</th><th>Score</th><th>Fan-in</th><th>Fan-out</th><th>Depth</th><th>Layer</th></tr>\n");
    for path in &analysis.hotspots {
        if let Some(m) = analysis.modules.iter().find(|m| &m.path == path) {
            out.push_str(&format!(
                "<tr><td><code>{}</code></td><td>{:.1}</td><td>{}</td><td>{}</td><td>{}</td><td>{}</td></tr>\n",
                escape_html(&m.path),
                m.hotspot_score,
                m.fan_in,
                m.fan_out,
                m.depth,
                m.layer.name()
            ));
        }
    }
    out.push_str("</table></div>\n");

    out.push_str("<div class=\"card\"><h2>Cycles and layer violations</h2>\n");
    if analysis.cycles.is_empty() && analysis.violations.is_empty() {
        out.push_str("<p>None.</p>\n");
    }
    for cycle in &analysis.cycles {
        out.push_str(&format!(
            "<p>Cycle: <code>{}</code></p>\n",
            escape_html(&cycle.example_path.join(" -> "))
        ));
    }
    for violation in &analysis.violations {
        out.push_str(&format!(
            "<p>Violation: <code>{}</code> ({}) depends on <code>{}</code> ({})</p>\n",
            escape_html(&violation.from),
            violation.from_layer.name(),
            escape_html(&violation.to),
            violation.to_layer.name()
        ));
    }
    out.push_str("</div>\n</body>\n</html>\n");
    out
}
