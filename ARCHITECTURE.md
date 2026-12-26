# archmap architecture

## Shape

The crate is a pipeline with one direction of data flow:

1. `scan` walks a directory or validates an in-memory file list and
   returns sorted `SourceFile` values plus the Go module name.
2. `extract` reads import references out of each file, per language,
   after stripping comments.
3. `resolve` maps every reference to internal file indexes, an
   external dependency, an unresolved internal import, or nothing.
4. `graph` builds the dependency graph and computes components,
   depths, layers, violations, coupling, hotspots, and the health
   score into one `Analysis` value.
5. `report` renders that value as text, Markdown, JSON, HTML,
   Mermaid, DOT, or SVG. Renderers never recompute graph facts.

`sample` holds the planted demo codebase, `eval` holds labeled
gates over it, and `json` is a small parser and escaper used for
the config file and the JSON report. `model` owns the shared types
so modules depend on data, not on each other.

## Decisions

- Zero external crates. The scanners, Tarjan implementation, JSON
  handling, and diagram renderers are standard library code, so
  builds are reproducible offline and the binary runs anywhere.
- Lexical extraction instead of compiler front ends. The trade is
  explicit: macro produced imports and computed dynamic specifiers
  are missed, and in return one binary maps four languages in a
  mixed repository without installing four toolchains.
- Longest prefix resolution. `use crate::domain::order::Order` and
  `from domain.invoice import Invoice` both name an item inside a
  module. Trying progressively shorter prefixes lands both on the
  module file without a symbol table.
- Go package fan out. A Go import names a directory, so the edge
  goes to every non-test file in that package. File level coupling
  then reflects package coupling instead of hiding it behind one
  representative file.
- Directory first layer classification. The deepest matching
  directory segment decides the architecture layer and the file stem
  only classifies flat layouts, so `src/domain/repository.rs` stays
  domain. Unclassified modules are exempt from violation rules:
  a naming guess should never invent a finding.
- Iterative graph algorithms. Tarjan and the condensed depth pass
  use explicit work stacks, so a deep import chain cannot overflow
  the call stack on a large repository.
- Refuse partial scans. Unreadable, binary, oversized, or duplicate
  inputs refuse the whole scan with every problem listed. Coupling
  numbers from a partial graph look exact and are not.
- Deterministic output. Files, edges, components, and reports are
  sorted at every step. The same tree gives byte identical reports,
  which keeps diffs of the JSON report meaningful in review.
- Named health deductions. The score is a summary, and every point
  removed names its cause and cap, so a team can disagree with a
  weight instead of distrusting the whole number.

## Invariants

- Fan-in and fan-out sums equal the internal edge count.
- Depth strictly increases along every edge between different
  strongly connected components, and cycle members share a depth.
- Instability, abstractness, and distance stay within 0 and 1.
- Every reported cycle example path starts and ends at the same
  module.
- External dependencies never become graph nodes, and unresolved
  internal imports are reported, never silently dropped.

The property tests check these invariants over seeded random
graphs, and the eval gates pin exact values on the planted sample.
