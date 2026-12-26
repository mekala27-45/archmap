use std::collections::BTreeMap;
use std::fmt;

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub enum Language {
    Rust,
    Go,
    Python,
    TypeScript,
}

impl Language {
    pub fn name(self) -> &'static str {
        match self {
            Language::Rust => "Rust",
            Language::Go => "Go",
            Language::Python => "Python",
            Language::TypeScript => "TypeScript",
        }
    }

    pub fn from_path(path: &str) -> Option<Language> {
        let lower = path.to_ascii_lowercase();
        if lower.ends_with(".rs") {
            Some(Language::Rust)
        } else if lower.ends_with(".go") {
            Some(Language::Go)
        } else if lower.ends_with(".py") {
            Some(Language::Python)
        } else if lower.ends_with(".ts")
            || lower.ends_with(".tsx")
            || lower.ends_with(".js")
            || lower.ends_with(".jsx")
            || lower.ends_with(".mjs")
            || lower.ends_with(".cjs")
        {
            Some(Language::TypeScript)
        } else {
            None
        }
    }
}

#[derive(Clone, Debug)]
pub struct SourceFile {
    pub path: String,
    pub language: Language,
    pub text: String,
    pub lines: usize,
    pub code_lines: usize,
}

impl SourceFile {
    pub fn new(path: &str, text: &str) -> Option<SourceFile> {
        let language = Language::from_path(path)?;
        let lines = if text.is_empty() {
            0
        } else {
            text.lines().count()
        };
        let code_lines = text
            .lines()
            .filter(|line| {
                let trimmed = line.trim();
                !trimmed.is_empty()
                    && !trimmed.starts_with("//")
                    && !trimmed.starts_with('#')
                    && !trimmed.starts_with('*')
                    && !trimmed.starts_with("/*")
            })
            .count();
        Some(SourceFile {
            path: path.to_string(),
            language,
            text: text.to_string(),
            lines,
            code_lines,
        })
    }

    pub fn dir(&self) -> &str {
        match self.path.rfind('/') {
            Some(idx) => &self.path[..idx],
            None => "",
        }
    }

    pub fn file_name(&self) -> &str {
        match self.path.rfind('/') {
            Some(idx) => &self.path[idx + 1..],
            None => &self.path,
        }
    }

