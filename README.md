# plastext

A fast, native, read-first viewer and light editor for code, Markdown and assets
on macOS. It's built for people who write code through LLM agents in the terminal
and mostly need to read, review and tweak it.

## What it opens

- **Code and text**, with syntax highlighting, folding, an outline, go to symbol,
  search and a hex view. Plain text, code and Markdown source can be
  [edited and saved](docs/editing.md).
- **Markdown** in a virtualized native preview: headings, links, code fences,
  front matter tables, [Mermaid diagrams](docs/mermaid.md), math rendered
  natively (KaTeX through [katex-native](https://crates.io/crates/katex-native)),
  and find in the rendered text.
- **Images** with bounded large-image tiles, AVIF/HEIC, animated GIF/WebP and an
  SVG source mode; see [image previews](docs/images.md).
- **CSV/TSV** in paged tables.
- **Go and chess records**: [SGF](docs/sgf.md) and [PGN/FEN](docs/chess.md)
  open as interactive boards with move and variation navigation.
- **PDF** in an isolated, tiled preview with a Binary toggle. **TeX** offers
  editable Source, native Rendered mode with live unsaved updates, and PDF Preview
  through an installed pdfLaTeX; see [TeX modes](docs/latex-reading.md).

Status: editing (milestone M3) is in progress, and Git review follows in M4. See
[M3 progress](docs/m3-progress.md), [M2 progress and limits](docs/m2-progress.md),
and the [specification](docs/specs.md).

## Install

You need macOS on Apple Silicon and a stable Rust toolchain (1.99 or later). The
Xcode Command Line Tools are enough; full Xcode isn't required. From a checkout,
install the app and its launcher together:

```sh
cargo install --path crates/app --locked
cargo install --path crates/cli --locked
plastext .   # open the current folder
```

`plastext` hands its arguments to the running app, or starts the `plastext-app`
binary next to it, so keep the two in the same directory (`~/.cargo/bin` by
default). Without a path, the welcome screen offers Open Folder, Open File and
recent folders. To update, run both install commands again and relaunch the app.
See [local development](docs/local-development.md) for running a development
build alongside the installed app.

## Using plastext

| Keys | Action |
|---|---|
| `⌘P` / `⌃G` | Quick Open (`path:line` works) / go to line |
| `⇧⌘P` | Command palette: every command and its shortcut |
| `⇧⌘O` / `o` | Go to symbol / toggle the outline panel |
| Gutter chevrons or `⌘⌥[` | Toggle the fold on the selected line, or the top visible line without a selection |
| `⌘K ⌘0` / `⌘K ⌘J` | Fold all top-level blocks / unfold all |
| `⌘F` or `/`, then `n` / `N` | Find in file, next / previous match |
| `⇧⌘F` / `⇧⌘E` | Search the project / show files |
| `j` `k`, `space` `⇧space`, `g` `G` | Scroll by line, by page, to top / bottom |
| `⌃-` / `⌃⇧-` (or `⌘[` / `⌘]`) | Go back / forward |
| `⌘D` / `⇧⌘D` | Split right / down |
| `⌘C`, `⌘A`, `⌘W` | Copy, select all, close tab |
| `⇧⌘V` in Markdown | Toggle rendered preview / source, preserving source position |
| `⇧⌘V` in SGF/chess | Toggle board preview / source |
| `↑` / `↓`, `Home` / `End` in SGF/chess | Previous / next node, start / end of selected line |
| `←` / `→` in SGF/chess | Cycle variations at the same tree depth |
| `⌘↑` / `⌘↓` in SGF/chess | Previous / next fork (or start / end) |
| `⇧⌘V` in PDF | Toggle Preview / Binary, preserving each position |
| `⇧⌘V` in TeX | Toggle Source / selected reading mode (Rendered or PDF Preview) |
| `⌘R` in TeX | Retry preview and reload advanced TeX settings |
| `←` / `→`, `Home` / `End` in PDF preview | Previous / next page, first / last page |
| `⌃G` in PDF preview | Jump to a page number |
| `⌘R` in PDF preview | Reload the file from disk |
| `⌘+` / `⌘-` / `⌘0` | Zoom documents in / out / reset (50–200%); `⌘=` also zooms in |

**Edit from a preview.** Double-click rendered Markdown or TeX text to switch
that pane to Source and put the caret where you clicked. Option-double-click
selects a word or formula for copying. In an included TeX passage, the caret
lands on the include command in the root document.

**Save recovery.** If a failed write leaves a backup, choose **Save Recovery
Copy…** to export the pre-save bytes under a new name. Your current edits stay
open. See [recovery copies](docs/m3-saving.md#recovery-copies).

**Files and tabs.** Single-click a file in the navigation pane to open a
temporary preview tab, shown with an italic title; clicking another file reuses
it. Double-click the file or its tab to keep it open; each split pane has its own
preview tab. Files opened through Quick Open, search results or the command line
stay open.

Drag a tab along its tab bar to reorder it or onto another split's tab bar to
move it there. The line marks the insertion point. Hold near either end to
scroll, or press Escape to cancel. Moving a preview keeps it open. If the other
pane already shows the same file in a tab, both tabs stay in place.

Right-click a project file's tab and choose **Show in Files Pane** to expand
its folders, scroll to the file and focus it without switching tabs. Right-click
a folder or file in the Files pane and choose **Show in Finder** on macOS,
**Show in File Explorer** on Windows or **Show in File Manager** on Linux.
For a folder, this opens its contents. For a file, it selects the file in its
containing folder.

The tab menu also offers **Close Others**, **Close Right**, **Close Left**
or **Close Saved Files**, which apply to that pane; the first three keep the
clicked tab open, and Close Saved Files keeps untitled drafts, modified files and
files with unresolved disk changes. Right-click a file or folder for **Copy Path**
or **Copy Relative Path**. Drag the divider beside the Files/Search pane or
between split panes to resize them.

Reopening a folder restores its [tabs, pane layout and expanded
folders](docs/folder-sessions.md). Collapsed folders stay closed. Expand one
and the folders inside it open as you left them.

**View > Synchronize Scrolling** links panes showing the same file, including
Markdown Source/Preview and TeX Source/Rendered. It starts off; the **Sync Scroll**
status bar button also toggles it. Carets and selections remain independent.

**Git status** colors files and folders in the tree and filenames in tabs: green
for staged changes, amber for unstaged changes, purple for both, and red for
conflicts. Untracked files stay neutral until staged, and status refreshes in the
background. See [Git status](docs/git-status.md).

**Project search** has **Aa** (Match Case), **ab** (Match Whole Word) and
**`.*`** (Regular Expression) toggles; case matching is off by default. Results
are grouped by folder and filename, with matches in line order. **File filters**
adds include/exclude globs, and **Show more** continues after each 10,000
matching lines. See [project search](docs/search.md).

**Quick Open** boosts recent files, then other files by fuzzy relevance. It
streams the best 256 results; type more to narrow a broad query.

**Folding** uses tree-sitter when a full parse is available, including
unindented blocks and multiline comments and literals, and falls back to
indentation otherwise. Large files color a 64 KiB prefix first, then the full
file in the background. HTML highlights JavaScript in `<script>` (including
modules and JSON data) and CSS in `<style>`. Probl files (`.probl`) and `probl`
code fences share syntax colors for declarations, dice, temporal values and
interpolated strings. Probl blocks and collections support structural folds;
large files retain line-local coloring. Fence labels are case-insensitive.

**TeX** opens in **Rendered** mode without a TeX installation. Split with `⌘D`
or `⇧⌘D` and choose **Source** in either pane: unsaved edits update the rendered
pane after a short debounce. Save explicitly with `⌘S`. **PDF Preview** retains
the installed pdfLaTeX workflow for exact typesetting of saved files, including
root/input discovery and **Settings…** overrides. See [native rendering and its
limits](docs/latex-reading.md) and [PDF setup](docs/pdf-and-tex-preview.md#local-tex-increment).

## Configuration

Settings are read from `~/.config/plastext/config.toml` (spec §5.10). Markdown
typography applies after a restart:

```toml
[markdown]
prose_font = "system" # or an installed family, e.g. "Georgia"
max_width = "80ch"   # zero-glyph widths in the prose font; "720px" also works
mermaid = true      # false keeps diagram fences as source
```

Code and inline code use `editor.font` independently of the prose font.

To import a local VS Code JSON or JSONC color theme, add its path and restart:

```toml
[theme.dark]
import = "themes/my-dark-theme.json" # relative to config.toml; absolute paths also work

[theme.dark.syntax]
comment = "#8b949e"                 # explicit TOML colors override imported ones
```

The same setting works under `[theme.light]`. Imports support comments, trailing
commas, relative `include` files, RGB/RGBA colors and common TextMate token
scopes. Unsupported workbench colors, contextual token selectors, semantic token
styles and font styles are ignored; standalone `.tmTheme` files and extension
packages are not imported.

The file tree shows file-type icons. Use `⇧⌘P` → **File Icon Theme** to choose
Material, None, or an imported VS Code icon theme such as Seti; see
[icon themes](docs/icon-themes.md).

## Contributing

See [CONTRIBUTING.md](CONTRIBUTING.md) for building from a checkout, the checks
and benchmarks, and the workspace layout.

## License

Licensed under either of [Apache License, Version 2.0](LICENSE-APACHE) or [MIT license](LICENSE-MIT), at your option.

File icons are from [Material Icon Theme](https://github.com/material-extensions/vscode-material-icon-theme) under its MIT licence. Their copyright and licence are retained in [Third-party notices](THIRD_PARTY_NOTICES.md), also available with `plastext --notices`.

Unless you explicitly state otherwise, any contribution intentionally submitted for inclusion in plastext by you, as defined in the Apache-2.0 license, shall be dual licensed as above, without any additional terms or conditions.
