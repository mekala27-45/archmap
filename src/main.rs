use archmap::eval;
use archmap::graph::analyze;
use archmap::json;
use archmap::model::{Refusal, ScanConfig};
use archmap::report;
use archmap::sample;
use archmap::scan::scan_dir;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

fn usage() -> &'static str {
    "archmap - codebase architecture mapper\n\n\
     usage:\n  \
     archmap demo [--format text|markdown|json|html|mermaid|dot|svg]\n  \
     archmap eval\n  \
     archmap scan <path> [--format text|markdown|json|html|mermaid|dot|svg]\n                     \
     [--out <dir>] [--ignore <text>] [--max-files <n>]\n                     \
     [--config <file.json>]\n\n\
     exit codes: 0 ok, 1 eval failure, 2 refused input or bad flags"
}

struct Options {
    format: String,
    out: Option<PathBuf>,
    config: ScanConfig,
}

fn parse_options(args: &[String]) -> Result<(Vec<String>, Options), String> {
    let mut positional = Vec::new();
    let mut options = Options {
        format: "text".to_string(),
        out: None,
        config: ScanConfig::default(),
    };
    let mut i = 0;
    while i < args.len() {
        let arg = &args[i];
        let mut value = |name: &str| -> Result<String, String> {
            i += 1;
            args.get(i)
                .cloned()
                .ok_or_else(|| format!("flag {name} needs a value"))
        };
        match arg.as_str() {
            "--format" => options.format = value("--format")?,
            "--out" => options.out = Some(PathBuf::from(value("--out")?)),
            "--ignore" => options.config.ignore.push(value("--ignore")?),
            "--max-files" => {
                let raw = value("--max-files")?;
                options.config.max_files = raw
                    .parse()
                    .map_err(|_| format!("--max-files needs a number, got {raw}"))?;
            }
            "--config" => {
                let path = value("--config")?;
                load_config(Path::new(&path), &mut options.config)?;
            }
            other if other.starts_with("--") => {
                return Err(format!("unknown flag {other}"));
            }
            other => positional.push(other.to_string()),
        }
        i += 1;
    }
    if !matches!(
        options.format.as_str(),
        "text" | "markdown" | "json" | "html" | "mermaid" | "dot" | "svg"
    ) {
        return Err(format!("unknown format {}", options.format));
    }
    Ok((positional, options))
}

fn load_config(path: &Path, config: &mut ScanConfig) -> Result<(), String> {
    let text = std::fs::read_to_string(path)
        .map_err(|err| format!("cannot read config {}: {err}", path.display()))?;
    let value = json::parse(&text).map_err(|err| format!("invalid config JSON: {err}"))?;
    if let Some(ignore) = value.get("ignore") {
        let items = ignore
            .as_array()
            .ok_or_else(|| "config ignore must be an array of strings".to_string())?;
        for item in items {
            let pattern = item
                .as_text()
                .ok_or_else(|| "config ignore must be an array of strings".to_string())?;
            config.ignore.push(pattern.to_string());
        }
    }
    if let Some(max_files) = value.get("maxFiles") {
        let number = max_files
            .as_number()
            .ok_or_else(|| "config maxFiles must be a number".to_string())?;
        if number < 0.0 || number.fract() != 0.0 {
            return Err("config maxFiles must be a whole number".to_string());
        }
        config.max_files = number as usize;
    }
    if let Some(max_bytes) = value.get("maxFileBytes") {
        let number = max_bytes
            .as_number()
            .ok_or_else(|| "config maxFileBytes must be a number".to_string())?;
        if number < 0.0 || number.fract() != 0.0 {
            return Err("config maxFileBytes must be a whole number".to_string());
        }
        config.max_file_bytes = number as usize;
    }
    config
        .validate()
        .map_err(|refusal: Refusal| refusal.to_string())
}