    pub fn stem(&self) -> &str {
        let name = self.file_name();
        match name.rfind('.') {
            Some(idx) => &name[..idx],
            None => name,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ImportFlavor {
    RustUse,
    RustMod,
    GoImport,
    PythonImport,
    TypeScriptImport,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ImportRef {
    pub spec: String,
    pub flavor: ImportFlavor,
    /// Python relative import dot count. Zero for absolute imports and
    /// for every other language.
    pub relative_level: usize,
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub enum ArchLayer {
    Presentation,
    Application,
    Domain,
    Infrastructure,
    Unclassified,
}

impl ArchLayer {
    pub fn name(self) -> &'static str {
        match self {
            ArchLayer::Presentation => "presentation",
            ArchLayer::Application => "application",
            ArchLayer::Domain => "domain",
            ArchLayer::Infrastructure => "infrastructure",
            ArchLayer::Unclassified => "unclassified",
        }
    }

    /// Clean architecture dependency rule. A layer may depend on the
    /// layers listed here. Domain depends on no other named layer,
    /// application depends on domain, presentation depends on
    /// application and domain, and infrastructure depends on domain
    /// and application. Unclassified modules are never flagged,
    /// because a name based guess should not invent a violation.
    pub fn may_depend_on(self, other: ArchLayer) -> bool {
        if self == other || self == ArchLayer::Unclassified || other == ArchLayer::Unclassified {
            return true;
        }
        match self {
            ArchLayer::Presentation => {
                matches!(other, ArchLayer::Application | ArchLayer::Domain)
            }
            ArchLayer::Application => other == ArchLayer::Domain,
            ArchLayer::Domain => false,
            ArchLayer::Infrastructure => {
                matches!(other, ArchLayer::Domain | ArchLayer::Application)
            }
            ArchLayer::Unclassified => true,
        }
    }
}

#[derive(Clone, Debug)]
pub struct ModuleNode {
    pub path: String,
    pub language: Language,
    pub lines: usize,
    pub code_lines: usize,
    pub depth: usize,
    pub layer: ArchLayer,
    pub fan_in: usize,
    pub fan_out: usize,
    pub instability: f64,
    pub abstractness: f64,
    pub distance: f64,
    pub entrypoint: Option<String>,
    pub in_cycle: bool,
    pub hotspot_score: f64,
    pub hotspot_reasons: Vec<String>,
}

#[derive(Clone, Debug)]
pub struct Cycle {
    pub members: Vec<String>,
    pub example_path: Vec<String>,
}

#[derive(Clone, Debug)]
pub struct Violation {
    pub from: String,
    pub to: String,
    pub from_layer: ArchLayer,
    pub to_layer: ArchLayer,
}

#[derive(Clone, Debug)]
pub struct ExternalDep {
    pub name: String,
    pub language: Language,
    pub standard_library: bool,
    pub used_by: Vec<String>,
}

#[derive(Clone, Debug)]
pub struct UnresolvedImport {
    pub from: String,
    pub spec: String,
}

#[derive(Clone, Debug, Default)]
pub struct Analysis {
    pub root_label: String,
    pub modules: Vec<ModuleNode>,
    /// Internal dependency edges as module index pairs, sorted and
    /// deduplicated. Self edges live in `self_edges` instead.
    pub edges: Vec<(usize, usize)>,
    pub self_edges: Vec<usize>,
    pub cycles: Vec<Cycle>,
    pub violations: Vec<Violation>,
    pub external: Vec<ExternalDep>,
    pub unresolved: Vec<UnresolvedImport>,
    pub entrypoints: Vec<String>,
    pub orphans: Vec<String>,
    pub isolated: Vec<String>,
    pub hotspots: Vec<String>,
    pub language_counts: BTreeMap<String, usize>,
    pub layer_counts: BTreeMap<String, usize>,
    pub total_lines: usize,
    pub total_code_lines: usize,
    pub max_depth: usize,
    pub health_score: i64,
    pub health_notes: Vec<String>,
}

impl Analysis {
    pub fn module_index(&self, path: &str) -> Option<usize> {
        self.modules.iter().position(|m| m.path == path)
    }

    pub fn edge_paths(&self) -> Vec<(String, String)> {
        self.edges
            .iter()
            .map(|(a, b)| {
                (
                    self.modules[*a].path.clone(),
                    self.modules[*b].path.clone(),
                )
            })
            .collect()
    }
}

#[derive(Clone, Debug)]
pub struct Refusal {
    pub problems: Vec<String>,
}

impl fmt::Display for Refusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        writeln!(f, "refused input:")?;
        for problem in &self.problems {
            writeln!(f, "- {problem}")?;
        }
        Ok(())
    }
}

impl std::error::Error for Refusal {}

#[derive(Clone, Debug)]
pub struct ScanConfig {
    pub ignore: Vec<String>,
    pub max_files: usize,
    pub max_file_bytes: usize,
}

impl Default for ScanConfig {
    fn default() -> Self {
        ScanConfig {
            ignore: Vec::new(),
            max_files: 5000,
            max_file_bytes: 1_000_000,
        }
    }
}

impl ScanConfig {
    pub fn validate(&self) -> Result<(), Refusal> {
        let mut problems = Vec::new();
        if self.max_files == 0 {
            problems.push("max_files must be at least 1".to_string());
        }
        if self.max_file_bytes < 256 {
            problems.push("max_file_bytes must be at least 256".to_string());
        }
        for pattern in &self.ignore {
            if pattern.trim().is_empty() {
                problems.push("ignore patterns must not be empty".to_string());
            }
        }
        if problems.is_empty() {
            Ok(())
        } else {
            Err(Refusal { problems })
        }
    }
}
