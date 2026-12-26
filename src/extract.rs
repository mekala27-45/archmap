use crate::model::{ImportFlavor, ImportRef, Language, SourceFile};

/// Extract every import reference from one source file. Extraction is
/// lexical on purpose: no compiler, no package manager, and no network
/// are needed, and the same bytes always give the same references.
pub fn extract(file: &SourceFile) -> Vec<ImportRef> {
    match file.language {
        Language::Rust => extract_rust(&file.text),
        Language::Go => extract_go(&file.text),
        Language::Python => extract_python(&file.text),
        Language::TypeScript => extract_typescript(&file.text),
    }
}

/// Replace comments with spaces while keeping string literals intact,
/// so quoted import paths survive and comment text cannot invent
/// imports. Newlines are preserved to keep line structure.
fn strip_c_comments(text: &str, keep_strings: bool) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    let mut in_string: Option<u8> = None;
    let mut in_template = false;
    while i < bytes.len() {
        let byte = bytes[i];
        if let Some(quote) = in_string {
            out.push(if keep_strings || byte == b'\n' { byte } else { b' ' });
            if byte == b'\\' && i + 1 < bytes.len() {
                out.push(if keep_strings { bytes[i + 1] } else { b' ' });
                i += 2;
                continue;
            }
            if byte == quote {
                in_string = None;
            }
            i += 1;
            continue;
        }
        if in_template {
            out.push(if keep_strings || byte == b'\n' { byte } else { b' ' });
            if byte == b'\\' && i + 1 < bytes.len() {
                out.push(bytes[i + 1]);
                i += 2;
                continue;
            }
            if byte == b'`' {
                in_template = false;
            }
            i += 1;
            continue;
        }
        if byte == b'"' || byte == b'\'' {
            // A lone apostrophe in Rust is a lifetime, not a string.
            // Only treat single quotes as strings when a closing quote
            // sits on the same line with no space before it closes.
            if byte == b'\'' && !looks_like_quoted(bytes, i) {
                out.push(byte);
                i += 1;
                continue;
            }
            in_string = Some(byte);
            out.push(byte);
            i += 1;
            continue;
        }
        if byte == b'`' {
            in_template = true;
            out.push(byte);
            i += 1;
            continue;
        }
        if byte == b'/' && i + 1 < bytes.len() && bytes[i + 1] == b'/' {
            while i < bytes.len() && bytes[i] != b'\n' {
                out.push(b' ');
                i += 1;
            }
            continue;
        }
        if byte == b'/' && i + 1 < bytes.len() && bytes[i + 1] == b'*' {
            let mut depth = 1usize;
            out.push(b' ');
            out.push(b' ');
            i += 2;
            while i < bytes.len() && depth > 0 {
                if bytes[i] == b'/' && i + 1 < bytes.len() && bytes[i + 1] == b'*' {
                    depth += 1;
                    out.push(b' ');
                    out.push(b' ');
                    i += 2;
                } else if bytes[i] == b'*' && i + 1 < bytes.len() && bytes[i + 1] == b'/' {
                    depth -= 1;
                    out.push(b' ');
                    out.push(b' ');
                    i += 2;
                } else {
                    out.push(if bytes[i] == b'\n' { b'\n' } else { b' ' });
                    i += 1;
                }
            }
            continue;
        }
        out.push(byte);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn looks_like_quoted(bytes: &[u8], start: usize) -> bool {
    let mut i = start + 1;
    let mut saw_space = false;
    while i < bytes.len() && bytes[i] != b'\n' && i - start <= 200 {
        if bytes[i] == b' ' {
            saw_space = true;
        }
        if bytes[i] == b'\'' {
            return !saw_space || i - start > 2;
        }
        if bytes[i] == b'\\' {
            i += 1;
        }
        i += 1;
    }
    false
}

fn is_ident_start(byte: u8) -> bool {
    byte.is_ascii_alphabetic() || byte == b'_'
}

fn is_ident(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || byte == b'_'
}

/// Expand a Rust use path with brace groups into flat paths.
/// `crate::{domain::order, api::routes}` becomes two paths, and a
/// `self` leaf keeps the parent path.
pub fn expand_rust_use(path: &str) -> Vec<String> {
    let path = path.trim().trim_end_matches(';').trim();
    if let Some(open) = path.find('{') {
        if let Some(close) = path.rfind('}').filter(|close| *close > open) {
            let prefix = path[..open].trim_end_matches(':').trim();
            let inner = &path[open + 1..close];
            let mut out = Vec::new();
            for part in split_top_level(inner) {
                let part = part.trim();
                if part.is_empty() {
                    continue;
                }
                if part == "self" {
                    if !prefix.is_empty() {
                        out.push(prefix.to_string());
                    }
                    continue;
                }
                let joined = if prefix.is_empty() {
                    part.to_string()
                } else {
                    format!("{prefix}::{part}")
                };
                out.extend(expand_rust_use(&joined));
            }
            return out;
        }
    }
    // Strip alias and glob suffixes: `a::b as c` and `a::b::*`.
    let mut cleaned = path.to_string();
    if let Some(idx) = cleaned.find(" as ") {
        cleaned.truncate(idx);
    }
    let cleaned = cleaned.trim().trim_end_matches("::*").trim();
    if cleaned.is_empty() {
        Vec::new()
    } else {
        vec![cleaned.to_string()]
    }
}

fn split_top_level(text: &str) -> Vec<String> {
    let mut parts = Vec::new();
    let mut depth = 0i32;
    let mut start = 0;
    for (idx, ch) in text.char_indices() {
        match ch {
            '{' => depth += 1,
            '}' => depth -= 1,
            ',' if depth == 0 => {
                parts.push(text[start..idx].to_string());
                start = idx + 1;
            }
            _ => {}
        }
    }
    parts.push(text[start..].to_string());
    parts
}

fn extract_rust(text: &str) -> Vec<ImportRef> {
    let cleaned = strip_c_comments(text, false);
    let bytes = cleaned.as_bytes();
    let mut refs = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        if is_ident_start(bytes[i]) && (i == 0 || !is_ident(bytes[i - 1])) {
            let start = i;
            while i < bytes.len() && is_ident(bytes[i]) {
                i += 1;
            }
            let word = &cleaned[start..i];
            if word == "use" {
                // Capture up to the terminating semicolon.
                let stmt_start = i;
                let mut depth = 0i32;
                let mut j = i;
                while j < bytes.len() {
                    match bytes[j] {
                        b'{' => depth += 1,
                        b'}' => depth -= 1,
                        b';' if depth == 0 => break,
                        _ => {}
                    }
                    j += 1;
                }
                let stmt = &cleaned[stmt_start..j];
                for spec in expand_rust_use(stmt) {
                    refs.push(ImportRef {
                        spec,
                        flavor: ImportFlavor::RustUse,
                        relative_level: 0,
                    });
                }
                i = j;
                continue;
            }
            if word == "mod" {
                let mut j = i;
                while j < bytes.len() && bytes[j].is_ascii_whitespace() {
                    j += 1;
                }
                let name_start = j;
                while j < bytes.len() && is_ident(bytes[j]) {
                    j += 1;
                }
                if j > name_start {
                    let name = &cleaned[name_start..j];
                    let mut k = j;
                    while k < bytes.len() && bytes[k].is_ascii_whitespace() {
                        k += 1;
                    }
                    // Only `mod name;` declares a file module. An
                    // inline `mod name { ... }` stays in this file.
                    if k < bytes.len() && bytes[k] == b';' {
                        refs.push(ImportRef {
                            spec: name.to_string(),
                            flavor: ImportFlavor::RustMod,
                            relative_level: 0,
                        });
                    }
                }
                i = j;
                continue;
            }
            if word == "extern" {
                let rest = cleaned[i..].trim_start();
                if let Some(after) = rest.strip_prefix("crate") {
                    let name: String = after
                        .trim_start()
                        .chars()
                        .take_while(|c| c.is_ascii_alphanumeric() || *c == '_')
                        .collect();
                    if !name.is_empty() {
                        refs.push(ImportRef {
                            spec: name,
                            flavor: ImportFlavor::RustUse,
                            relative_level: 0,
                        });
                    }
                }
            }
            continue;
        }
        i += 1;
    }
    refs
}

