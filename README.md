# archmap

Codebase architecture mapper in Rust with zero external crates. It
scans Rust, Go, Python, and TypeScript sources, extracts imports,
resolves them into a module dependency graph, and reports dependency
layers, cycles, layer violations, coupling hotspots, entrypoints,
orphans, and external dependencies. Diagrams export as Mermaid,
Graphviz DOT, and standalone SVG.

Live demo: https://mekala27-45.github.io/archmap/

## Why

Architecture drift is quiet. A domain module starts importing the
database layer, two services grow a cycle, one file becomes the
load bearing wall for half the codebase, and nobody notices until a
refactor touches all of it at once. archmap turns a repository into
that short answer offline, with no compiler, no package manager,
and no network access.

## Run it

```bash
cargo run -- demo
cargo run -- eval
cargo run -- scan .
cargo run -- scan examples/sample-repo
cargo run -- scan . --format markdown
cargo run -- scan . --format mermaid
cargo run -- scan . --out reports
cargo run -- scan . --ignore legacy --ignore fixtures
cargo run -- scan . --config archmap.json
```

Formats: `text`, `markdown`, `json`, `html`, `mermaid`, `dot`,
`svg`. The `--out` directory receives `report.txt`, `report.md`,
`report.json`, `report.html`, `diagram.mmd`, `diagram.dot`, and
`diagram.svg`. Exit codes: 0 ok, 1 eval failure, 2 refused input
or bad flags.

Config file shape:

```json
{
  "ignore": ["legacy", "fixtures"],
  "maxFiles": 5000,
  "maxFileBytes": 1000000
}
```

## What it does

- Scanning. Sorted recursive walk that skips version control,
  build output, dependency, and cache directories, never follows
  symlinked directories, and reads the Go module name from `go.mod`
  at the root. Rust, Go, Python, and TypeScript or JavaScript files
  become graph nodes.
- Import extraction. Rust `use` paths with brace group expansion,
  `mod` file declarations, and `extern crate`; Go single and block
  imports with aliases; Python absolute and relative imports,
  including parenthesized name lists; TypeScript and JavaScript
  `import`, `export ... from`, dynamic `import()`, and `require()`.
  Comments are stripped before extraction so commented imports
  cannot invent edges.
- Resolution. Rust crate, self, and super paths resolve by longest
  matching module prefix; Go imports resolve through the module
  prefix or a matching directory tail and fan out to the package
  files; Python dotted and relative imports resolve to modules or
  packages; TypeScript relative specifiers resolve across extensions
  and index files, with the `@/` alias mapped to `src/`. Anything
  else is classified as a standard library or third party external
  dependency, and internal looking imports that match nothing are
  reported as unresolved instead of dropped.
- Layers. Dependency depth comes from the condensed graph: leaves
  sit at depth 0 and every module sits one above its deepest
  dependency, with cycle members sharing a depth. Architecture
  layers (presentation, application, domain, infrastructure) come
  from directory names, deepest match first, and violations follow
  clean architecture rules: domain depends on no other named layer,
  application depends on domain, presentation depends on
  application and domain, infrastructure depends on domain and
  application. Unclassified modules are never flagged.
- Cycles. Tarjan strongly connected components, iterative so deep
  graphs cannot overflow the stack. Each cycle reports its members
  and one concrete example path that closes on itself. Self imports
  count as one module cycles.
- Coupling. Fan-in, fan-out, instability, abstractness from public
  surface share, and distance from the main sequence per module.
  Hotspot ranking combines dependents, dependencies, cycle
  membership, violation contact, size, and coupling distance, with
  the reasons printed next to every score.
- Entrypoints and orphans. Binary roots, main functions, main
  guards, and conventional entry files are detected with the reason
  stated. Orphans have dependents of zero without being entrypoints,
  and isolated modules have no internal edges at all.
- Health score. Starts at 100 with named deductions for cycles,
  layer violations, orphans, and unresolved imports, each capped,
  so the number can be argued with line by line.
- Reports. Text, Markdown with an embedded Mermaid diagram, JSON,
  escaped HTML with an inline SVG diagram and no scripts, plus
  standalone Mermaid, DOT, and SVG diagrams grouped by dependency
  depth. Output is deterministic: the same tree produces the same
  report byte for byte.

## Refusals

A missing or non-directory root, no source files, duplicate paths,
binary or non UTF-8 source, oversized files, scans over the file
limit, and invalid configuration refuse the whole scan with every
problem listed. A partial graph would report coupling numbers that
look exact and are not, so there is no partial mode.

## Demo data

`cargo run -- demo` analyzes a planted multi language shop codebase:
22 modules, 22 internal edges, 5 external dependencies, one cycle
between checkout and notify, two domain to infrastructure layer
violations, two orphans, one isolated module, max depth 5, health
score 78 of 100. `examples/sample-repo` is a clean 9 module tree
that scores 100.

## Verification

```bash
cargo test
cargo run -- eval
cargo run -- demo
cargo run -- scan examples/sample-repo
```

Tests cover the planted numbers, disk scanning, layer rules, ignore
patterns, report escaping, Go package fan out, and property checks
over seeded random graphs: fan counts add up to the edge count,
depth strictly increases along acyclic edges, metrics stay in
range, cycle paths close, and reports stay deterministic. The eval
command runs 31 labeled gates with hand derived expected values.

## Limits

Extraction is lexical, not compiler based. Macro produced imports,
dynamic loading with computed specifiers, re-export chains through
barrel files beyond direct specifiers, and build script wiring are
not followed. Layer classification reads directory names, so a
codebase with different naming lands in unclassified rather than
being judged wrongly. Abstractness is a public surface share, not a
type system measure. The SVG diagram draws at most 60 modules,
chosen by hotspot score, and says so in its caption when trimmed;
the text, JSON, Mermaid, and DOT outputs always carry every module.

## Roadmap

- Per package rollups for monorepos with cross package edges.
- Baseline comparison between two scans to gate architecture drift
  in continuous integration.
- Custom layer rules in the config file.
- Java and C sharp import extraction.