fn render(analysis: &archmap::model::Analysis, format: &str) -> String {
    match format {
        "markdown" => report::markdown_report(analysis),
        "json" => report::json_report(analysis),
        "html" => report::html_report(analysis),
        "mermaid" => report::mermaid_diagram(analysis),
        "dot" => report::dot_diagram(analysis),
        "svg" => report::svg_diagram(analysis),
        _ => report::text_report(analysis),
    }
}

fn write_out(dir: &Path, analysis: &archmap::model::Analysis) -> Result<(), String> {
    std::fs::create_dir_all(dir)
        .map_err(|err| format!("cannot create {}: {err}", dir.display()))?;
    let files: Vec<(&str, String)> = vec![
        ("report.txt", report::text_report(analysis)),
        ("report.md", report::markdown_report(analysis)),
        ("report.json", report::json_report(analysis)),
        ("report.html", report::html_report(analysis)),
        ("diagram.mmd", report::mermaid_diagram(analysis)),
        ("diagram.dot", report::dot_diagram(analysis)),
        ("diagram.svg", report::svg_diagram(analysis)),
    ];
    for (name, content) in files {
        std::fs::write(dir.join(name), content)
            .map_err(|err| format!("cannot write {name}: {err}"))?;
    }
    Ok(())
}

fn run() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let Some(command) = args.first() else {
        eprintln!("{}", usage());
        return ExitCode::from(2);
    };
    match command.as_str() {
        "demo" => {
            let (_, options) = match parse_options(&args[1..]) {
                Ok(parsed) => parsed,
                Err(err) => {
                    eprintln!("{err}\n\n{}", usage());
                    return ExitCode::from(2);
                }
            };
            let analysis = analyze(&sample::planted(), "planted shop");
            if let Some(out) = &options.out {
                if let Err(err) = write_out(out, &analysis) {
                    eprintln!("{err}");
                    return ExitCode::from(2);
                }
            }
            print!("{}", render(&analysis, &options.format));
            ExitCode::SUCCESS
        }
        "eval" => {
            let gates = eval::run_eval();
            let mut failed = 0;
            for gate in &gates {
                if gate.passed {
                    println!("pass {} - {}", gate.name, gate.detail);
                } else {
                    failed += 1;
                    println!("FAIL {} - {}", gate.name, gate.detail);
                }
            }
            println!("eval: {} of {} gates passed", gates.len() - failed, gates.len());
            if failed == 0 {
                ExitCode::SUCCESS
            } else {
                ExitCode::from(1)
            }
        }
        "scan" => {
            let (positional, options) = match parse_options(&args[1..]) {
                Ok(parsed) => parsed,
                Err(err) => {
                    eprintln!("{err}\n\n{}", usage());
                    return ExitCode::from(2);
                }
            };
            let Some(path) = positional.first() else {
                eprintln!("scan needs a path\n\n{}", usage());
                return ExitCode::from(2);
            };
            match scan_dir(Path::new(path), &options.config) {
                Ok(scan) => {
                    let label = Path::new(path)
                        .file_name()
                        .map(|name| name.to_string_lossy().into_owned())
                        .filter(|name| !name.is_empty())
                        .unwrap_or_else(|| path.clone());
                    let analysis = analyze(&scan, &label);
                    if let Some(out) = &options.out {
                        if let Err(err) = write_out(out, &analysis) {
                            eprintln!("{err}");
                            return ExitCode::from(2);
                        }
                        eprintln!("wrote reports to {}", out.display());
                    }
                    print!("{}", render(&analysis, &options.format));
                    ExitCode::SUCCESS
                }
                Err(refusal) => {
                    eprint!("{refusal}");
                    ExitCode::from(2)
                }
            }
        }
        "--help" | "-h" | "help" => {
            println!("{}", usage());
            ExitCode::SUCCESS
        }
        other => {
            eprintln!("unknown command {other}\n\n{}", usage());
            ExitCode::from(2)
        }
    }
}

fn main() -> ExitCode {
    run()
}