fn quoted_strings(text: &str) -> Vec<String> {
    let bytes = text.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'"' || bytes[i] == b'`' {
            let quote = bytes[i];
            let start = i + 1;
            let mut j = start;
            while j < bytes.len() && bytes[j] != quote && bytes[j] != b'\n' {
                if bytes[j] == b'\\' {
                    j += 1;
                }
                j += 1;
            }
            if j < bytes.len() && bytes[j] == quote {
                out.push(text[start..j].to_string());
                i = j + 1;
                continue;
            }
        }
        i += 1;
    }
    out
}

fn extract_go(text: &str) -> Vec<ImportRef> {
    let cleaned = strip_c_comments(text, true);
    let mut refs = Vec::new();
    let mut in_block = false;
    for line in cleaned.lines() {
        let trimmed = line.trim();
        if in_block {
            if trimmed.starts_with(')') {
                in_block = false;
                continue;
            }
            for spec in quoted_strings(trimmed) {
                refs.push(ImportRef {
                    spec,
                    flavor: ImportFlavor::GoImport,
                    relative_level: 0,
                });
            }
            continue;
        }
        if let Some(rest) = trimmed.strip_prefix("import") {
            let rest = rest.trim();
            if rest.starts_with('(') {
                in_block = true;
                // Imports may share the opening line.
                for spec in quoted_strings(rest) {
                    refs.push(ImportRef {
                        spec,
                        flavor: ImportFlavor::GoImport,
                        relative_level: 0,
                    });
                }
                if rest.contains(')') {
                    in_block = false;
                }
            } else {
                for spec in quoted_strings(rest) {
                    refs.push(ImportRef {
                        spec,
                        flavor: ImportFlavor::GoImport,
                        relative_level: 0,
                    });
                }
            }
        }
    }
    refs
}

