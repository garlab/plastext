//! Turning a row's bytes into the text shown on screen.

use std::{ops::Range, sync::Arc};

use gpui::{Pixels, ShapedLine, px};
use plastext_syntax::Highlight;

/// The on-screen part of a row.
#[derive(Debug, PartialEq)]
pub(crate) struct VisibleText {
    pub text: String,
    /// Consecutive runs covering `text`: a length in bytes of `text` and its highlight.
    pub runs: Vec<(usize, Option<Highlight>)>,
    /// The row's full width in columns.
    pub width: usize,
}

/// The `columns` of a row's text, with tabs expanded and control characters
/// made visible. `spans` are sorted highlights, with offsets into `bytes`.
///
/// Columns count displayed scalars and expanded tab spaces. Their pixel
/// positions come from the shaped text, including glyphs from fallback fonts.
pub(crate) fn visible_text(
    bytes: &[u8],
    tab_size: usize,
    columns: Range<usize>,
    spans: &[(Range<usize>, Highlight)],
) -> VisibleText {
    visible_text_with_whitespace(bytes, tab_size, columns, spans, false)
}
pub(crate) fn visible_text_with_whitespace(
    bytes: &[u8],
    tab_size: usize,
    columns: Range<usize>,
    spans: &[(Range<usize>, Highlight)],
    whitespace: bool,
) -> VisibleText {
    let tab_size = tab_size.max(1);
    let mut visible = VisibleText {
        text: String::new(),
        runs: Vec::new(),
        width: 0,
    };
    let mut spans = spans.iter().peekable();
    let mut push = |ch: char, offset: usize, visible: &mut VisibleText| {
        let (shown, width) = match ch {
            '\t' => (
                if whitespace { '→' } else { ' ' },
                tab_size - visible.width % tab_size,
            ),
            ' ' if whitespace => ('·', 1),
            '\u{7f}' => ('\u{2421}', 1),
            ch if (ch as u32) < 0x20 => {
                (char::from_u32(0x2400 + ch as u32).unwrap_or('\u{fffd}'), 1)
            }
            ch if ch.is_control() => ('\u{fffd}', 1),
            ch => (ch, 1),
        };
        let shown_columns = (visible.width..visible.width + width)
            .filter(|column| columns.contains(column))
            .count();
        visible.width += width;
        if shown_columns == 0 {
            return;
        }
        while spans.next_if(|(span, _)| span.end <= offset).is_some() {}
        let highlight = spans
            .peek()
            .filter(|(span, _)| span.contains(&offset))
            .map(|(_, highlight)| *highlight);
        let highlight = if whitespace && matches!(ch, ' ' | '\t') {
            Some(Highlight::Comment)
        } else {
            highlight
        };
        let before = visible.text.len();
        for i in 0..shown_columns {
            visible.text.push(if whitespace && ch == '\t' && i > 0 {
                ' '
            } else {
                shown
            });
        }
        let len = visible.text.len() - before;
        match visible.runs.last_mut() {
            Some((run_len, run_highlight)) if *run_highlight == highlight => *run_len += len,
            _ => visible.runs.push((len, highlight)),
        }
    };

    let mut offset = 0;
    for chunk in bytes.utf8_chunks() {
        for (i, ch) in chunk.valid().char_indices() {
            push(ch, offset + i, &mut visible);
        }
        offset += chunk.valid().len();
        if !chunk.invalid().is_empty() {
            push('\u{fffd}', offset, &mut visible);
            offset += chunk.invalid().len();
        }
    }
    visible
}

/// Pixel positions of the column boundaries in the shaped horizontal slice.
/// Offscreen columns use the same nominal advance as horizontal scrolling.
#[derive(Clone)]
pub(super) struct RowGeometry {
    first: usize,
    advance: Pixels,
    stops: Arc<[Pixels]>,
}

impl RowGeometry {
    pub fn new(line: Option<&ShapedLine>, first: usize, advance: Pixels) -> Self {
        let stops = line.map_or_else(Arc::default, |line| {
            let mut glyphs = line.runs.iter().flat_map(|run| &run.glyphs).peekable();
            // Equivalent to x_for_index at each displayed scalar boundary, in
            // one pass. Several boundaries can share a shaped cluster's edge.
            line.text
                .char_indices()
                .map(|(byte, _)| {
                    while glyphs.next_if(|glyph| glyph.index < byte).is_some() {}
                    glyphs.peek().map_or(line.width, |glyph| glyph.position.x)
                })
                .chain([line.width])
                .collect()
        });
        Self {
            first,
            advance,
            stops,
        }
    }

