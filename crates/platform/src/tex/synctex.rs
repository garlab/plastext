//! The first PDF page showing each input, read from pdfTeX's SyncTeX output.
//! This is the forward-search subset PDF Preview needs to open an included
//! file where its content starts; the file is data, never executed.
use std::{
    collections::HashMap,
    fs::File,
    io::{BufRead, BufReader, Read},
    path::{Component, Path, PathBuf},
};

/// Larger files are ignored: the preview then opens at the first page.
const LIMIT: u64 = 128 * 1024 * 1024;

/// Maps inputs under `source` to the first page with content from them, keyed
/// by their path relative to `source`. Unreadable files yield an empty map.
pub(super) fn first_pages(synctex: &Path, source: &Path) -> HashMap<PathBuf, u32> {
    let mut pages = HashMap::new();
    let Ok(file) = File::open(synctex) else {
        return pages;
    };
    if file.metadata().is_ok_and(|meta| meta.len() > LIMIT) {
        return pages;
    }
    // Tags of inputs inside `source` that have not been seen on a page yet.
    let mut pending: HashMap<u32, PathBuf> = HashMap::new();
    let mut page = 0;
    for line in BufReader::new(file.take(LIMIT)).split(b'\n') {
        let Ok(line) = line else {
            break;
        };
        if let Some(input) = line.strip_prefix(b"Input:") {
            let Some((tag, path)) = split_tag(input, b':') else {
                continue;
            };
            let path = normalize(Path::new(&*String::from_utf8_lossy(path)));
            if let Ok(relative) = path.strip_prefix(source)
                && !pages.contains_key(relative)
            {
                pending.insert(tag, relative.to_owned());
            }
        } else if let Some(number) = line.strip_prefix(b"{") {
            page = parse(number).unwrap_or(page);
        } else if page > 0
            && !pending.is_empty()
            && let [
                b'[' | b'(' | b'h' | b'v' | b'x' | b'k' | b'g' | b'$',
                record @ ..,
            ] = &*line
            && let Some((tag, _)) = split_tag(record, b',')
            && let Some(path) = pending.remove(&tag)
        {
            pages.insert(path, page);
        }
    }
    pages
}

fn split_tag(line: &[u8], separator: u8) -> Option<(u32, &[u8])> {
    let end = line.iter().position(|&byte| byte == separator)?;
    Some((parse(&line[..end])?, &line[end + 1..]))
}

fn parse(digits: &[u8]) -> Option<u32> {
    std::str::from_utf8(digits).ok()?.trim().parse().ok()
}

/// SyncTeX joins TeX's working directory and the name it opened, as in
/// `/work/./chapter.tex`; resolve `.` and `..` without touching the disk.
fn normalize(path: &Path) -> PathBuf {
    let mut normal = PathBuf::new();
    for component in path.components() {
        match component {
            Component::CurDir => {}
            Component::ParentDir => {
                normal.pop();
            }
            other => normal.push(other),
        }
    }
    normal
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_the_first_page_with_content_from_each_project_input() {
        let dir = tempfile::tempdir().unwrap();
        let source = dir.path().join("source");
        let synctex = dir.path().join("main.synctex");
        let root = source.join("paper/./main.tex");
        let chapter = source.join("paper/sections/../chapter.tex");
        let appendix = source.join("shared/appendix.tex");
        std::fs::write(
            &synctex,
            format!(
                "SyncTeX Version:1\nInput:1:{}\nInput:2:/texmf/article.cls\nContent:\n\
                 {{1\n[1,4:0,0:1,1,0\n(2,9:0,0:1,1,0\n}}1\nInput:3:{}\n\
                 {{2\nh1,7:0,0:1,1,0\n}}2\n{{3\nk3,1:0,0:1\ng1,8:0,0\n}}3\n\
                 Input:4:{}\nInput:5:{}\n{{4\nx4,2:0,0\n}}4\n",
                root.display(),
                chapter.display(),
                appendix.display(),
                dir.path().join("outside.tex").display(),
            ),
        )
        .unwrap();
        let pages = first_pages(&synctex, &source);
        assert_eq!(
            pages,
            HashMap::from([
                (PathBuf::from("paper/main.tex"), 1),
                (PathBuf::from("paper/chapter.tex"), 3),
                (PathBuf::from("shared/appendix.tex"), 4),
            ])
        );
        assert!(first_pages(&dir.path().join("missing"), &source).is_empty());
    }
}
