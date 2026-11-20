//! Native Markdown model. Parsing and source mapping never depend on GPUI.
mod macros;
pub use macros::{MacroContext, MacroHistory};
mod cache;
mod index;
#[cfg(test)]
mod index_tests;
pub mod latex;
mod links;
mod math_blocks;
mod metadata;
mod parser;
mod search;
mod source;
mod tables;
pub use source::DocumentSource;
pub use tables::TableColumn;
pub mod selection;

use std::{ops::Range, path::Path, sync::Arc};

pub use cache::{PARSED_CACHE_BYTES, PageCache, parsed_bytes};
pub use index::{
    BlockEntry, BlockType, DocumentIndex, INDEX_BUDGET, PAGE_BYTES, PARSE_WINDOW_BYTES, Page,
};
pub use links::{LinkTarget, resolve_link};
pub use metadata::MetadataFormat;
pub use parser::{ParseSummary, parse, parse_stream};
pub use search::{RenderedMatch, find_rendered};

/// Bounds the work needed to lay out any one virtualized item.
pub const BLOCK_TEXT_LIMIT: usize = 16 * 1024;
/// Complete diagram fences stay together up to this line budget.
pub const DIAGRAM_LINE_LIMIT: usize = 1024;

pub fn is_markdown(path: &Path) -> bool {
    path.extension().and_then(|s| s.to_str()).is_some_and(|s| {
        matches!(
            s.to_ascii_lowercase().as_str(),
            "md" | "markdown" | "mdown" | "mkd" | "mdx"
        )
    })
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct InlineStyle {
    pub strong: bool,
    pub emphasis: bool,
    pub strike: bool,
    pub code: bool,
    pub dim: bool,
    pub math: bool,
    pub mark: bool,
    /// -1 for subscript, 1 for superscript.
    pub script: i8,
    pub link: Option<Arc<str>>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Span {
    /// UTF-8 byte range in the block's rendered text.
    pub range: Range<usize>,
    /// Original Markdown bytes, including any inline delimiters.
    pub source: Range<usize>,
    pub style: InlineStyle,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Alignment {
    #[default]
    Left,
    Center,
    Right,
}

/// The only image presentation attributes accepted from HTML.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ImageAttributes {
    pub width: Option<u16>,
    pub height: Option<u16>,
    pub align: Alignment,
    pub dark: Option<String>,
    pub light: Option<String>,
    pub link: Option<Arc<str>>,
}

impl ImageAttributes {
    pub fn destination<'a>(&'a self, fallback: &'a str, dark: bool) -> &'a str {
        (if dark { &self.dark } else { &self.light })
            .as_deref()
            .unwrap_or(fallback)
    }
    pub fn retained_bytes(&self) -> usize {
        size_of::<Self>()
            + self.dark.as_ref().map_or(0, String::capacity)
            + self.light.as_ref().map_or(0, String::capacity)
            + self.link.as_ref().map_or(0, |link| link.len() + 32)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BlockKind {
    Paragraph,
    Heading {
        level: u8,
        id: String,
    },
    Code {
        language: String,
        attributes: String,
        first: bool,
    },
    Math,
    /// A complete LaTeX picture. The original environment is kept for source and copy.
    Tikz,
    Rule,
    FrontMatter {
        format: MetadataFormat,
        error: Option<String>,
    },
    FrontMatterRow {
        section: usize,
        key: Range<usize>,
        value: Range<usize>,
    },
    FrontMatterSource {
        section: usize,
    },
    TableRow {
        header: bool,
        in_list: bool,
        cells: Vec<Range<usize>>,
        alignments: Arc<[Alignment]>,
    },
    Image {
        destination: String,
        title: String,
        attributes: Option<Box<ImageAttributes>>,
    },
    Details {
        open: bool,
    },
    Html,
}

impl BlockKind {
    /// Source offset of the header that owns this collapsible metadata row.
    pub fn metadata_section(&self) -> Option<usize> {
        match self {
            Self::FrontMatterRow { section, .. } | Self::FrontMatterSource { section } => {
                Some(*section)
            }
            _ => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Block {
    pub kind: BlockKind,
    pub source: Range<usize>,
    pub text: String,
    pub spans: Vec<Span>,
    pub indent: usize,
    pub marker: Option<String>,
    pub quote: Option<String>,
    /// This block continues the preceding block's quotation or abstract.
    pub quote_continued: bool,
    pub task: Option<bool>,
    pub alignment: Alignment,
    /// Absolute source offset of the enclosing details header.
    pub details: Option<usize>,
}

impl Block {
    pub fn new(kind: BlockKind, source: Range<usize>) -> Self {
        Self {
            kind,
            source,
            text: String::new(),
            spans: Vec::new(),
            indent: 0,
            marker: None,
            quote: None,
            quote_continued: false,
            task: None,
            alignment: Alignment::Left,
            details: None,
        }
    }

    /// Maps rendered text (including entities/escapes) back to its source.
    pub fn source_at(&self, byte: usize) -> usize {
        self.spans
            .iter()
            .find(|span| span.range.contains(&byte))
            .map_or(self.source.start, |span| {
                if span.range.len() == span.source.len() {
                    span.source.start + byte.saturating_sub(span.range.start)
                } else {
                    span.source.start
                }
            })
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Heading {
    pub text: String,
    pub id: String,
    pub level: u8,
    pub source: Range<usize>,
}

#[derive(Clone, Debug, Default)]
pub struct Document {
    pub blocks: Vec<Arc<Block>>,
    pub headings: Vec<Heading>,
    pub warnings: Vec<String>,
}

impl Document {
    pub fn block_at(&self, byte: usize) -> usize {
        self.blocks
            .partition_point(|block| block.source.start <= byte)
            .saturating_sub(1)
    }
    pub fn anchor(&self, id: &str) -> Option<usize> {
        self.headings
            .iter()
            .find(|h| h.id == id)
            .map(|h| h.source.start)
    }
}