    pub fn x(&self, column: usize) -> Pixels {
        let Some(local) = column.checked_sub(self.first) else {
            return -self.advance * (self.first - column) as f32;
        };
        self.stops.get(local).copied().unwrap_or_else(|| {
            let end = self.stops.len().saturating_sub(1);
            self.stops.last().copied().unwrap_or_default() + self.advance * (local - end) as f32
        })
    }

    /// Fractional logical column, counting a tab's expanded spaces separately.
    pub fn column(&self, x: Pixels) -> f32 {
        let end = self.stops.len().saturating_sub(1);
        let width = self.stops.last().copied().unwrap_or_default();
        let local = if x < px(0.) {
            x / self.advance
        } else if x >= width {
            end as f32 + (x - width) / self.advance
        } else {
            let right = self.stops.partition_point(|stop| *stop <= x);
            if right == 0 {
                0.
            } else {
                let left = right - 1;
                left as f32 + (x - self.stops[left]) / (self.stops[right] - self.stops[left])
            }
        };
        (self.first as f32 + local).max(0.)
    }
}

/// Each character of a row with its byte offset, starting column and width
/// in columns. Invalid UTF-8 shows as one replacement character per run.
fn characters(
    bytes: &[u8],
    tab_size: usize,
) -> impl Iterator<Item = (usize, usize, usize, usize)> + '_ {
    let tab_size = tab_size.max(1);
    let mut offset = 0;
    bytes
        .utf8_chunks()
        .flat_map(move |chunk| {
            let start = offset;
            offset += chunk.valid().len() + chunk.invalid().len();
            let invalid = (!chunk.invalid().is_empty()).then(|| {
                (
                    start + chunk.valid().len(),
                    '\u{fffd}',
                    chunk.invalid().len(),
                )
            });
            chunk
                .valid()
                .char_indices()
                .map(move |(i, ch)| (start + i, ch, ch.len_utf8()))
                .chain(invalid)
        })
        .scan(0, move |column, (offset, ch, len)| {
            let width = if ch == '\t' {
                tab_size - *column % tab_size
            } else {
                1
            };
            let character = (offset, len, *column, width);
            *column += width;
            Some(character)
        })
}

/// The column where the character at byte `offset` of a row starts, or the
/// row's width if `offset` is at or past its end.
pub(crate) fn column_at(bytes: &[u8], tab_size: usize, offset: usize) -> usize {
    let mut width = 0;
    for (start, _, column, char_width) in characters(bytes, tab_size) {
        if start >= offset {
            return column;
        }
        width = column + char_width;
    }
    width
}

/// The source character boundary nearest to a (possibly fractional) display column.
pub(crate) fn offset_at(bytes: &[u8], tab_size: usize, column: f32) -> usize {
    for (offset, len, start, width) in characters(bytes, tab_size) {
        if column < (start + width) as f32 {
            return if column - start as f32 <= width as f32 / 2. {
                offset
            } else {
                offset + len
            };
        }
    }
    bytes.len()
}

