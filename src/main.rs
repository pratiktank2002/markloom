use clap::Parser;
use markloom::cli::{Cli, Commands};
use markloom::converters::legacy::{find_libreoffice, find_tool};
use markloom::formats::SUPPORTED_FORMATS;
use markloom::runner::{run_convert, FileStatus};
use serde::Serialize;
use std::process::ExitCode;

#[derive(Serialize)]
struct ToolCheck {
    name: &'static str,
    available: bool,
    binary: Option<String>,
    purpose: &'static str,
}

fn main() -> ExitCode {
    let cli = Cli::parse();

    match cli.command {
        Some(Commands::Formats { json }) => print_formats(json),
        Some(Commands::Check { json }) => print_tool_checks(json),
        None => match run_convert(&cli.convert) {
            Ok(summary) => {
                let to_stdout = cli.convert.stdout
                    || cli
                        .convert
                        .output
                        .as_ref()
                        .is_some_and(|p| p.as_os_str() == "-");

                if cli.convert.json && !to_stdout {
                    match serde_json::to_string_pretty(&summary) {
                        Ok(s) => println!("{s}"),
                        Err(e) => {
                            eprintln!("error: failed to serialize JSON report: {e}");
                            return ExitCode::FAILURE;
                        }
                    }
                } else if !cli.convert.quiet && !to_stdout {
                    for f in &summary.files {
                        match f.status {
                            FileStatus::Failed => {
                                eprintln!(
                                    "[FAIL] {} — {}",
                                    f.input.display(),
                                    f.error.as_deref().unwrap_or("unknown error")
                                );
                            }
                            FileStatus::DryRun => {
                                println!(
                                    "[DRY]  {} -> {}",
                                    f.input.display(),
                                    f.output
                                        .as_deref()
                                        .map(|p| p.display().to_string())
                                        .unwrap_or_default()
                                );
                            }
                            FileStatus::Converted if cli.convert.verbose => {
                                println!(
                                    "[OK]   {} -> {} ({}ms)",
                                    f.input.display(),
                                    f.output
                                        .as_deref()
                                        .map(|p| p.display().to_string())
                                        .unwrap_or_default(),
                                    f.elapsed_ms
                                );
                            }
                            FileStatus::Merged if cli.convert.verbose => {
                                println!("[MERGE] {} ({}ms)", f.input.display(), f.elapsed_ms);
                            }
                            FileStatus::Skipped if cli.convert.verbose => {
                                println!(
                                    "[SKIP] {} ({})",
                                    f.input.display(),
                                    f.warnings.join("; ")
                                );
                            }
                            _ => {}
                        }
                        if cli.convert.verbose {
                            for w in &f.warnings {
                                if !matches!(f.status, FileStatus::Skipped) {
                                    eprintln!("  warn: {w}");
                                }
                            }
                        }
                    }

                    if let Some(ref merged) = summary.merged_output {
                        println!("Merged output: {}", merged.display());
                    }

                    if summary.total == 0 {
                        println!("No supported files found to convert.");
                    } else if !cli.convert.dry_run {
                        println!(
                            "Done in {}ms: {} converted, {} skipped, {} failed (total {}).",
                            summary.elapsed_ms,
                            summary.converted,
                            summary.skipped,
                            summary.failed,
                            summary.total
                        );
                    } else {
                        println!(
                            "Dry run: {} file(s) would be converted, {} skipped.",
                            summary.dry_run, summary.skipped
                        );
                    }

                    if let Some(ref hint) = summary.hint {
                        eprintln!("hint: {hint}");
                    }
                }

                if summary.failed > 0 && !cli.convert.ignore_errors {
                    ExitCode::FAILURE
                } else {
                    ExitCode::SUCCESS
                }
            }
            Err(e) => {
                eprintln!("error: {e}");
                ExitCode::FAILURE
            }
        },
    }
}

fn print_formats(as_json: bool) -> ExitCode {
    if as_json {
        match serde_json::to_string_pretty(SUPPORTED_FORMATS) {
            Ok(s) => {
                println!("{s}");
                ExitCode::SUCCESS
            }
            Err(e) => {
                eprintln!("error: {e}");
                ExitCode::FAILURE
            }
        }
    } else {
        println!(
            "{:<13} {:<24} {:<10} Notes",
            "Category", "Extensions", "Engine"
        );
        println!("{}", "-".repeat(92));
        for info in SUPPORTED_FORMATS {
            let exts = info
                .extensions
                .iter()
                .map(|e| format!(".{e}"))
                .collect::<Vec<_>>()
                .join(", ");
            let engine = if info.pure_rust { "pure Rust" } else { "external" };
            println!("{:<13} {:<24} {:<10} {}", info.category, exts, engine, info.notes);
        }
        ExitCode::SUCCESS
    }
}

fn print_tool_checks(as_json: bool) -> ExitCode {
    let lo = find_libreoffice();
    let checks = vec![
        ToolCheck {
            name: "LibreOffice",
            available: lo.is_some(),
            binary: lo,
            purpose: "Fallback for legacy .doc, .dot, .ppt, .wps, .wpd, .sxw, .sxc, .sxi",
        },
        ToolCheck {
            name: "pdftotext",
            available: find_tool("pdftotext"),
            binary: find_tool("pdftotext").then(|| "pdftotext".to_string()),
            purpose: "Optional fallback if pure-Rust unpdf fails on a malformed PDF",
        },
        ToolCheck {
            name: "antiword",
            available: find_tool("antiword"),
            binary: find_tool("antiword").then(|| "antiword".to_string()),
            purpose: "Optional fallback for legacy .doc files when LibreOffice is absent",
        },
        ToolCheck {
            name: "catdoc",
            available: find_tool("catdoc"),
            binary: find_tool("catdoc").then(|| "catdoc".to_string()),
            purpose: "Optional fallback for legacy .doc files when LibreOffice is absent",
        },
    ];

    if as_json {
        match serde_json::to_string_pretty(&checks) {
            Ok(s) => {
                println!("{s}");
                ExitCode::SUCCESS
            }
            Err(e) => {
                eprintln!("error: {e}");
                ExitCode::FAILURE
            }
        }
    } else {
        for c in checks {
            let status = if c.available { "FOUND  " } else { "MISSING" };
            println!("[{status}] {:<12} — {}", c.name, c.purpose);
        }
        ExitCode::SUCCESS
    }
}
