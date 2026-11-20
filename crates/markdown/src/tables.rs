use crate::{Block, BlockKind};
use std::ops::Range;
use unicode_width::UnicodeWidthStr;

/// Width hints in Unicode display columns, independent of the reader's font and zoom.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TableColumn {
    pub longest_word: u16,
    pub longest_line: u16,
}

#[derive(Debug)]
struct Table {
    rows: Range<usize>,
    columns: Range<usize>,
}

/// One set of widths per table, shared by its rows even across parsed pages.
#[derive(Default, Debug)]
pub(crate) struct Tables {
    tables: Vec<Table>,
    columns: Vec<TableColumn>,
}

impl Tables {
    pub fn collect(&mut self, row: usize, block: &Block) {
        let BlockKind::TableRow { header, cells, .. } = &block.kind else {
            return;
        };
        if *header || self.tables.last().is_none_or(|table| table.rows.end != row) {
            let start = self.columns.len();
            self.tables.push(Table {
                rows: row..row,
                columns: start..start,
            });
        }
        let table = self.tables.last_mut().unwrap();
        table.rows.end = row + 1;
        if cells.len() > table.columns.len() {
            table.columns.end = table.columns.start + cells.len();
            self.columns
                .resize(table.columns.end, TableColumn::default());
        }
        for (column, cell) in self.columns[table.columns.clone()].iter_mut().zip(cells) {
            let text = &block.text[cell.clone()];
            let word = text
                .split_whitespace()
                .map(UnicodeWidthStr::width)
                .max()
                .unwrap_or(0);
            let line = text.lines().map(UnicodeWidthStr::width).max().unwrap_or(0);
            column.longest_word = column
                .longest_word
                .max(u16::try_from(word).unwrap_or(u16::MAX));
            column.longest_line = column
                .longest_line
                .max(u16::try_from(line).unwrap_or(u16::MAX));
        }
    }

    pub fn columns(&self, row: usize) -> Option<&[TableColumn]> {
        let i = self.tables.partition_point(|t| t.rows.end <= row);
        let table = self.tables.get(i).filter(|t| t.rows.contains(&row))?;
        Some(&self.columns[table.columns.clone()])
    }

    pub fn retained_bytes(&self) -> usize {
        self.tables.capacity() * size_of::<Table>()
            + self.columns.capacity() * size_of::<TableColumn>()
    }
}