/// The word, run of spaces or single symbol around byte `offset` of a row.
pub(crate) fn word_at(bytes: &[u8], offset: usize) -> std::ops::Range<usize> {
    #[derive(PartialEq)]
    enum Class {
        Word,
        Space,
        Other,
    }
    let class = |ch: char| {
        if ch.is_alphanumeric() || ch == '_' {
            Class::Word
        } else if ch.is_whitespace() {
            Class::Space
        } else {
            Class::Other
        }
    };
    let text = String::from_utf8_lossy(bytes);
    if text.len() != bytes.len() || offset >= bytes.len() {
        // Invalid UTF-8 would shift offsets; fall back to a single byte.
        return offset.min(bytes.len())..(offset + 1).min(bytes.len());
    }
    let Some(ch) = text[offset..].chars().next() else {
        return offset..offset;
    };
    let target = class(ch);
    if target == Class::Other {
        return offset..offset + ch.len_utf8();
    }
    let start = text[..offset]
        .char_indices()
        .rev()
        .take_while(|&(_, ch)| class(ch) == target)
        .last()
        .map_or(offset, |(i, _)| i);
    let end = text[offset..]
        .char_indices()
        .find(|&(_, ch)| class(ch) != target)
        .map_or(text.len(), |(i, _)| offset + i);
    start..end
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn whitespace_markers_keep_utf8_run_boundaries_and_columns() {
        let shown = visible_text_with_whitespace("α \tx".as_bytes(), 4, 0..20, &[], true);
        assert_eq!(shown.text, "α·→ x");
        assert_eq!(shown.width, 5);
        let mut at = 0;
        for (len, _) in shown.runs {
            at += len;
            assert!(shown.text.is_char_boundary(at));
        }
        assert_eq!(at, shown.text.len());
    }

    #[test]
    fn maps_between_offsets_and_columns() {
        let row = "a\tbé c".as_bytes();
        // a:0, tab:1..4, b:4, é:5 (2 bytes), space:6, c:7
        assert_eq!(column_at(row, 4, 0), 0);
        assert_eq!(column_at(row, 4, 2), 4);
        assert_eq!(column_at(row, 4, 3), 5);
        assert_eq!(column_at(row, 4, 6), 7);
        assert_eq!(column_at(row, 4, 99), 8);
        assert_eq!(offset_at(row, 4, 0.), 0);
        assert_eq!(offset_at(row, 4, 2.4), 1, "nearer the tab's start");
        assert_eq!(offset_at(row, 4, 2.6), 2, "nearer the tab's end");
        assert_eq!(offset_at(row, 4, 6.), 5);
        assert_eq!(offset_at(row, 4, 50.), row.len());

        let row = b"a\xf0\x9f\tZ";
        assert_eq!(visible_text(row, 4, 0..8, &[]).text, "a�  Z");
        assert_eq!(column_at(row, 4, 3), 2);
        assert_eq!(offset_at(row, 4, 2.), 3);
        assert_eq!(column_at(row, 4, 4), 4);
    }

    #[test]
    fn finds_words_spaces_and_symbols() {
        let row = b"let foo_bar = x;  ";
        assert_eq!(word_at(row, 5), 4..11);
        assert_eq!(word_at(row, 12), 12..13);
        assert_eq!(word_at(row, 16), 16..18);
        assert_eq!(word_at(row, 0), 0..3);
        assert_eq!(word_at(row, 99), 18..18);
    }

    fn text(bytes: &[u8], columns: Range<usize>) -> (String, usize) {
        let visible = visible_text(bytes, 4, columns, &[]);
        (visible.text, visible.width)
    }

    #[test]
    fn expands_tabs_and_shows_control_characters() {
        assert_eq!(text(b"a\tb", 0..80), ("a   b".to_owned(), 5));
        assert_eq!(
            text(b"\x00x\x7f", 0..80),
            ("\u{2400}x\u{2421}".to_owned(), 3)
        );
        assert_eq!(text("é\u{fffd}".as_bytes(), 0..80).1, 2);
        assert_eq!(text(b"\xffz", 0..80), ("\u{fffd}z".to_owned(), 2));
    }

    #[test]
    fn keeps_only_the_visible_columns() {
        assert_eq!(text(b"0123456789", 3..7), ("3456".to_owned(), 10));
        assert_eq!(text(b"\tab", 2..5), ("  a".to_owned(), 6));
        assert_eq!(text(b"short", 10..15), (String::new(), 5));
    }

    #[test]
    fn splits_text_into_highlighted_runs() {
        use Highlight::*;
        let spans = [(0..2, Keyword), (3..7, Function)];
        let visible = visible_text(b"fn main()", 4, 0..80, &spans);
        assert_eq!(visible.text, "fn main()");
        assert_eq!(
            visible.runs,
            [
                (2, Some(Keyword)),
                (1, None),
                (4, Some(Function)),
                (2, None)
            ]
        );

        // Runs follow the visible columns, in bytes of the shown text.
        let visible = visible_text(
            "fn é\tx".as_bytes(),
            4,
            1..6,
            &[(0..2, Keyword), (3..5, String)],
        );
        assert_eq!(visible.text, "n é  ");
        assert_eq!(
            visible.runs,
            [(1, Some(Keyword)), (1, None), (2, Some(String)), (2, None)]
        );
    }
}
