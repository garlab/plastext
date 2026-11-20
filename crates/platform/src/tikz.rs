//! Plastext requests a 2× raster for each figure in the reading view.
pub use document_graphics::tikz::{DarkPalette, WORKER_ARGUMENT, worker_main};
use document_graphics::{Raster, RasterOptions};
use std::{io, sync::atomic::AtomicBool, time::Duration};

pub fn render(source: &str, dark: Option<DarkPalette>, cancel: &AtomicBool) -> io::Result<Raster> {
    document_graphics::tikz::render(
        source,
        dark,
        RasterOptions::scaled(2.),
        Duration::from_secs(5),
        cancel,
    )
}
