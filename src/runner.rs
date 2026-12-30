use crate::cli::ConvertArgs;
use crate::converters::convert_file_as;
use crate::error::MarkloomError;
use crate::formats::Format;
use crate::options::ConvertOptions;
use indicatif::{ProgressBar, ProgressStyle};
use rayon::prelude::*;
use serde::Serialize;
use std::collections::{HashMap, HashSet};
use std::fs;
use std::io::{IsTerminal, Write};
use std::path::{Path, PathBuf};
use std::time::Instant;
use walkdir::WalkDir;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum FileStatus {
    Converted,
    Merged,
    Skipped,
    DryRun,
    Failed,
}

#[derive(Debug, Clone, Serialize)]
pub struct FileReport {
    pub input: PathBuf,
    pub output: Option<PathBuf>,
    pub format: String,
    pub status: FileStatus,
    pub bytes_written: Option<usize>,
    pub elapsed_ms: u128,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub warnings: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct BatchSummary {
    pub total: usize,
    pub converted: usize,
    pub skipped: usize,
    pub dry_run: usize,
    pub failed: usize,
    pub elapsed_ms: u128,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub merged_output: Option<PathBuf>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hint: Option<String>,
    pub files: Vec<FileReport>,
}

#[derive(Debug, Clone)]
struct Job {
    input: PathBuf,
    base_dir: Option<PathBuf>,
    format: Format,
    output: Option<PathBuf>,
}

pub fn run_convert(args: &ConvertArgs) -> Result<BatchSummary, MarkloomError> {
    let start = Instant::now();
    if args.inputs.is_empty() {
        return Err(MarkloomError::conversion(
            ".",
            "no input files or directories provided (try `markloom --help`)",
        ));
    }

    let to_stdout = args.stdout
        || args
            .output
            .as_ref()
            .is_some_and(|p| p.as_os_str() == "-");

    let ext_filter: Option<HashSet<String>> = args.ext.as_ref().map(|s| {
        s.split(',')
            .map(|e| e.trim().trim_start_matches('.').to_ascii_lowercase())
            .filter(|e| !e.is_empty())
            .collect()
    });

    let exclude_patterns: Vec<String> = args
        .exclude
        .as_ref()
        .map(|s| {
            s.split(',')
                .map(|p| p.trim().to_ascii_lowercase())
                .filter(|p| !p.is_empty())
                .collect()
        })
        .unwrap_or_default();

    let (mut jobs, skipped_subdirs) =
        discover_jobs(&args.inputs, args.recursive, &ext_filter, &exclude_patterns)?;

    let hint = if skipped_subdirs > 0 && !args.recursive {
        Some(format!(
            "Skipped {skipped_subdirs} subdirectory(ies); pass `-r` / `--recursive` to convert nested folders."
        ))
    } else {
        None
    };

    if jobs.is_empty() {
        return Ok(BatchSummary {
            total: 0,
            converted: 0,
            skipped: 0,
            dry_run: 0,
            failed: 0,
            elapsed_ms: start.elapsed().as_millis(),
            merged_output: None,
            hint,
            files: Vec::new(),
        });
    }

    if to_stdout && jobs.len() > 1 {
        return Err(MarkloomError::conversion(
            "-",
            "--stdout / `-o -` can only be used with a single input file (use `--merge <file>` for multiple files)",
        ));
    }

    let opts = ConvertOptions {
        frontmatter: args.frontmatter,
        page_markers: args.page_markers,
        include_notes: !args.no_notes,
        include_footnotes: !args.no_footnotes,
        omit_running_heads: args.omit_running_heads,
        password: args.password.clone(),
        allow_external_tools: !args.no_external_tools,
    };

    // Single-file stdout mode
    if to_stdout {
        let job = &jobs[0];
        let t0 = Instant::now();
        let output = convert_file_as(&job.input, job.format, &opts)?;
        let mut stdout = std::io::stdout().lock();
        stdout
            .write_all(output.markdown.as_bytes())
            .map_err(|e| MarkloomError::io("-", e))?;
        if !output.markdown.ends_with('\n') {
            stdout.write_all(b"\n").map_err(|e| MarkloomError::io("-", e))?;
        }
        return Ok(BatchSummary {
            total: 1,
            converted: 1,
            skipped: 0,
            dry_run: 0,
            failed: 0,
            elapsed_ms: start.elapsed().as_millis(),
            merged_output: None,
            hint: None,
            files: vec![FileReport {
                input: job.input.clone(),
                output: None,
                format: job.format.as_str().to_string(),
                status: FileStatus::Converted,
                bytes_written: Some(output.markdown.len()),
                elapsed_ms: t0.elapsed().as_millis(),
                warnings: output.warnings,
                error: None,
            }],
        });
    }

    let merging = args.merge.is_some();

    // Assign output destinations when not merging
    if !merging {
        let single_explicit_file = jobs.len() == 1
            && args.inputs.len() == 1
            && args.inputs[0].is_file()
            && args.output.as_ref().is_some_and(|o| !o.is_dir() && o.extension().is_some());

        if single_explicit_file {
            jobs[0].output = args.output.clone();
        } else {
            assign_output_paths(&mut jobs, args.output.as_deref(), args.flat);
        }
    }

    // Configure thread pool if --jobs is specified
    let pool = if let Some(n) = args.jobs
        && n > 0
    {
        Some(
            rayon::ThreadPoolBuilder::new()
                .num_threads(n)
                .build()
                .map_err(|e| MarkloomError::conversion(".", format!("thread pool error: {e}")))?,
        )
    } else {
        None
    };

    let show_progress =
        !args.no_progress && !args.quiet && !args.json && jobs.len() > 1 && std::io::stderr().is_terminal();

    let pb = if show_progress {
        let bar = ProgressBar::new(jobs.len() as u64);
        bar.set_style(
            ProgressStyle::with_template(
                "{spinner:.cyan} [{elapsed_precise}] [{bar:30.green/dim}] {pos}/{len} {msg}",
            )
            .unwrap_or_else(|_| ProgressStyle::default_bar())
            .progress_chars("=> "),
        );
        Some(bar)
    } else {
        None
    };

    let run_fn = || -> Vec<(FileReport, Option<(String, String)>)> {
        jobs.par_iter()
            .map(|job| {
                let t0 = Instant::now();
                if let Some(ref bar) = pb
                    && let Some(name) = job.input.file_name()
                {
                    bar.set_message(name.to_string_lossy().into_owned());
                }

                // Handle in-place markdown pass-through skip
                if !merging
                    && job.format.is_markdown()
                    && job.output.as_ref().is_some_and(|out| out == &job.input)
                    && !args.overwrite
                {
                    if let Some(ref bar) = pb {
                        bar.inc(1);
                    }
                    return (
                        FileReport {
                            input: job.input.clone(),
                            output: job.output.clone(),
                            format: job.format.as_str().to_string(),
                            status: FileStatus::Skipped,
                            bytes_written: None,
                            elapsed_ms: t0.elapsed().as_millis(),
                            warnings: vec!["source is already Markdown in-place".to_string()],
                            error: None,
                        },
                        None,
                    );
                }

                // Handle existing destination check
                if !merging
                    && let Some(ref out_path) = job.output
                    && out_path.exists()
                    && !args.overwrite
                {
                    if let Some(ref bar) = pb {
                        bar.inc(1);
                    }
                    let msg = if args.skip_existing {
                        "output already exists (--skip-existing)".to_string()
                    } else {
                        "output already exists (use --overwrite to replace)".to_string()
                    };
                    return (
                        FileReport {
                            input: job.input.clone(),
                            output: Some(out_path.clone()),
                            format: job.format.as_str().to_string(),
                            status: FileStatus::Skipped,
                            bytes_written: None,
                            elapsed_ms: t0.elapsed().as_millis(),
                            warnings: vec![msg],
                            error: None,
                        },
                        None,
                    );
                }

                if args.dry_run {
                    if let Some(ref bar) = pb {
                        bar.inc(1);
                    }
                    return (
                        FileReport {
                            input: job.input.clone(),
                            output: if merging {
                                args.merge.clone()
                            } else {
                                job.output.clone()
                            },
                            format: job.format.as_str().to_string(),
                            status: FileStatus::DryRun,
                            bytes_written: None,
                            elapsed_ms: t0.elapsed().as_millis(),
                            warnings: Vec::new(),
                            error: None,
                        },
                        None,
                    );
                }

                let res = convert_file_as(&job.input, job.format, &opts);
                let result = match res {
                    Ok(converted) => {
                        if merging {
                            let label = display_label(&job.input, job.base_dir.as_deref());
                            (
                                FileReport {
                                    input: job.input.clone(),
                                    output: args.merge.clone(),
                                    format: job.format.as_str().to_string(),
                                    status: FileStatus::Merged,
                                    bytes_written: Some(converted.markdown.len()),
                                    elapsed_ms: t0.elapsed().as_millis(),
                                    warnings: converted.warnings,
                                    error: None,
                                },
                                Some((label, converted.markdown)),
                            )
                        } else {
                            let out_path = job.output.clone().unwrap();
                            if let Some(parent) = out_path.parent()
                                && !parent.as_os_str().is_empty()
                                && let Err(e) = fs::create_dir_all(parent)
                            {
                                (
                                    FileReport {
                                        input: job.input.clone(),
                                        output: Some(out_path),
                                        format: job.format.as_str().to_string(),
                                        status: FileStatus::Failed,
                                        bytes_written: None,
                                        elapsed_ms: t0.elapsed().as_millis(),
                                        warnings: converted.warnings,
                                        error: Some(format!("cannot create output dir: {e}")),
                                    },
                                    None,
                                )
                            } else {
                                match fs::write(&out_path, &converted.markdown) {
                                    Ok(()) => (
                                        FileReport {
                                            input: job.input.clone(),
                                            output: Some(out_path),
                                            format: job.format.as_str().to_string(),
                                            status: FileStatus::Converted,
                                            bytes_written: Some(converted.markdown.len()),
                                            elapsed_ms: t0.elapsed().as_millis(),
                                            warnings: converted.warnings,
                                            error: None,
                                        },
                                        None,
                                    ),
                                    Err(e) => (
                                        FileReport {
                                            input: job.input.clone(),
                                            output: Some(out_path),
                                            format: job.format.as_str().to_string(),
                                            status: FileStatus::Failed,
                                            bytes_written: None,
                                            elapsed_ms: t0.elapsed().as_millis(),
                                            warnings: converted.warnings,
                                            error: Some(format!("failed to write output: {e}")),
                                        },
                                        None,
                                    ),
                                }
                            }
                        }
                    }
                    Err(e) => (
                        FileReport {
                            input: job.input.clone(),
                            output: job.output.clone(),
                            format: job.format.as_str().to_string(),
                            status: FileStatus::Failed,
                            bytes_written: None,
                            elapsed_ms: t0.elapsed().as_millis(),
                            warnings: Vec::new(),
                            error: Some(e.to_string()),
                        },
                        None,
                    ),
                };

                if let Some(ref bar) = pb {
                    bar.inc(1);
                }
                result
            })
            .collect()
    };

    let results = match pool {
        Some(p) => p.install(run_fn),
        None => run_fn(),
    };

    if let Some(bar) = pb {
        bar.finish_and_clear();
    }

    let mut files = Vec::with_capacity(results.len());
    let mut merged_parts = Vec::new();
    for (report, part) in results {
        files.push(report);
        if let Some(p) = part {
            merged_parts.push(p);
        }
    }

    // Write merged document if requested
    let mut merged_output = None;
    if let Some(ref merge_path) = args.merge
        && !args.dry_run
        && !merged_parts.is_empty()
    {
        if merge_path.exists() && !args.overwrite {
            return Err(MarkloomError::conversion(
                merge_path,
                "merge output file already exists (use --overwrite to replace)",
            ));
        }
        if let Some(parent) = merge_path.parent()
            && !parent.as_os_str().is_empty()
        {
            fs::create_dir_all(parent).map_err(|e| MarkloomError::io(parent, e))?;
        }

        let mut combined = String::new();
        combined.push_str("# Merged Documents\n\n");
        combined.push_str("## Table of Contents\n\n");
        for (label, _) in &merged_parts {
            let anchor = slugify(label);
            combined.push_str(&format!("- [{label}](#{anchor})\n"));
        }
        combined.push_str("\n---\n");

        for (label, md) in &merged_parts {
            combined.push_str(&format!("\n## {label}\n\n"));
            combined.push_str(md.trim());
            combined.push_str("\n\n---\n");
        }

        fs::write(merge_path, &combined).map_err(|e| MarkloomError::io(merge_path, e))?;
        merged_output = Some(merge_path.clone());
    }

    let converted = files
        .iter()
        .filter(|f| matches!(f.status, FileStatus::Converted | FileStatus::Merged))
        .count();
    let skipped = files
        .iter()
        .filter(|f| matches!(f.status, FileStatus::Skipped))
        .count();
    let dry_run = files
        .iter()
        .filter(|f| matches!(f.status, FileStatus::DryRun))
        .count();
    let failed = files
        .iter()
        .filter(|f| matches!(f.status, FileStatus::Failed))
        .count();

    Ok(BatchSummary {
        total: files.len(),
        converted,
        skipped,
        dry_run,
        failed,
        elapsed_ms: start.elapsed().as_millis(),
        merged_output,
        hint,
        files,
    })
}

fn discover_jobs(
    inputs: &[PathBuf],
    recursive: bool,
    ext_filter: &Option<HashSet<String>>,
    exclude_patterns: &[String],
) -> Result<(Vec<Job>, usize), MarkloomError> {
    let mut jobs = Vec::new();
    let mut seen = HashSet::new();
    let mut skipped_subdirs = 0usize;

    for input in inputs {
        if !input.exists() {
            return Err(MarkloomError::NotFound(input.clone()));
        }
        if input.is_file() {
            if is_excluded(input, exclude_patterns) {
                continue;
            }
            let Some(fmt) = Format::detect(input) else {
                return Err(MarkloomError::UnsupportedFormat {
                    path: input.clone(),
                });
            };
            if !matches_ext(input, fmt, ext_filter) {
                continue;
            }
            let canon = fs::canonicalize(input).unwrap_or_else(|_| input.clone());
            if seen.insert(canon) {
                jobs.push(Job {
                    input: input.clone(),
                    base_dir: input.parent().map(Path::to_path_buf),
                    format: fmt,
                    output: None,
                });
            }
        } else if input.is_dir() {
            if recursive {
                let mut entries: Vec<PathBuf> = WalkDir::new(input)
                    .follow_links(false)
                    .into_iter()
                    .filter_map(|e| e.ok())
                    .filter(|e| e.file_type().is_file())
                    .map(|e| e.into_path())
                    .collect();
                entries.sort();

                for path in entries {
                    if is_hidden(&path, input) || is_excluded(&path, exclude_patterns) {
                        continue;
                    }
                    let Some(fmt) = Format::detect(&path) else {
                        continue;
                    };
                    if !matches_ext(&path, fmt, ext_filter) {
                        continue;
                    }
                    let canon = fs::canonicalize(&path).unwrap_or_else(|_| path.clone());
                    if seen.insert(canon) {
                        jobs.push(Job {
                            input: path,
                            base_dir: Some(input.clone()),
                            format: fmt,
                            output: None,
                        });
                    }
                }
            } else {
                let mut entries = Vec::new();
                for entry in fs::read_dir(input).map_err(|e| MarkloomError::io(input, e))? {
                    let entry = entry.map_err(|e| MarkloomError::io(input, e))?;
                    let path = entry.path();
                    if path.is_dir() {
                        if !is_hidden(&path, input) {
                            skipped_subdirs += 1;
                        }
                        continue;
                    }
                    if path.is_file() {
                        entries.push(path);
                    }
                }
                entries.sort();

                for path in entries {
                    if is_hidden(&path, input) || is_excluded(&path, exclude_patterns) {
                        continue;
                    }
                    let Some(fmt) = Format::detect(&path) else {
                        continue;
                    };
                    if !matches_ext(&path, fmt, ext_filter) {
                        continue;
                    }
                    let canon = fs::canonicalize(&path).unwrap_or_else(|_| path.clone());
                    if seen.insert(canon) {
                        jobs.push(Job {
                            input: path,
                            base_dir: Some(input.clone()),
                            format: fmt,
                            output: None,
                        });
                    }
                }
            }
        }
    }

    Ok((jobs, skipped_subdirs))
}

fn is_hidden(path: &Path, base: &Path) -> bool {
    let rel = path.strip_prefix(base).unwrap_or(path);
    rel.components().any(|c| {
        c.as_os_str()
            .to_str()
            .is_some_and(|s| s.starts_with('.') && s != "." && s != "..")
    })
}

fn is_excluded(path: &Path, patterns: &[String]) -> bool {
    if patterns.is_empty() {
        return false;
    }
    let lower = path.to_string_lossy().to_ascii_lowercase();
    patterns.iter().any(|p| lower.contains(p))
}

fn matches_ext(path: &Path, fmt: Format, filter: &Option<HashSet<String>>) -> bool {
    let Some(set) = filter else {
        return true;
    };
    if let Some(ext) = path.extension().and_then(|e| e.to_str())
        && set.contains(&ext.to_ascii_lowercase())
    {
        return true;
    }
    set.contains(fmt.as_str())
}

fn assign_output_paths(jobs: &mut [Job], out_dir: Option<&Path>, flat: bool) {
    let raw_paths: Vec<PathBuf> = jobs
        .iter()
        .map(|job| {
            let file_stem = job
                .input
                .file_stem()
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or_else(|| "output".to_string());
            let md_name = format!("{file_stem}.md");

            match out_dir {
                Some(dir) if flat => dir.join(md_name),
                Some(dir) => {
                    let rel_parent = job
                        .base_dir
                        .as_deref()
                        .and_then(|b| job.input.strip_prefix(b).ok())
                        .and_then(Path::parent)
                        .unwrap_or_else(|| Path::new(""));
                    dir.join(rel_parent).join(md_name)
                }
                None => job.input.with_extension("md"),
            }
        })
        .collect();

    // Detect collisions (e.g. report.pdf + report.docx -> report.pdf.md + report.docx.md)
    let mut counts: HashMap<PathBuf, usize> = HashMap::new();
    for p in &raw_paths {
        *counts.entry(p.clone()).or_insert(0) += 1;
    }

    let mut used: HashSet<PathBuf> = HashSet::new();
    for (idx, job) in jobs.iter_mut().enumerate() {
        let candidate = if counts.get(&raw_paths[idx]).copied().unwrap_or(0) > 1 {
            let fname = job
                .input
                .file_name()
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or_else(|| "output".to_string());
            raw_paths[idx].with_file_name(format!("{fname}.md"))
        } else {
            raw_paths[idx].clone()
        };

        let mut final_path = candidate.clone();
        let mut suffix = 2usize;
        while !used.insert(final_path.clone()) {
            let stem = candidate
                .file_stem()
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or_else(|| "output".to_string());
            final_path = candidate.with_file_name(format!("{stem}_{suffix}.md"));
            suffix += 1;
        }
        job.output = Some(final_path);
    }
}

fn display_label(input: &Path, base: Option<&Path>) -> String {
    base.and_then(|b| input.strip_prefix(b).ok())
        .unwrap_or(input)
        .to_string_lossy()
        .replace('\\', "/")
}

fn slugify(s: &str) -> String {
    let mut out = String::new();
    let mut prev_dash = false;
    for ch in s.chars() {
        if ch.is_ascii_alphanumeric() {
            out.push(ch.to_ascii_lowercase());
            prev_dash = false;
        } else if (ch == '-' || ch == '_' || ch == ' ' || ch == '/' || ch == '.') && !prev_dash {
            out.push('-');
            prev_dash = true;
        }
    }
    out.trim_matches('-').to_string()
}
