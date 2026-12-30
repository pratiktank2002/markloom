use crate::converters::ConvertOutput;
use crate::error::MarkloomError;
use crate::formats::Format;
use crate::markdown::{finalize_markdown, render_table, wrap_inline, DocumentMetadata};
use crate::options::ConvertOptions;
use encoding_rs::WINDOWS_1252;
use std::fs;
use std::path::Path;

#[derive(Debug, Clone)]
struct RtfState {
    bold: bool,
    italic: bool,
    strike: bool,
    uc: usize,
    skip_dest: bool,
    in_info_field: Option<InfoField>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum InfoField {
    Title,
    Author,
    Subject,
    Keywords,
}

impl Default for RtfState {
    fn default() -> Self {
        Self {
            bold: false,
            italic: false,
            strike: false,
            uc: 1,
            skip_dest: false,
            in_info_field: None,
        }
    }
}

pub fn convert(path: &Path, opts: &ConvertOptions) -> Result<ConvertOutput, MarkloomError> {
    let bytes = fs::read(path).map_err(|e| MarkloomError::io(path, e))?;
    let (body, mut meta) = parse_rtf(&bytes);
    meta = meta.with_source(path, Format::Rtf.as_str());
    Ok(ConvertOutput {
        markdown: finalize_markdown(body, &meta, opts),
        format: Format::Rtf,
        metadata: meta,
        warnings: Vec::new(),
    })
}

fn parse_rtf(bytes: &[u8]) -> (String, DocumentMetadata) {
    let mut stack: Vec<RtfState> = Vec::new();
    let mut state = RtfState::default();
    let mut meta = DocumentMetadata::default();

    let mut out = String::new();
    let mut run_buf = String::new();
    let mut run_bold = false;
    let mut run_italic = false;
    let mut run_strike = false;

    let mut table_rows: Vec<Vec<String>> = Vec::new();
    let mut cur_row: Vec<String> = Vec::new();
    let mut cur_cell = String::new();
    let mut in_table_row = false;

    let mut info_buf = String::new();
    let mut i = 0usize;
    let mut skip_chars = 0usize;
    let mut ignorable_next = false;

    let flush_run = |buf: &mut String,
                     bold: bool,
                     italic: bool,
                     strike: bool,
                     target: &mut String| {
        if buf.is_empty() {
            return;
        }
        let mut s = std::mem::take(buf);
        if bold && italic {
            s = wrap_inline(&s, "***");
        } else if bold {
            s = wrap_inline(&s, "**");
        } else if italic {
            s = wrap_inline(&s, "*");
        }
        if strike {
            s = wrap_inline(&s, "~~");
        }
        target.push_str(&s);
    };

    let flush_table = |rows: &mut Vec<Vec<String>>, out: &mut String| {
        if !rows.is_empty() {
            let md = render_table(rows);
            if !md.is_empty() {
                if !out.is_empty() && !out.ends_with("\n\n") {
                    out.push_str("\n\n");
                }
                out.push_str(&md);
                out.push('\n');
            }
            rows.clear();
        }
    };

    while i < bytes.len() {
        let b = bytes[i];
        match b {
            b'{' => {
                stack.push(state.clone());
                ignorable_next = false;
                i += 1;
            }
            b'}' => {
                if let Some(field) = state.in_info_field.take() {
                    let val = info_buf.trim().to_string();
                    if !val.is_empty() {
                        match field {
                            InfoField::Title => meta.title = Some(val),
                            InfoField::Author => meta.author = Some(val),
                            InfoField::Subject => meta.subject = Some(val),
                            InfoField::Keywords => meta.keywords = Some(val),
                        }
                    }
                    info_buf.clear();
                }
                let prev = stack.pop().unwrap_or_default();
                if (state.bold != prev.bold
                    || state.italic != prev.italic
                    || state.strike != prev.strike)
                    && !state.skip_dest
                {
                    let target = if in_table_row { &mut cur_cell } else { &mut out };
                    flush_run(&mut run_buf, run_bold, run_italic, run_strike, target);
                }
                state = prev;
                run_bold = state.bold;
                run_italic = state.italic;
                run_strike = state.strike;
                ignorable_next = false;
                i += 1;
            }
            b'\\' => {
                i += 1;
                if i >= bytes.len() {
                    break;
                }
                let next = bytes[i];
                match next {
                    b'\\' | b'{' | b'}' => {
                        i += 1;
                        if skip_chars > 0 {
                            skip_chars -= 1;
                        } else if !state.skip_dest {
                            if state.in_info_field.is_some() {
                                info_buf.push(next as char);
                            } else {
                                run_buf.push(next as char);
                            }
                        }
                    }
                    b'*' => {
                        ignorable_next = true;
                        i += 1;
                    }
                    b'\'' => {
                        i += 1;
                        if i + 1 < bytes.len() {
                            let hex = &bytes[i..i + 2];
                            i += 2;
                            if skip_chars > 0 {
                                skip_chars -= 1;
                            } else if !state.skip_dest
                                && let Ok(hex_str) = std::str::from_utf8(hex)
                                && let Ok(val) = u8::from_str_radix(hex_str, 16)
                            {
                                let byte_buf = [val];
                                let (cow, _, _) = WINDOWS_1252.decode(&byte_buf);
                                if state.in_info_field.is_some() {
                                    info_buf.push_str(&cow);
                                } else {
                                    run_buf.push_str(&cow);
                                }
                            }
                        }
                    }
                    b'~' => {
                        i += 1;
                        if !state.skip_dest {
                            run_buf.push(' ');
                        }
                    }
                    b'-' | b'_' => {
                        i += 1;
                        if next == b'_' && !state.skip_dest {
                            run_buf.push('-');
                        }
                    }
                    b'\n' | b'\r' => {
                        i += 1;
                        if !state.skip_dest {
                            let target = if in_table_row { &mut cur_cell } else { &mut out };
                            flush_run(&mut run_buf, run_bold, run_italic, run_strike, target);
                            target.push_str("\n\n");
                        }
                    }
                    c if c.is_ascii_alphabetic() => {
                        let start = i;
                        while i < bytes.len() && bytes[i].is_ascii_alphabetic() {
                            i += 1;
                        }
                        let word = std::str::from_utf8(&bytes[start..i]).unwrap_or("");
                        let mut sign = 1i64;
                        let mut has_param = false;
                        let mut param = 0i64;
                        if i < bytes.len() && bytes[i] == b'-' {
                            sign = -1;
                            i += 1;
                        }
                        let num_start = i;
                        while i < bytes.len() && bytes[i].is_ascii_digit() {
                            has_param = true;
                            i += 1;
                        }
                        if has_param
                            && let Ok(n) = std::str::from_utf8(&bytes[num_start..i])
                                .unwrap_or("0")
                                .parse::<i64>()
                        {
                            param = n * sign;
                        }
                        // Consume single trailing delimiter space per RTF spec
                        if i < bytes.len() && bytes[i] == b' ' {
                            i += 1;
                        }

                        if ignorable_next {
                            state.skip_dest = true;
                            ignorable_next = false;
                            continue;
                        }

                        match word {
                            "fonttbl" | "colortbl" | "stylesheet" | "pict" | "header"
                            | "headerl" | "headerr" | "headerf" | "footer" | "footerl"
                            | "footerr" | "footerf" | "object" | "xmlnstbl" | "revtbl"
                            | "latentstyles" | "themedata" | "colorschememapping"
                            | "datastore" => {
                                state.skip_dest = true;
                            }
                            "info" => {
                                state.skip_dest = true;
                            }
                            "title" if state.skip_dest => {
                                state.skip_dest = false;
                                state.in_info_field = Some(InfoField::Title);
                                info_buf.clear();
                            }
                            "author" if state.skip_dest => {
                                state.skip_dest = false;
                                state.in_info_field = Some(InfoField::Author);
                                info_buf.clear();
                            }
                            "subject" if state.skip_dest => {
                                state.skip_dest = false;
                                state.in_info_field = Some(InfoField::Subject);
                                info_buf.clear();
                            }
                            "keywords" if state.skip_dest => {
                                state.skip_dest = false;
                                state.in_info_field = Some(InfoField::Keywords);
                                info_buf.clear();
                            }
                            _ if state.skip_dest => {}
                            "uc" if has_param && param >= 0 => {
                                state.uc = param as usize;
                            }
                            "u" if has_param => {
                                let code = if param < 0 {
                                    (param + 65536) as u32
                                } else {
                                    param as u32
                                };
                                if let Some(ch) = char::from_u32(code) {
                                    if state.in_info_field.is_some() {
                                        info_buf.push(ch);
                                    } else {
                                        run_buf.push(ch);
                                    }
                                }
                                skip_chars = state.uc;
                            }
                            "b" => {
                                let new_b = !has_param || param != 0;
                                if new_b != state.bold {
                                    let target =
                                        if in_table_row { &mut cur_cell } else { &mut out };
                                    flush_run(
                                        &mut run_buf,
                                        run_bold,
                                        run_italic,
                                        run_strike,
                                        target,
                                    );
                                    state.bold = new_b;
                                    run_bold = new_b;
                                }
                            }
                            "i" => {
                                let new_i = !has_param || param != 0;
                                if new_i != state.italic {
                                    let target =
                                        if in_table_row { &mut cur_cell } else { &mut out };
                                    flush_run(
                                        &mut run_buf,
                                        run_bold,
                                        run_italic,
                                        run_strike,
                                        target,
                                    );
                                    state.italic = new_i;
                                    run_italic = new_i;
                                }
                            }
                            "strike" => {
                                let new_s = !has_param || param != 0;
                                if new_s != state.strike {
                                    let target =
                                        if in_table_row { &mut cur_cell } else { &mut out };
                                    flush_run(
                                        &mut run_buf,
                                        run_bold,
                                        run_italic,
                                        run_strike,
                                        target,
                                    );
                                    state.strike = new_s;
                                    run_strike = new_s;
                                }
                            }
                            "plain" => {
                                let target = if in_table_row { &mut cur_cell } else { &mut out };
                                flush_run(&mut run_buf, run_bold, run_italic, run_strike, target);
                                state.bold = false;
                                state.italic = false;
                                state.strike = false;
                                run_bold = false;
                                run_italic = false;
                                run_strike = false;
                            }
                            "trowd" => {
                                in_table_row = true;
                                cur_row.clear();
                                cur_cell.clear();
                            }
                            "cell" => {
                                in_table_row = true;
                                flush_run(
                                    &mut run_buf,
                                    run_bold,
                                    run_italic,
                                    run_strike,
                                    &mut cur_cell,
                                );
                                cur_row.push(cur_cell.trim().to_string());
                                cur_cell.clear();
                            }
                            "row" => {
                                if !cur_row.is_empty() {
                                    table_rows.push(std::mem::take(&mut cur_row));
                                }
                                in_table_row = false;
                            }
                            "par" | "sect" => {
                                if !in_table_row {
                                    flush_table(&mut table_rows, &mut out);
                                    flush_run(
                                        &mut run_buf,
                                        run_bold,
                                        run_italic,
                                        run_strike,
                                        &mut out,
                                    );
                                    out.push_str("\n\n");
                                } else {
                                    flush_run(
                                        &mut run_buf,
                                        run_bold,
                                        run_italic,
                                        run_strike,
                                        &mut cur_cell,
                                    );
                                    cur_cell.push(' ');
                                }
                            }
                            "line" => {
                                let target = if in_table_row { &mut cur_cell } else { &mut out };
                                flush_run(&mut run_buf, run_bold, run_italic, run_strike, target);
                                target.push('\n');
                            }
                            "tab" => {
                                run_buf.push('\t');
                            }
                            "emdash" => run_buf.push('—'),
                            "endash" => run_buf.push('–'),
                            "lquote" => run_buf.push('‘'),
                            "rquote" => run_buf.push('’'),
                            "ldblquote" => run_buf.push('“'),
                            "rdblquote" => run_buf.push('”'),
                            "bullet" => run_buf.push_str("- "),
                            "page" => {
                                flush_table(&mut table_rows, &mut out);
                                flush_run(&mut run_buf, run_bold, run_italic, run_strike, &mut out);
                                out.push_str("\n\n---\n\n");
                            }
                            _ => {}
                        }
                    }
                    _ => {
                        i += 1;
                    }
                }
            }
            b'\n' | b'\r' => {
                // Bare newlines in RTF source are ignored
                i += 1;
            }
            other => {
                i += 1;
                if skip_chars > 0 {
                    skip_chars -= 1;
                    continue;
                }
                if state.skip_dest {
                    continue;
                }
                let ch = if other.is_ascii() {
                    other as char
                } else {
                    let byte_buf = [other];
                    let (cow, _, _) = WINDOWS_1252.decode(&byte_buf);
                    if state.in_info_field.is_some() {
                        info_buf.push_str(&cow);
                    } else {
                        run_buf.push_str(&cow);
                    }
                    continue;
                };
                if state.in_info_field.is_some() {
                    info_buf.push(ch);
                } else {
                    run_buf.push(ch);
                }
            }
        }
    }

    flush_table(&mut table_rows, &mut out);
    flush_run(&mut run_buf, run_bold, run_italic, run_strike, &mut out);

    (out, meta)
}