fn strip_python_comment(line: &str) -> &str {
    let bytes = line.as_bytes();
    let mut quote: Option<u8> = None;
    let mut i = 0;
    while i < bytes.len() {
        match quote {
            Some(q) => {
                if bytes[i] == b'\\' {
                    i += 1;
                } else if bytes[i] == q {
                    quote = None;
                }
            }
            None => {
                if bytes[i] == b'"' || bytes[i] == b'\'' {
                    quote = Some(bytes[i]);
                } else if bytes[i] == b'#' {
                    return &line[..i];
                }
            }
        }
        i += 1;
    }
    line
}

fn extract_python(text: &str) -> Vec<ImportRef> {
    // Join parenthesized import lists into one logical line first.
    let mut logical: Vec<String> = Vec::new();
    let mut pending = String::new();
    let mut depth = 0i32;
    for raw in text.lines() {
        let line = strip_python_comment(raw);
        if depth > 0 {
            pending.push(' ');
            pending.push_str(line.trim());
        } else {
            pending = line.trim().to_string();
        }
        depth += line.matches('(').count() as i32;
        depth -= line.matches(')').count() as i32;
        if depth <= 0 {
            depth = 0;
            logical.push(std::mem::take(&mut pending));
        }
    }
    if !pending.is_empty() {
        logical.push(pending);
    }

    let mut refs = Vec::new();
    for line in &logical {
        let trimmed = line.trim().trim_end_matches(';');
        if let Some(rest) = trimmed.strip_prefix("import ") {
            for part in rest.split(',') {
                let name = part
                    .trim()
                    .split_whitespace()
                    .next()
                    .unwrap_or("")
                    .trim_matches(|c| c == '(' || c == ')');
                if !name.is_empty() {
                    refs.push(ImportRef {
                        spec: name.to_string(),
                        flavor: ImportFlavor::PythonImport,
                        relative_level: 0,
                    });
                }
            }
        } else if let Some(rest) = trimmed.strip_prefix("from ") {
            if let Some((module, names)) = rest.split_once(" import ") {
                let module = module.trim();
                let level = module.chars().take_while(|c| *c == '.').count();
                let base = module[level..].to_string();
                // Record the base module plus each named submodule
                // candidate. Resolution prefers the longest match,
                // so `from pkg import sub` finds pkg/sub.py when it
                // exists and falls back to pkg otherwise. The base
                // entry keeps plain name imports honest.
                refs.push(ImportRef {
                    spec: base.clone(),
                    flavor: ImportFlavor::PythonImport,
                    relative_level: level,
                });
                let names = names.trim().trim_matches(|c| c == '(' || c == ')');
                for part in names.split(',') {
                    let name = part
                        .trim()
                        .split_whitespace()
                        .next()
                        .unwrap_or("")
                        .trim_matches(|c| c == '(' || c == ')');
                    if name.is_empty() || name == "*" {
                        continue;
                    }
                    let spec = if base.is_empty() {
                        name.to_string()
                    } else {
                        format!("{base}.{name}")
                    };
                    refs.push(ImportRef {
                        spec,
                        flavor: ImportFlavor::PythonImport,
                        relative_level: level,
                    });
                }
            }
        }
    }
    refs
}

fn extract_typescript(text: &str) -> Vec<ImportRef> {
    let cleaned = strip_c_comments(text, true);
    let bytes = cleaned.as_bytes();
    let mut refs = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        if is_ident_start(bytes[i]) && (i == 0 || !is_ident(bytes[i - 1])) {
            let start = i;
            while i < bytes.len() && is_ident(bytes[i]) {
                i += 1;
            }
            let word = &cleaned[start..i];
            if matches!(word, "from" | "import" | "require") {
                // The next quoted string on the same statement is the
                // specifier. Stop at a semicolon or newline pair so a
                // bare `import` keyword in prose cannot reach far.
                let mut j = i;
                let mut limit = 0;
                while j < bytes.len() && limit < 400 {
                    match bytes[j] {
                        b'\'' | b'"' | b'`' => {
                            let quote = bytes[j];
                            let spec_start = j + 1;
                            let mut k = spec_start;
                            while k < bytes.len() && bytes[k] != quote && bytes[k] != b'\n' {
                                if bytes[k] == b'\\' {
                                    k += 1;
                                }
                                k += 1;
                            }
                            if k < bytes.len() && bytes[k] == quote {
                                let spec = &cleaned[spec_start..k];
                                if !spec.is_empty() && !spec.contains("${") {
                                    refs.push(ImportRef {
                                        spec: spec.to_string(),
                                        flavor: ImportFlavor::TypeScriptImport,
                                        relative_level: 0,
                                    });
                                }
                                i = k + 1;
                            }
                            break;
                        }
                        b';' => break,
                        _ => {
                            j += 1;
                            limit += 1;
                        }
                    }
                }
                if i <= start {
                    i = start + word.len();
                }
                continue;
            }
            continue;
        }
        i += 1;
    }
    refs
}

