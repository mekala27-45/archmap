use crate::model::{ImportFlavor, ImportRef, Language, SourceFile};
use std::collections::BTreeMap;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Resolution {
    /// Indexes into the sorted source file list.
    Internal(Vec<usize>),
    External { name: String, standard_library: bool },
    /// Looked internal (relative path, crate path, module declaration)
    /// but no scanned file matched.
    Unresolved,
    /// A name import that resolved to its base module already, or an
    /// empty specifier. Nothing to record.
    Ignored,
}

pub struct Resolver<'a> {
    files: &'a [SourceFile],
    by_path: BTreeMap<String, usize>,
    go_module: Option<String>,
}

const RUST_STD: &[&str] = &["std", "core", "alloc", "proc_macro", "test"];
const PYTHON_STD: &[&str] = &[
    "os", "sys", "re", "json", "math", "time", "datetime", "collections", "itertools",
    "functools", "pathlib", "typing", "dataclasses", "enum", "io", "abc", "asyncio",
    "logging", "unittest", "random", "string", "textwrap", "urllib", "http", "sqlite3",
    "csv", "hashlib", "hmac", "secrets", "threading", "multiprocessing", "subprocess",
    "argparse", "configparser", "contextlib", "copy", "glob", "shutil", "tempfile",
    "traceback", "warnings", "weakref", "uuid", "decimal", "fractions", "statistics",
    "heapq", "bisect", "array", "struct", "codecs", "locale", "platform", "signal",
    "socket", "ssl", "email", "html", "xml", "zipfile", "tarfile", "gzip", "base64",
    "binascii", "pprint", "inspect", "importlib", "pkgutil", "types", "operator",
];
const GO_STD_ROOTS: &[&str] = &[
    "fmt", "os", "io", "net", "http", "context", "errors", "strings", "bytes", "time",
    "sync", "sort", "math", "encoding", "log", "path", "filepath", "strconv", "bufio",
    "crypto", "database", "flag", "regexp", "reflect", "runtime", "testing", "unicode",
    "container", "hash", "html", "image", "index", "mime", "net", "os", "plugin",
    "slices", "maps", "cmp", "iter", "log", "slog", "unsafe", "embed", "expvar",
    "go", "internal", "vendor",
];
const NODE_BUILTINS: &[&str] = &[
    "fs", "path", "os", "http", "https", "url", "util", "events", "stream", "crypto",
    "child_process", "buffer", "querystring", "zlib", "net", "tls", "dns", "assert",
    "process", "timers", "readline", "worker_threads", "perf_hooks", "async_hooks",
    "cluster", "dgram", "domain", "inspector", "module", "punycode", "string_decoder",
    "tty", "v8", "vm",
];

