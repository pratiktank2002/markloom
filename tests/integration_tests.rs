use markloom::cli::ConvertArgs;
use markloom::{convert_file, run_convert, ConvertOptions, Format};
use std::fs::{self, File};
use std::io::Write;
use std::path::Path;
use tempfile::TempDir;
use zip::write::SimpleFileOptions;
use zip::ZipWriter;

fn write_zip(path: &Path, entries: &[(&str, &str)]) {
    let file = File::create(path).unwrap();
    let mut zip = ZipWriter::new(file);
    let opts = SimpleFileOptions::default();
    for (name, content) in entries {
        zip.start_file(*name, opts).unwrap();
        zip.write_all(content.as_bytes()).unwrap();
    }
    zip.finish().unwrap();
}

/// Build a tiny valid single-page PDF containing the given ASCII text.
fn write_minimal_pdf(path: &Path, text: &str) {
    let stream = format!("BT /F1 18 Tf 72 720 Td ({text}) Tj ET");
    let obj1 = "1 0 obj\n<< /Type /Catalog /Pages 2 0 R >>\nendobj\n";
    let obj2 = "2 0 obj\n<< /Type /Pages /Kids [3 0 R] /Count 1 >>\nendobj\n";
    let obj3 = "3 0 obj\n<< /Type /Page /Parent 2 0 R /Resources << /Font << /F1 4 0 R >> >> /MediaBox [0 0 612 792] /Contents 5 0 R >>\nendobj\n";
    let obj4 = "4 0 obj\n<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>\nendobj\n";
    let obj5 = format!(
        "5 0 obj\n<< /Length {} >>\nstream\n{stream}\nendstream\nendobj\n",
        stream.len()
    );

    let mut pdf = String::from("%PDF-1.4\n");
    let mut offsets = vec![0usize];
    for obj in [obj1, obj2, obj3, obj4, obj5.as_str()] {
        offsets.push(pdf.len());
        pdf.push_str(obj);
    }
    let xref_offset = pdf.len();
    pdf.push_str(&format!("xref\n0 {}\n", offsets.len()));
    pdf.push_str("0000000000 65535 f \n");
    for off in &offsets[1..] {
        pdf.push_str(&format!("{off:010} 00000 n \n"));
    }
    pdf.push_str(&format!(
        "trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref_offset}\n%%EOF\n",
        offsets.len()
    ));
    fs::write(path, pdf).unwrap();
}

#[test]
fn converts_pdf_to_markdown() {
    let dir = TempDir::new().unwrap();
    let pdf_path = dir.path().join("sample.pdf");
    write_minimal_pdf(&pdf_path, "Hello from PDF");

    let out = convert_file(&pdf_path, &ConvertOptions::default()).unwrap();
    assert_eq!(out.format, Format::Pdf);
    assert!(
        out.markdown.contains("Hello from PDF"),
        "unexpected PDF markdown: {}",
        out.markdown
    );
}