/// Public surface share of a file: exported items over all items.
/// This is the abstractness input for coupling distance. It is a
/// lexical count, stated plainly in the report.
pub fn abstractness(file: &SourceFile) -> f64 {
    let text = &file.text;
    let (public, total) = match file.language {
        Language::Rust => {
            let total = count_word_starts(text, &["fn ", "struct ", "enum ", "trait ", "type "]);
            let public = count_word_starts(
                text,
                &[
                    "pub fn ",
                    "pub struct ",
                    "pub enum ",
                    "pub trait ",
                    "pub type ",
                    "pub(crate) fn ",
                    "pub(crate) struct ",
                ],
            );
            (public, total)
        }
        Language::Go => {
            let mut public = 0;
            let mut total = 0;
            for line in text.lines() {
                let trimmed = line.trim_start();
                for keyword in ["func ", "type ", "var ", "const "] {
                    if let Some(rest) = trimmed.strip_prefix(keyword) {
                        total += 1;
                        let rest = rest.trim_start_matches('(');
                        // Method receivers start with a name then a
                        // type; the exported check looks at the first
                        // capital after the receiver when present.
                        let first_alpha = rest.chars().find(|c| c.is_ascii_alphabetic());
                        if let Some(ch) = first_alpha {
                            if ch.is_ascii_uppercase() {
                                public += 1;
                            }
                        }
                    }
                }
            }
            (public, total)
        }
        Language::Python => {
            let mut public = 0;
            let mut total = 0;
            for line in text.lines() {
                let trimmed = line.trim_start();
                for keyword in ["def ", "class "] {
                    if let Some(rest) = trimmed.strip_prefix(keyword) {
                        total += 1;
                        if !rest.starts_with('_') {
                            public += 1;
                        }
                    }
                }
            }
            (public, total)
        }
        Language::TypeScript => {
            let total = count_word_starts(
                text,
                &["function ", "class ", "interface ", "type ", "const ", "enum "],
            );
            let public = text.matches("export ").count() + text.matches("export{").count();
            (public, total.max(public))
        }
    };
    if total == 0 {
        0.0
    } else {
        (public as f64 / total as f64).clamp(0.0, 1.0)
    }
}

fn count_word_starts(text: &str, needles: &[&str]) -> usize {
    let mut count = 0;
    for line in text.lines() {
        let trimmed = line.trim_start();
        // Strip visibility and export prefixes so a public item also
        // counts toward the total item count.
        let stripped = trimmed
            .strip_prefix("pub(crate) ")
            .or_else(|| trimmed.strip_prefix("pub "))
            .or_else(|| trimmed.strip_prefix("export default "))
            .or_else(|| trimmed.strip_prefix("export "))
            .unwrap_or(trimmed);
        for needle in needles {
            if stripped.starts_with(needle) || trimmed.starts_with(needle) {
                count += 1;
                break;
            }
        }
    }
    count
}

/// Entrypoint reason when the file looks like a program start.
pub fn entrypoint_reason(file: &SourceFile) -> Option<String> {
    let name = file.file_name();
    let text = &file.text;
    match file.language {
        Language::Rust => {
            if name == "main.rs" {
                return Some("Rust binary root".to_string());
            }
            if text.contains("fn main(") {
                return Some("defines fn main".to_string());
            }
        }
        Language::Go => {
            if text.contains("func main(") {
                return Some("defines func main".to_string());
            }
            if name == "main.go" {
                return Some("Go main file".to_string());
            }
        }
        Language::Python => {
            if name == "__main__.py" {
                return Some("Python package entry".to_string());
            }
            if text.contains("__name__") && text.contains("__main__") {
                return Some("runs under __main__ guard".to_string());
            }
            if matches!(name, "main.py" | "app.py" | "manage.py" | "server.py" | "cli.py") {
                return Some("conventional Python entry file".to_string());
            }
        }
        Language::TypeScript => {
            if matches!(
                name,
                "index.ts" | "index.tsx" | "index.js" | "main.ts" | "main.tsx" | "app.ts"
                    | "server.ts"
            ) {
                return Some("conventional TypeScript entry file".to_string());
            }
        }
    }
    None
}