impl<'a> Resolver<'a> {
    pub fn new(files: &'a [SourceFile], go_module: Option<String>) -> Resolver<'a> {
        let mut by_path = BTreeMap::new();
        for (idx, file) in files.iter().enumerate() {
            by_path.insert(file.path.clone(), idx);
        }
        Resolver {
            files,
            by_path,
            go_module,
        }
    }

    fn lookup(&self, candidates: &[String]) -> Option<usize> {
        for candidate in candidates {
            if let Some(idx) = self.by_path.get(candidate) {
                return Some(*idx);
            }
        }
        None
    }

    pub fn resolve(&self, from: usize, import: &ImportRef) -> Resolution {
        match import.flavor {
            ImportFlavor::RustUse => self.resolve_rust_use(from, &import.spec),
            ImportFlavor::RustMod => self.resolve_rust_mod(from, &import.spec),
            ImportFlavor::GoImport => self.resolve_go(&import.spec),
            ImportFlavor::PythonImport => {
                self.resolve_python(from, &import.spec, import.relative_level)
            }
            ImportFlavor::TypeScriptImport => self.resolve_typescript(from, &import.spec),
        }
    }

    fn rust_file_candidates(&self, base: &str) -> Vec<String> {
        // base is a slash path without extension, for example
        // src/domain/order. Try the file, then the module directory.
        let mut out = Vec::new();
        if base.is_empty() {
            out.push("src/lib.rs".to_string());
            out.push("src/main.rs".to_string());
            out.push("lib.rs".to_string());
            out.push("main.rs".to_string());
            return out;
        }
        out.push(format!("{base}.rs"));
        out.push(format!("{base}/mod.rs"));
        out
    }

    fn resolve_rust_segments(&self, roots: &[String], segments: &[&str]) -> Option<usize> {
        // Longest prefix first, so crate::domain::order::Order lands
        // on domain/order.rs and crate::domain::order lands there too.
        for take in (1..=segments.len()).rev() {
            for root in roots {
                let joined = segments[..take].join("/");
                let base = if root.is_empty() {
                    joined
                } else {
                    format!("{root}/{joined}")
                };
                if let Some(idx) = self.lookup(&self.rust_file_candidates(&base)) {
                    return Some(idx);
                }
            }
        }
        None
    }

    fn crate_roots(&self, from: usize) -> Vec<String> {
        // The crate root is the nearest ancestor directory named src,
        // plus the repository root and the file directory as fallbacks
        // for flat layouts.
        let dir = self.files[from].dir().to_string();
        let mut roots = Vec::new();
        let parts: Vec<&str> = if dir.is_empty() {
            Vec::new()
        } else {
            dir.split('/').collect()
        };
        for end in (1..=parts.len()).rev() {
            if parts[end - 1] == "src" {
                roots.push(parts[..end].join("/"));
                break;
            }
        }
        roots.push("src".to_string());
        roots.push(String::new());
        roots.sort();
        roots.dedup();
        // Prefer src roots over the bare root.
        roots.sort_by_key(|root| if root.ends_with("src") { 0 } else { 1 });
        roots
    }

    fn resolve_rust_use(&self, from: usize, spec: &str) -> Resolution {
        let segments: Vec<&str> = spec.split("::").filter(|s| !s.is_empty()).collect();
        if segments.is_empty() {
            return Resolution::Ignored;
        }
        let first = segments[0];
        if RUST_STD.contains(&first) {
            return Resolution::External {
                name: first.to_string(),
                standard_library: true,
            };
        }
        if first == "crate" {
            if segments.len() == 1 {
                return Resolution::Ignored;
            }
            let roots = self.crate_roots(from);
            return match self.resolve_rust_segments(&roots, &segments[1..]) {
                Some(idx) => Resolution::Internal(vec![idx]),
                None => Resolution::Unresolved,
            };
        }
        if first == "self" || first == "super" {
            let mut ups = 0usize;
            let mut rest_start = 0usize;
            for segment in &segments {
                if *segment == "super" {
                    ups += 1;
                    rest_start += 1;
                } else if *segment == "self" {
                    rest_start += 1;
                } else {
                    break;
                }
            }
            let dir = self.files[from].dir().to_string();
            let mut parts: Vec<String> = if dir.is_empty() {
                Vec::new()
            } else {
                dir.split('/').map(|part| part.to_string()).collect()
            };
            // A file module such as domain/order.rs owns the
            // domain/order directory for its children, and super from
            // inside it starts at domain. Files named mod, main, and
            // lib already sit in their module directory.
            let stem = self.files[from].stem().to_string();
            if !matches!(stem.as_str(), "mod" | "main" | "lib") {
                parts.push(stem);
            }
            for _ in 0..ups {
                parts.pop();
            }
            let root = parts.join("/");
            let rest = &segments[rest_start..];
            if rest.is_empty() {
                // `use super;` style with nothing after it.
                return Resolution::Ignored;
            }
            return match self.resolve_rust_segments(&[root], rest) {
                Some(idx) => Resolution::Internal(vec![idx]),
                None => Resolution::Unresolved,
            };
        }
        // Edition 2018 paths may name a sibling crate module directly.
        // Try the crate roots first, then treat the first segment as
        // an external crate name.
        let roots = self.crate_roots(from);
        if let Some(idx) = self.resolve_rust_segments(&roots, &segments) {
            return Resolution::Internal(vec![idx]);
        }
        Resolution::External {
            name: first.replace('_', "-"),
            standard_library: false,
        }
    }

    fn resolve_rust_mod(&self, from: usize, name: &str) -> Resolution {
        let file = &self.files[from];
        let dir = file.dir();
        let base_dir = if matches!(file.stem(), "mod" | "main" | "lib") {
            dir.to_string()
        } else if dir.is_empty() {
            file.stem().to_string()
        } else {
            format!("{dir}/{}", file.stem())
        };
        let base = if base_dir.is_empty() {
            name.to_string()
        } else {
            format!("{base_dir}/{name}")
        };
        match self.lookup(&self.rust_file_candidates(&base)) {
            Some(idx) => Resolution::Internal(vec![idx]),
            None => Resolution::Unresolved,
        }
    }

    fn resolve_go(&self, spec: &str) -> Resolution {
        if let Some(module) = &self.go_module {
            if spec == module || spec.starts_with(&format!("{module}/")) {
                let rest = spec[module.len()..].trim_start_matches('/');
                return match self.go_package_files(rest) {
                    Some(indexes) => Resolution::Internal(indexes),
                    None => Resolution::Unresolved,
                };
            }
        }
        // Without a matching module prefix, an import whose tail
        // matches a scanned directory is internal. This covers
        // GOPATH style and vendored layouts.
        let segments: Vec<&str> = spec.split('/').collect();
        for take in (1..segments.len()).rev() {
            let tail = segments[segments.len() - take..].join("/");
            if let Some(indexes) = self.go_package_files(&tail) {
                return Resolution::Internal(indexes);
            }
        }
        if let Some(indexes) = self.go_package_files(spec) {
            return Resolution::Internal(indexes);
        }
        let first = segments.first().copied().unwrap_or(spec);
        let standard = !first.contains('.')
            && (GO_STD_ROOTS.contains(&first) || segments.len() == 1);
        Resolution::External {
            name: spec.to_string(),
            standard_library: standard,
        }
    }

    fn go_package_files(&self, dir: &str) -> Option<Vec<usize>> {
        // A Go import names a package directory. The edge fans out to
        // every non-test file in that directory, which keeps file
        // level coupling honest about package coupling.
        let mut indexes: Vec<usize> = self
            .files
            .iter()
            .enumerate()
            .filter(|(_, file)| {
                file.language == Language::Go
                    && file.dir() == dir
                    && !file.file_name().ends_with("_test.go")
            })
            .map(|(idx, _)| idx)
            .collect();
        if indexes.is_empty() {
            // The package may sit under a src or repo prefix.
            indexes = self
                .files
                .iter()
                .enumerate()
                .filter(|(_, file)| {
                    file.language == Language::Go
                        && (file.dir().ends_with(&format!("/{dir}")) || dir.is_empty())
                        && !file.file_name().ends_with("_test.go")
                })
                .map(|(idx, _)| idx)
                .collect();
        }
        if indexes.is_empty() {
            None
        } else {
            Some(indexes)
        }
    }

    fn python_candidates(&self, base: &str) -> Vec<String> {
        if base.is_empty() {
            return vec!["__init__.py".to_string()];
        }
        vec![
            format!("{base}.py"),
            format!("{base}/__init__.py"),
            format!("src/{base}.py"),
            format!("src/{base}/__init__.py"),
        ]
    }

    fn resolve_python(&self, from: usize, spec: &str, level: usize) -> Resolution {
        if level > 0 {
            let dir = self.files[from].dir().to_string();
            let mut parts: Vec<String> = if dir.is_empty() {
                Vec::new()
            } else {
                dir.split('/').map(|part| part.to_string()).collect()
            };
            for _ in 1..level {
                parts.pop();
            }
            let root = parts.join("/");
            if spec.is_empty() {
                let candidate = if root.is_empty() {
                    "__init__.py".to_string()
                } else {
                    format!("{root}/__init__.py")
                };
                return match self.lookup(&[candidate]) {
                    Some(idx) => Resolution::Internal(vec![idx]),
                    None => Resolution::Ignored,
                };
            }
            let segments: Vec<&str> = spec.split('.').collect();
            for take in (1..=segments.len()).rev() {
                let joined = segments[..take].join("/");
                let base = if root.is_empty() {
                    joined
                } else {
                    format!("{root}/{joined}")
                };
                let candidates = vec![
                    format!("{base}.py"),
                    format!("{base}/__init__.py"),
                ];
                if let Some(idx) = self.lookup(&candidates) {
                    return Resolution::Internal(vec![idx]);
                }
            }
            return Resolution::Unresolved;
        }
        if spec.is_empty() {
            return Resolution::Ignored;
        }
        let segments: Vec<&str> = spec.split('.').collect();
        for take in (1..=segments.len()).rev() {
            let base = segments[..take].join("/");
            if let Some(idx) = self.lookup(&self.python_candidates(&base)) {
                return Resolution::Internal(vec![idx]);
            }
        }
        // A sibling module imported by bare name, common in scripts.
        let dir = self.files[from].dir().to_string();
        if !dir.is_empty() {
            let base = format!("{dir}/{}", segments.join("/"));
            let candidates = vec![format!("{base}.py"), format!("{base}/__init__.py")];
            if let Some(idx) = self.lookup(&candidates) {
                return Resolution::Internal(vec![idx]);
            }
        }
        let first = segments[0];
        Resolution::External {
            name: first.to_string(),
            standard_library: PYTHON_STD.contains(&first),
        }
    }

    fn resolve_typescript(&self, from: usize, spec: &str) -> Resolution {
        let relative = spec.starts_with("./") || spec.starts_with("../") || spec == "." || spec == "..";
        let aliased = spec.starts_with("@/");
        if relative || aliased {
            let base = if aliased {
                format!("src/{}", &spec[2..])
            } else {
                let dir = self.files[from].dir().to_string();
                normalize_join(&dir, spec)
            };
            let extensions = [".ts", ".tsx", ".js", ".jsx", ".mjs", ".cjs", ".json"];
            let mut candidates = vec![base.clone()];
            for ext in extensions {
                candidates.push(format!("{base}{ext}"));
            }
            for ext in extensions {
                candidates.push(format!("{base}/index{ext}"));
            }
            // A specifier may carry a .js suffix for a .ts source.
            if let Some(stripped) = base.strip_suffix(".js") {
                candidates.push(format!("{stripped}.ts"));
                candidates.push(format!("{stripped}.tsx"));
            }
            // Only source files are graph nodes, so a JSON import
            // resolves to nothing scanned and stays unresolved.
            let source_candidates: Vec<String> = candidates
                .into_iter()
                .filter(|c| Language::from_path(c) == Some(Language::TypeScript))
                .collect();
            return match self.lookup(&source_candidates) {
                Some(idx) => Resolution::Internal(vec![idx]),
                None => Resolution::Unresolved,
            };
        }
        let bare = spec.strip_prefix("node:").unwrap_or(spec);
        let first = bare.split('/').next().unwrap_or(bare);
        let package = if bare.starts_with('@') {
            let parts: Vec<&str> = bare.split('/').collect();
            if parts.len() >= 2 {
                format!("{}/{}", parts[0], parts[1])
            } else {
                bare.to_string()
            }
        } else {
            first.to_string()
        };
        Resolution::External {
            name: package,
            standard_library: NODE_BUILTINS.contains(&first),
        }
    }
}

/// Join a directory and a relative specifier, folding `.` and `..`
/// segments without touching the filesystem.
pub fn normalize_join(dir: &str, spec: &str) -> String {
    let mut parts: Vec<&str> = if dir.is_empty() {
        Vec::new()
    } else {
        dir.split('/').collect()
    };
    for segment in spec.split('/') {
        match segment {
            "" | "." => {}
            ".." => {
                parts.pop();
            }
            other => parts.push(other),
        }
    }
    parts.join("/")
}