#[test]
fn converts_docx_with_structure_and_frontmatter() {
    let dir = TempDir::new().unwrap();
    let path = dir.path().join("report.docx");
    write_zip(
        &path,
        &[
            (
                "docProps/core.xml",
                r#"<?xml version="1.0" encoding="UTF-8"?>
<cp:coreProperties xmlns:cp="http://schemas.openxmlformats.org/package/2006/metadata/core-properties" xmlns:dc="http://purl.org/dc/elements/1.1/">
  <dc:title>Quarterly Report</dc:title>
  <dc:creator>Ada Lovelace</dc:creator>
</cp:coreProperties>"#,
            ),
            (
                "word/styles.xml",
                r#"<?xml version="1.0" encoding="UTF-8"?>
<w:styles xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">
  <w:style w:type="paragraph" w:styleId="Heading1"><w:name w:val="heading 1"/></w:style>
</w:styles>"#,
            ),
            (
                "word/numbering.xml",
                r#"<?xml version="1.0" encoding="UTF-8"?>
<w:numbering xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">
  <w:abstractNum w:abstractNumId="1">
    <w:lvl w:ilvl="0"><w:numFmt w:val="bullet"/></w:lvl>
  </w:abstractNum>
  <w:num w:numId="1"><w:abstractNumId w:val="1"/></w:num>
</w:numbering>"#,
            ),
            (
                "word/_rels/document.xml.rels",
                r#"<?xml version="1.0" encoding="UTF-8"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Target="https://example.com"/>
</Relationships>"#,
            ),
            (
                "word/document.xml",
                r#"<?xml version="1.0" encoding="UTF-8"?>
<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships">
  <w:body>
    <w:p><w:pPr><w:pStyle w:val="Heading1"/></w:pPr><w:r><w:t>Overview</w:t></w:r></w:p>
    <w:p>
      <w:r><w:t>Hello </w:t></w:r>
      <w:r><w:rPr><w:b/></w:rPr><w:t>bold</w:t></w:r>
      <w:r><w:t> &amp; </w:t></w:r>
      <w:hyperlink r:id="rId1"><w:r><w:t>Example</w:t></w:r></w:hyperlink>
    </w:p>
    <w:p><w:pPr><w:numPr><w:ilvl w:val="0"/><w:numId w:val="1"/></w:numPr></w:pPr><w:r><w:t>Item one</w:t></w:r></w:p>
    <w:tbl>
      <w:tr><w:tc><w:p><w:r><w:t>Key</w:t></w:r></w:p></w:tc><w:tc><w:p><w:r><w:t>Val</w:t></w:r></w:p></w:tc></w:tr>
      <w:tr><w:tc><w:p><w:r><w:t>A</w:t></w:r></w:p></w:tc><w:tc><w:p><w:r><w:t>1|2</w:t></w:r></w:p></w:tc></w:tr>
    </w:tbl>
  </w:body>
</w:document>"#,
            ),
        ],
    );

    let out = convert_file(
        &path,
        &ConvertOptions {
            frontmatter: true,
            ..Default::default()
        },
    )
    .unwrap();
    let md = out.markdown;
    assert!(md.contains("title: \"Quarterly Report\""), "{md}");
    assert!(md.contains("author: \"Ada Lovelace\""), "{md}");
    assert!(md.contains("# Overview"), "{md}");
    assert!(md.contains("**bold**"), "{md}");
    assert!(md.contains("& [Example](https://example.com)"), "{md}");
    assert!(md.contains("- Item one"), "{md}");
    assert!(md.contains("| Key | Val |"), "{md}");
    assert!(md.contains("| A | 1\\|2 |"), "{md}");
}

#[test]
fn converts_pptx_with_notes() {
    let dir = TempDir::new().unwrap();
    let path = dir.path().join("deck.pptx");
    write_zip(
        &path,
        &[
            (
                "ppt/presentation.xml",
                r#"<?xml version="1.0"?><p:presentation xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships"><p:sldIdLst><p:sldId id="256" r:id="rId1"/></p:sldIdLst></p:presentation>"#,
            ),
            (
                "ppt/_rels/presentation.xml.rels",
                r#"<?xml version="1.0"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Target="slides/slide1.xml"/></Relationships>"#,
            ),
            (
                "ppt/slides/_rels/slide1.xml.rels",
                r#"<?xml version="1.0"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId2" Target="../notesSlides/notesSlide1.xml"/></Relationships>"#,
            ),
            (
                "ppt/slides/slide1.xml",
                r#"<?xml version="1.0"?><p:sld xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"><p:cSld><p:spTree><p:sp><p:nvSpPr><p:nvPr><p:ph type="title"/></p:nvPr></p:nvSpPr><p:txBody><a:p><a:r><a:t>Welcome</a:t></a:r></a:p></p:txBody></p:sp><p:sp><p:txBody><a:p><a:r><a:t>Point A</a:t></a:r></a:p><a:p><a:pPr lvl="1"/><a:r><a:t>Subpoint</a:t></a:r></a:p></p:txBody></p:sp></p:spTree></p:cSld></p:sld>"#,
            ),
            (
                "ppt/notesSlides/notesSlide1.xml",
                r#"<?xml version="1.0"?><p:notes xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"><p:cSld><p:spTree><p:sp><p:txBody><a:p><a:r><a:t>Remember to smile</a:t></a:r></a:p></p:txBody></p:sp></p:spTree></p:cSld></p:notes>"#,
            ),
        ],
    );

    let out = convert_file(&path, &ConvertOptions::default()).unwrap();
    assert!(out.markdown.contains("## Slide 1: Welcome"), "{}", out.markdown);
    assert!(out.markdown.contains("- Point A"), "{}", out.markdown);
    assert!(out.markdown.contains("  - Subpoint"), "{}", out.markdown);
    assert!(out.markdown.contains("Remember to smile"), "{}", out.markdown);
}

