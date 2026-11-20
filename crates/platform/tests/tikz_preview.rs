//! Verify the app's worker dispatch and reading-view scale.
use plastext_platform::tikz;
use std::sync::atomic::AtomicBool;

fn main() {
    if std::env::args().nth(1).as_deref() == Some(tikz::WORKER_ARGUMENT) {
        tikz::worker_main().unwrap();
        return;
    }
    let cancel = AtomicBool::new(false);
    let source =
        r"\begin{tikzpicture}\node {$8$} child {node {$16$}} child[missing];\end{tikzpicture}";
    let result = tikz::render(source, None, &cancel);
    if cfg!(target_os = "macos") {
        let image = result.unwrap();
        assert_eq!(image.width, 2 * image.original_width);
        assert_eq!(image.height, 2 * image.original_height);
    } else {
        assert_eq!(result.unwrap_err().kind(), std::io::ErrorKind::Unsupported);
    }
}
