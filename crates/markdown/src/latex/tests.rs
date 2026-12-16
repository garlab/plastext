use super::*;
use plastext_buffer::FileSource;

fn build_text(text: &str) -> (FileSource, DocumentIndex) {
    let source = FileSource::from_bytes(text.as_bytes().to_vec());
    let document = build(&source, &AtomicBool::new(false)).unwrap();
    (source, document)
}

#[test]
fn tikz_figures_keep_source_captions_and_local_definitions() {
    let picture = r"\begin{tikzpicture}
        \node {$8$} child {node {\vertex{16}}} child[missing];
        \end{tikzpicture}";
    let text = format!(
        r"\begin{{document}}\begin{{figure}}
        \newcommand{{\vertex}}[1]{{$#1$}}
        {picture}
        \caption{{A tree}}\end{{figure}}
        \begin{{verbatim}}
{picture}
\end{{verbatim}}
        \end{{document}}"
    );
    let (source, index) = build_text(&text);
    let blocks = index.parse_page(&source, 0, || false).unwrap();
    let pictures: Vec<_> = blocks
        .iter()
        .filter(|b| b.kind == BlockKind::Tikz)
        .collect();
    assert_eq!(pictures.len(), 1);
    let figure = pictures[0];
    assert_eq!(figure.text, picture);
    assert_eq!(&text[figure.source.clone()], picture);
    assert!(
        index
            .tikz_source(figure)
            .unwrap()
            .contains(r"\newcommand{\vertex}[1]{$#1$}")
    );
    assert!(
        blocks
            .iter()
            .any(|b| b.text.contains("A tree") && b.kind == BlockKind::Paragraph)
    );
    assert!(
        blocks
            .iter()
            .any(|b| b.text.contains(picture) && matches!(b.kind, BlockKind::Code { .. }))
    );
}

#[test]
fn large_tikz_from_an_included_macro_stays_whole_at_the_call_site() {
    let dir = tempfile::tempdir().unwrap();
    let picture = format!(
        "\\begin{{tikzpicture}}[x=.094cm,y=-.58cm,font=\\footnotesize]\n{}\\end{{tikzpicture}}",
        "\\fill[sea] (0,0) circle[radius=.78pt];\n".repeat(680)
    );
    assert!(picture.len() > crate::BLOCK_TEXT_LIMIT);
    std::fs::write(
        dir.path().join("plot.tex"),
        format!("\\newcommand{{\\plot}}{{%\n{picture}}}"),
    )
    .unwrap();
    let text = r"\documentclass{article}
\definecolor{sea}{HTML}{00665D}
\input{plot.tex}
\begin{document}
\begin{figure}\centering
\plot
\caption{Distinct values}
\end{figure}
\end{document}";
    let source = FileSource::from_bytes(text.as_bytes().to_vec());
    let index = build_with_path(
        &source,
        &dir.path().join("main.tex"),
        &AtomicBool::new(false),
    )
    .unwrap();
    let blocks = index.parse_page(&source, 0, || false).unwrap();
    let figure = &blocks[0];
    assert_eq!(figure.kind, BlockKind::Tikz);
    assert_eq!(figure.text, picture);
    assert_eq!(
        index.source_offset(figure.source.start),
        text.find(r"\plot").unwrap()
    );
    assert!(blocks[1].text.contains("Distinct values"));
    let input = index.tikz_source(figure).unwrap();
    assert!(input.contains(r"\definecolor{sea}{HTML}{00665D}"));
    assert!(input.ends_with(&picture));
}

#[test]
fn tikz_worker_receives_only_literal_preamble_colors_in_order() {
    let picture = r"\begin{tikzpicture}\fill[sea] (0,0) circle (1);\end{tikzpicture}";
    let preamble = r"\documentclass{article}
% \definecolor{comment}{HTML}{FFFFFF}
\definecolor{sea}{RGB}{0,102,93}\definecolor{brick}{HTML}{B34021}
{\definecolor{local}{HTML}{FFFFFF}}
\definecolor{unsupported}{wave}{500}
\definecolor{dynamic}{HTML}{\value}
\definecolor {sea} {HTML} {00665D} % last definition wins
\begin{document}
\begin{verbatim}
\definecolor{example}{HTML}{FFFFFF}
\end{verbatim}";
    let (source, index) = build_text(&format!("{preamble}\n{picture}"));
    let blocks = index.parse_page(&source, 0, || false).unwrap();
    let figure = blocks.iter().find(|b| b.kind == BlockKind::Tikz).unwrap();
    assert_eq!(
        index.tikz_source(figure).unwrap(),
        format!(
            r"\definecolor{{sea}}{{RGB}}{{0,102,93}}
\definecolor{{brick}}{{HTML}}{{B34021}}
\definecolor {{sea}} {{HTML}} {{00665D}}
{picture}"
        )
    );
}

#[test]
fn oversized_and_unterminated_tikz_pictures_keep_their_source() {
    for picture in [
        format!(
            r"\begin{{tikzpicture}}{}\end{{tikzpicture}}",
            "a".repeat(MAX_TIKZ_BYTES)
        ),
        format!(
            r"\begin{{tikzpicture}}{}\end{{tikzpicture}}",
            "%\n".repeat(crate::DIAGRAM_LINE_LIMIT)
        ),
        String::from(r"\begin{tikzpicture}\node {unfinished};"),
    ] {
        let (source, index) = build_text(&format!(r"\begin{{document}}{picture}"));
        let blocks = index.parse_page(&source, 0, || false).unwrap();
        assert!(
            blocks
                .iter()
                .all(|b| b.kind != BlockKind::Tikz && b.text.len() <= crate::BLOCK_TEXT_LIMIT)
        );
        assert_eq!(
            blocks.iter().map(|b| b.text.as_str()).collect::<String>(),
            picture
        );
    }
}

#[test]
fn title_and_abstract_keep_separate_borders_and_source_positions() {
    let text = r"\documentclass{article}
\title{The spectrum}\author{A. Writer}\date{A date}
\begin{document}\maketitle\begin{abstract}
First paragraph.

Second paragraph with a display:
\[x=2\]
After the display.
\end{abstract}
\begin{quote}A separate quote.\end{quote}
\section{Introduction}Body.\end{document}";
    let (source, index) = build_text(text);
    let blocks = index.parse_page(&source, 0, || false).unwrap();
    assert!(blocks[0].text.contains("The spectrum"));
    assert_eq!(blocks[1].text, "A. Writer");
    assert_eq!(blocks[2].text, "A date");
    assert!(blocks[..3].iter().all(|b| b.quote.is_none()));
    let abstract_blocks = &blocks[3..7];
    assert!(abstract_blocks.iter().all(|b| b.quote.is_some()));
    assert!(!abstract_blocks[0].quote_continued);
    assert!(abstract_blocks[1..].iter().all(|b| b.quote_continued));
    assert_eq!(abstract_blocks[2].kind, BlockKind::Math);
    assert_eq!(blocks[7].text, "A separate quote.");
    assert!(blocks[7].quote.is_some() && !blocks[7].quote_continued);
    assert!(
        blocks[8..]
            .iter()
            .all(|b| b.quote.is_none() && !b.quote_continued)
    );
    assert!(
        index
            .blocks
            .windows(2)
            .all(|pair| pair[0].source.start <= pair[1].source.start)
    );
    let offset = text.find("First paragraph.").unwrap();
    assert_eq!(index.block_at(offset), 3);
    assert_eq!(index.source_offset(blocks[3].source.start), offset);
    for (entry, block) in index.blocks.iter().zip(&blocks) {
        assert_eq!(entry.quote_continued, block.quote_continued);
    }
}

#[test]
fn abstract_border_continues_across_lazy_pages() {
    let text = format!(
        "\\documentclass{{amsart}}\\title{{Title}}\\begin{{document}}\\begin{{abstract}}{}\\end{{abstract}}\\maketitle\\section{{After}}Body.\\end{{document}}",
        "A paragraph in a long abstract.\n\n".repeat(2500)
    );
    let (source, index) = build_text(&text);
    assert!(index.pages.len() > 2);
    for page in (0..index.pages.len()).rev() {
        let blocks = index.parse_page(&source, page, || false).unwrap();
        let entries = index
            .blocks
            .iter()
            .filter(|entry| entry.page as usize == page);
        for (entry, block) in entries.zip(&blocks) {
            assert_eq!(entry.quote_continued, block.quote_continued);
        }
        if page > 0 {
            assert!(blocks.first().unwrap().quote_continued);
        }
    }
    let last = index
        .parse_page(&source, index.pages.len() - 1, || false)
        .unwrap();
    assert!(last.last().unwrap().quote.is_none());
    assert!(!last.last().unwrap().quote_continued);
}

#[test]
fn local_inputs_listings_and_bibliography_keep_root_positions() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    std::fs::create_dir(root.join(".git")).unwrap();
    std::fs::create_dir(root.join("paper")).unwrap();
    std::fs::create_dir(root.join("code")).unwrap();
    std::fs::write(
        root.join("code/check.py"),
        "# omitted\nprint(42)\n# omitted too\n",
    )
    .unwrap();
    std::fs::write(
        root.join("paper/table.tex"),
        r"\begin{tabular}{lr}Name&Value\\ Alpha&42\\\end{tabular}",
    )
    .unwrap();
    let text = r"\newcommand{\codepath}{../code}
\IfFileExists{../missing/check.py}{\renewcommand{\codepath}{../missing}}{}
\begin{document}
\section{Before}
\input{table}
\VerbatimInput[firstline=2,lastline=2]{\codepath/check.py}
\lstinputlisting[language=Python,firstline=2,lastline=2]{\codepath/check.py}
\section{After}\label{after}Tail $x$.
\begin{thebibliography}{9}\bibitem{book}A book.\bibitem[Author, 2024]{named}Another book.\end{thebibliography}
\end{document}";
    let source = FileSource::from_bytes(text.as_bytes().to_vec());
    let index = build_with_path(
        &source,
        &root.join("paper/main.tex"),
        &AtomicBool::new(false),
    )
    .unwrap();
    let blocks: Vec<_> = (0..index.pages.len())
        .flat_map(|p| index.parse_page(&source, p, || false).unwrap())
        .collect();
    let body = blocks
        .iter()
        .map(|b| b.text.as_str())
        .collect::<Vec<_>>()
        .join("\n");
    assert!(!body.contains(r"\input"), "{body}");
    assert!(!body.contains("Input["), "{body}");
    assert!(!body.contains("omitted"), "{body}");
    assert!(body.contains("Alpha") && body.contains("42"), "{body}");
    assert_eq!(
        blocks
            .iter()
            .filter(|b| matches!(b.kind, BlockKind::Code { .. }) && b.text.contains("print(42)"))
            .count(),
        2
    );
    let markers: Vec<_> = blocks.iter().filter_map(|b| b.marker.as_deref()).collect();
    assert!(markers.contains(&"[1]"), "{markers:?}");
    assert!(markers.contains(&"[Author, 2024]"), "{markers:?}");
    assert!(!markers.iter().any(|m| m.starts_with("[[")));
    let after = index
        .headings
        .iter()
        .find(|h| h.text.contains("After"))
        .unwrap();
    let original = text.find(r"\section{After}").unwrap();
    assert_eq!(index.source_offset(after.source.start), original);
    assert_eq!(index.rendered_offset(original), after.source.start);
    let listing = blocks
        .iter()
        .find(|b| matches!(b.kind, BlockKind::Code { .. }))
        .unwrap();
    assert_eq!(
        index.source_offset(listing.source.start),
        text.find(r"\VerbatimInput").unwrap()
    );
    assert_eq!(index.dependencies().len(), 3);
    assert!(index.dependencies().iter().all(|d| !d.changed()));
    std::fs::write(root.join("code/check.py"), "print('new')\n").unwrap();
    assert!(index.dependencies().iter().any(Dependency::changed));
}

#[test]
fn missing_oversized_and_outside_inputs_remain_visible() {
    let dir = tempfile::tempdir().unwrap();
    let base = dir.path().join("paper");
    std::fs::create_dir(&base).unwrap();
    std::fs::write(dir.path().join("outside.tex"), "private outside text").unwrap();
    let huge = std::fs::File::create(base.join("huge.tex")).unwrap();
    huge.set_len(MAX_SOURCE_BYTES as u64 + 1).unwrap();
    let text = r"\input{missing}\input{huge}\input{../outside}";
    let source = FileSource::from_bytes(text.as_bytes().to_vec());
    let index = build_with_path(&source, &base.join("main.tex"), &AtomicBool::new(false)).unwrap();
    let blocks = index.parse_page(&source, 0, || false).unwrap();
    let body = blocks
        .iter()
        .map(|b| b.text.as_str())
        .collect::<Vec<_>>()
        .join("\n");
    assert!(body.contains("missing") && body.contains("huge") && body.contains("../outside"));
    assert!(!body.contains("private outside text"));
    assert!(!index.warnings.is_empty());
    assert!(
        index
            .dependencies()
            .iter()
            .all(|d| d.path.starts_with(std::fs::canonicalize(&base).unwrap()))
    );
    std::fs::write(base.join("missing.tex"), "now available").unwrap();
    assert!(index.dependencies().iter().any(Dependency::changed));
}

#[cfg(unix)]
#[test]
fn input_symlinks_cannot_escape_the_project() {
    let dir = tempfile::tempdir().unwrap();
    let base = dir.path().join("paper");
    std::fs::create_dir(&base).unwrap();
    std::fs::write(dir.path().join("outside.tex"), "outside content").unwrap();
    std::os::unix::fs::symlink("../outside.tex", base.join("link.tex")).unwrap();
    let source = FileSource::from_bytes(br"\input{link}".to_vec());
    let index = build_with_path(&source, &base.join("main.tex"), &AtomicBool::new(false)).unwrap();
    let blocks = index.parse_page(&source, 0, || false).unwrap();
    assert!(!blocks.iter().any(|b| b.text.contains("outside content")));
}

#[test]
fn native_events_preserve_structure_math_references_and_unsupported_source() {
    let text = r"\documentclass{article}
\newcommand{\R}{\mathbb{R}}
\title{A native document}\author{A. Writer}\date{}
\begin{document}\maketitle
\section{Introduction}\label{intro}
Text with \textbf{bold}, \emph{emphasis}, and $x\in\R$.
\begin{equation}\label{eq}x=2\end{equation}
See section \ref{intro} and equation \eqref{eq}.
\begin{itemize}\item First\item Second\end{itemize}
\begin{tabular}{lr}Name&Value\\\hline Alpha&42\\\end{tabular}
\begin{verbatim}
raw $x$ \unknown
\end{verbatim}
\unknown{visible}\input{chapter}
\end{document}";
    let (source, index) = build_text(text);
    let blocks = index.parse_page(&source, 0, || false).unwrap();
    let all = blocks
        .iter()
        .map(|b| b.text.as_str())
        .collect::<Vec<_>>()
        .join("\n");
    assert!(all.contains("A native document"));
    assert!(all.contains("See section 1 and equation (1)"), "{all}");
    assert!(all.contains(r"\unknown"));
    assert!(all.contains("chapter"));
    assert!(blocks.iter().any(|b| {
        b.spans
            .iter()
            .any(|s| s.style.strong && &b.text[s.range.clone()] == "bold")
    }));
    assert!(
        blocks
            .iter()
            .any(|b| b.marker.as_deref() == Some("•") && b.text == "First")
    );
    assert!(
        blocks
            .iter()
            .any(|b| matches!(&b.kind, BlockKind::TableRow { cells, .. } if cells.len() == 2))
    );
    let equation = blocks.iter().find(|b| b.kind == BlockKind::Math).unwrap();
    assert!(equation.text.contains(r"\tag*{(1)}"), "{}", equation.text);
    let context = index.macro_context(text.find("$x").unwrap());
    assert!(context.latex().unwrap().bindings().any(|b| b.name == r"\R"));
}

#[test]
fn pages_restore_nested_styles_and_macros_when_visited_backwards() {
    let text = format!(
        r"\def\value{{1}}\begin{{quote}}\begin{{itemize}}{}\end{{itemize}}\end{{quote}}\def\value{{2}}$\value$",
        "\\item \\textbf{bold} and $\\value$\n\n".repeat(2500)
    );
    let (source, index) = build_text(&text);
    assert!(index.pages.len() > 2);
    let forward: Vec<_> = (0..index.pages.len())
        .map(|p| index.parse_page(&source, p, || false).unwrap())
        .collect();
    for page in (0..index.pages.len()).rev() {
        assert_eq!(
            index.parse_page(&source, page, || false).unwrap(),
            forward[page]
        );
    }
    assert_eq!(
        forward
            .iter()
            .flatten()
            .filter(|b| b.marker.is_some())
            .count(),
        2500
    );
    let first = text.find("$\\value$").unwrap();
    let last = text.rfind("$\\value$").unwrap();
    let body = |offset| {
        index
            .macro_context(offset)
            .latex()
            .unwrap()
            .bindings()
            .find(|b| b.name == r"\value")
            .unwrap()
            .body
            .clone()
    };
    assert_eq!(body(first), "1");
    assert_eq!(body(last), "2");
    let mut hits = Vec::new();
    index
        .search(
            &source,
            "bold",
            3000,
            || false,
            |batch| {
                hits.extend(batch);
                true
            },
        )
        .unwrap();
    assert_eq!(hits.len(), 2500);
}

#[test]
fn cancellation_and_snapshot_limits_leave_source_available() {
    let source = FileSource::from_bytes(b"\\section{Test}".to_vec());
    assert_eq!(
        build(&source, &AtomicBool::new(true)).unwrap_err().kind(),
        io::ErrorKind::Interrupted
    );
    struct Large;
    impl DocumentSource for Large {
        fn byte_len(&self) -> u64 {
            (MAX_SOURCE_BYTES + 1) as u64
        }
        fn read_range(&self, _: Range<u64>, _: &mut Vec<u8>) -> io::Result<()> {
            panic!("must reject before reading")
        }
    }
    assert!(
        build(&Large, &AtomicBool::new(false))
            .unwrap_err()
            .to_string()
            .contains("32 MiB")
    );
    let (_, index) = build_text("Hello");
    assert_eq!(
        index.parse_page(&source, 0, || true).unwrap_err().kind(),
        io::ErrorKind::Interrupted
    );
}

#[test]
fn huge_plain_paragraph_is_split_into_bounded_blocks() {
    let text = "some words ".repeat(9000);
    let (source, index) = build_text(&text);
    let blocks = index.parse_page(&source, 0, || false).unwrap();
    assert!(blocks.len() > 1);
    for pair in blocks.windows(2) {
        assert_eq!(pair[0].source.end, pair[1].source.start);
        assert!(pair[1].source.start > pair[0].source.start);
    }
    assert!(
        blocks
            .iter()
            .all(|b| b.text.len() <= crate::BLOCK_TEXT_LIMIT)
    );
    assert_eq!(
        blocks
            .iter()
            .map(|b| b.text.as_str())
            .collect::<String>()
            .trim(),
        text.trim()
    );
}

#[test]
#[ignore = "manual release-mode timing; prints summaries only"]
fn native_latex_timing() {
    let paragraph =
        "\\section{Reading}\nText with \\textbf{emphasis}, \\emph{italics}, and $x^2+y^2$.\n\n";
    for repetitions in [1000, 15000] {
        let text = paragraph.repeat(repetitions);
        let start = std::time::Instant::now();
        let (source, index) = build_text(&text);
        let indexing = start.elapsed();
        let start = std::time::Instant::now();
        let last = index
            .parse_page(&source, index.pages.len() - 1, || false)
            .unwrap();
        println!(
            "bytes={} pages={} blocks={} index_ms={:.2} last_page_ms={:.2} retained_budget_bytes={}",
            text.len(),
            index.pages.len(),
            index.blocks.len(),
            indexing.as_secs_f64() * 1000.,
            start.elapsed().as_secs_f64() * 1000.,
            index.retained_bytes()
        );
        assert!(!last.is_empty());
    }
}