#[test]
fn converts_odt_and_epub_and_rtf_and_html_and_eml_and_csv() {
    let dir = TempDir::new().unwrap();

    // ODT
    let odt_path = dir.path().join("doc.odt");
    write_zip(
        &odt_path,
        &[
            ("mimetype", "application/vnd.oasis.opendocument.text"),
            (
                "content.xml",
                r#"<?xml version="1.0" encoding="UTF-8"?>
<office:document-content xmlns:office="urn:oasis:names:tc:opendocument:xmlns:office:1.0" xmlns:text="urn:oasis:names:tc:opendocument:xmlns:text:1.0" xmlns:style="urn:oasis:names:tc:opendocument:xmlns:style:1.0" xmlns:fo="urn:oasis:names:tc:opendocument:xmlns:xsl-fo-compatible:1.0">
  <office:automatic-styles>
    <style:style style:name="T1" style:family="text"><style:text-properties fo:font-weight="bold"/></style:style>
  </office:automatic-styles>
  <office:body><office:text>
    <text:h text:outline-level="1">ODT Title</text:h>
    <text:p>Hello <text:span text:style-name="T1">ODT</text:span> world</text:p>
  </office:text></office:body>
</office:document-content>"#,
            ),
        ],
    );
    let odt_out = convert_file(&odt_path, &ConvertOptions::default()).unwrap();
    assert!(odt_out.markdown.contains("# ODT Title"), "{}", odt_out.markdown);
    assert!(odt_out.markdown.contains("**ODT**"), "{}", odt_out.markdown);

    // EPUB
    let epub_path = dir.path().join("book.epub");
    write_zip(
        &epub_path,
        &[
            ("mimetype", "application/epub+zip"),
            (
                "META-INF/container.xml",
                r#"<?xml version="1.0"?><container version="1.0" xmlns="urn:oasis:names:tc:opendocument:xmlns:container"><rootfiles><rootfile full-path="OEBPS/content.opf" media-type="application/oebps-package+xml"/></rootfiles></container>"#,
            ),
            (
                "OEBPS/content.opf",
                r#"<?xml version="1.0"?><package xmlns="http://www.idpf.org/2007/opf" version="3.0"><metadata xmlns:dc="http://purl.org/dc/elements/1.1/"><dc:title>Mini Book</dc:title><dc:creator>Grace</dc:creator></metadata><manifest><item id="c1" href="ch1.xhtml" media-type="application/xhtml+xml"/></manifest><spine><itemref idref="c1"/></spine></package>"#,
            ),
            (
                "OEBPS/ch1.xhtml",
                r#"<html><body><h1>Chapter One</h1><p>Once upon a time.</p></body></html>"#,
            ),
        ],
    );
    let epub_out = convert_file(
        &epub_path,
        &ConvertOptions {
            frontmatter: true,
            ..Default::default()
        },
    )
    .unwrap();
    assert!(epub_out.markdown.contains("title: \"Mini Book\""), "{}", epub_out.markdown);
    assert!(epub_out.markdown.contains("# Chapter One"), "{}", epub_out.markdown);
    assert!(epub_out.markdown.contains("Once upon a time."), "{}", epub_out.markdown);

    // RTF
    let rtf_path = dir.path().join("note.rtf");
    fs::write(
        &rtf_path,
        r#"{\rtf1\ansi{\fonttbl{\f0 Arial;}}Hello {\b bold} and caf\'e9!\par Second paragraph.}"#,
    )
    .unwrap();
    let rtf_out = convert_file(&rtf_path, &ConvertOptions::default()).unwrap();
    assert!(rtf_out.markdown.contains("**bold**"), "{}", rtf_out.markdown);
    assert!(rtf_out.markdown.contains("café!"), "{}", rtf_out.markdown);
    assert!(rtf_out.markdown.contains("Second paragraph."), "{}", rtf_out.markdown);

    // HTML
    let html_path = dir.path().join("page.html");
    fs::write(
        &html_path,
        "<html><head><title>Web Page</title><script>bad()</script></head><body><h1>Heading</h1><p>Body text</p></body></html>",
    )
    .unwrap();
    let html_out = convert_file(&html_path, &ConvertOptions::default()).unwrap();
    assert!(html_out.markdown.contains("# Heading"), "{}", html_out.markdown);
    assert!(!html_out.markdown.contains("bad()"), "{}", html_out.markdown);

    // EML
    let eml_path = dir.path().join("mail.eml");
    fs::write(
        &eml_path,
        "From: alice@example.com\nTo: bob@example.com\nSubject: Status\n\nAll systems go.\n",
    )
    .unwrap();
    let eml_out = convert_file(&eml_path, &ConvertOptions::default()).unwrap();
    assert!(eml_out.markdown.contains("# Status"), "{}", eml_out.markdown);
    assert!(eml_out.markdown.contains("All systems go."), "{}", eml_out.markdown);

    // CSV & TSV
    let csv_path = dir.path().join("data.csv");
    fs::write(&csv_path, "name,score\nAlice,95\nBob,88\n").unwrap();
    let csv_out = convert_file(&csv_path, &ConvertOptions::default()).unwrap();
    assert!(csv_out.markdown.contains("| name | score |"), "{}", csv_out.markdown);
    assert!(csv_out.markdown.contains("| Alice | 95 |"), "{}", csv_out.markdown);

    let tsv_path = dir.path().join("data.tsv");
    fs::write(&tsv_path, "col1\tcol2\nx\ty\n").unwrap();
    let tsv_out = convert_file(&tsv_path, &ConvertOptions::default()).unwrap();
    assert!(tsv_out.markdown.contains("| col1 | col2 |"), "{}", tsv_out.markdown);

    // JSON
    let json_path = dir.path().join("cfg.json");
    fs::write(&json_path, r#"{"a":1,"b":true}"#).unwrap();
    let json_out = convert_file(&json_path, &ConvertOptions::default()).unwrap();
    assert!(json_out.markdown.contains("```json"), "{}", json_out.markdown);
}

#[test]
fn detects_extensionless_magic_bytes() {
    let dir = TempDir::new().unwrap();
    let path = dir.path().join("mystery_file");
    write_minimal_pdf(&path, "Magic PDF");
    assert_eq!(Format::detect(&path), Some(Format::Pdf));
    let out = convert_file(&path, &ConvertOptions::default()).unwrap();
    assert!(out.markdown.contains("Magic PDF"));
}

#[test]
fn converts_folder_non_recursive_recursive_flat_and_merge() {
    let root = TempDir::new().unwrap();
    let src = root.path().join("docs");
    let sub = src.join("nested");
    fs::create_dir_all(&sub).unwrap();

    fs::write(src.join("a.txt"), "Alpha content").unwrap();
    fs::write(src.join("b.csv"), "k,v\none,1\n").unwrap();
    fs::write(src.join("ignore.bin"), [0u8, 1, 2, 3]).unwrap();
    fs::write(sub.join("c.html"), "<h2>Nested</h2>").unwrap();
    // Same stem collision in flat mode
    fs::write(src.join("dup.txt"), "From TXT").unwrap();
    fs::write(src.join("dup.html"), "<p>From HTML</p>").unwrap();

    // 1. Non-recursive direct folder conversion into output dir
    let out_nr = root.path().join("out_nr");
    let summary = run_convert(&ConvertArgs {
        inputs: vec![src.clone()],
        output: Some(out_nr.clone()),
        no_progress: true,
        ..Default::default()
    })
    .unwrap();
    assert_eq!(summary.converted, 4);
    assert_eq!(summary.failed, 0);
    assert!(summary.hint.is_some());
    assert!(out_nr.join("a.md").exists());
    assert!(out_nr.join("b.md").exists());
    assert!(out_nr.join("dup.txt.md").exists());
    assert!(out_nr.join("dup.html.md").exists());
    assert!(!out_nr.join("nested/c.md").exists());

    // 2. Recursive with --ext filter
    let out_rec = root.path().join("out_rec");
    let summary_rec = run_convert(&ConvertArgs {
        inputs: vec![src.clone()],
        output: Some(out_rec.clone()),
        recursive: true,
        ext: Some("html,txt".to_string()),
        exclude: Some("dup".to_string()),
        no_progress: true,
        ..Default::default()
    })
    .unwrap();
    assert_eq!(summary_rec.converted, 2);
    assert!(out_rec.join("a.md").exists());
    assert!(out_rec.join("nested/c.md").exists());
    assert!(!out_rec.join("b.md").exists());

    // 3. Dry run writes nothing
    let out_dry = root.path().join("out_dry");
    let summary_dry = run_convert(&ConvertArgs {
        inputs: vec![src.clone()],
        output: Some(out_dry.clone()),
        recursive: true,
        dry_run: true,
        no_progress: true,
        ..Default::default()
    })
    .unwrap();
    assert_eq!(summary_dry.dry_run, 5);
    assert!(!out_dry.exists());

    // 4. Merge mode
    let merged_path = root.path().join("all.md");
    let summary_merge = run_convert(&ConvertArgs {
        inputs: vec![src.clone()],
        recursive: true,
        merge: Some(merged_path.clone()),
        no_progress: true,
        ..Default::default()
    })
    .unwrap();
    assert_eq!(summary_merge.converted, 5);
    let merged_text = fs::read_to_string(&merged_path).unwrap();
    assert!(merged_text.contains("## Table of Contents"));
    assert!(merged_text.contains("Alpha content"));
    assert!(merged_text.contains("## Nested"));
}
