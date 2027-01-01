//! Native browser reader plugin for comics, EPUB ebooks, PDFs and images.
//!
//! Reads CBZ and EPUB archives over HTTP `Range` requests against short-lived
//! asset grant URLs (fetching only the central directory and the active
//! page/chapter), renders PDFs page by page with the vendored PDF.js, and
//! syncs reading progress.

use async_trait::async_trait;
use palantarr_sdk::{
    Doc, FrontendViewRef, KeepRules, Manifest, PremadeFrontend, Viewer, ViewerOpen, ViewerVerb, content_types,
    runtime::{Plugin, UiFile},
};

const ID: &str = "palantarr-reader";
const READER_JS: &str = include_str!("../ui/reader.js");
const BOOK_JS: &str = include_str!("../ui/book.js");
const PDF_JS: &str = include_str!("../vendor/pdfjs/pdf.min.mjs");
const PDF_WORKER_JS: &str = include_str!("../vendor/pdfjs/pdf.worker.min.mjs");
const DOC_OPERATING: &str = include_str!("../docs/operating.md");
const DOC_README: &str = include_str!("../docs/README.md");

#[derive(Clone, Default)]
pub struct PalantarrReader;

#[async_trait]
impl Plugin for PalantarrReader {
    fn manifest(&self) -> Manifest {
        let ui = ViewerOpen::Component { module: "reader.js".into(), element: "palantarr-reader".into() };
        Manifest {
            id: ID.into(),
            on_devices: palantarr_sdk::OnDevices::Always,
            name: "Reader".into(),
            version: env!("CARGO_PKG_VERSION").into(),
            viewers: vec![
                Viewer::new(
                    "comic",
                    "Palantarr Reader (Comic)",
                    ViewerVerb::Read,
                    [content_types::CBZ, content_types::CBR],
                    ui.clone(),
                ),
                Viewer::new("epub", "Palantarr Reader (EPUB)", ViewerVerb::Read, [content_types::EPUB], ui.clone()),
                Viewer::new("pdf", "Palantarr Reader (PDF)", ViewerVerb::Read, [content_types::PDF], ui.clone()),
                Viewer::new("images", "Palantarr Reader (Images)", ViewerVerb::Read, ["image/*"], ui),
            ],
            frontends: vec![reading()],
            docs: vec![
                Doc::operating(
                    "Reader",
                    "Range-based CBZ comic reader, EPUB chapter reader, PDF viewer, and image gallery.",
                ),
                Doc::administering("Reader", "Native browser reader plugin for CBZ, CBR, EPUB, PDF, and image sets."),
            ],
            ..Default::default()
        }
    }

    fn ui_file(&self, path: &str) -> Option<UiFile> {
        match path {
            "reader.js" => Some(UiFile::module(READER_JS)),
            "book.js" => Some(UiFile::module(BOOK_JS)),
            "zip.js" => Some(UiFile::module(palantarr_zip_js::ZIP_JS)),
            "pdf.js" => Some(UiFile::module(PDF_JS)),
            "pdf.worker.js" => Some(UiFile::module(PDF_WORKER_JS)),
            _ => None,
        }
    }

    fn doc_file(&self, path: &str) -> Option<UiFile> {
        match path {
            "operating.md" => Some(UiFile::markdown(DOC_OPERATING)),
            "README.md" => Some(UiFile::markdown(DOC_README)),
            _ => None,
        }
    }
}

/// The ready-made frontend of books and audiobooks alone: what its user
/// asked for is on their device when it arrives.
fn reading() -> PremadeFrontend {
    PremadeFrontend {
        id: "reading".into(),
        name: "Reading".into(),
        description: Some(
            "Books and audiobooks and nothing else, for someone who only reads and listens. \
             A device that keeps a copy starts by keeping what they asked for."
                .into(),
        ),
        default_slug: "reading".into(),
        views: vec![FrontendViewRef { plugin: "library".into(), view: "library".into() }],
        allow_search: true,
        hide_sidebar: true,
        media_types: vec!["book".into(), "audiobook".into()],
        keep: Some(KeepRules { requested: true, unmetered_only: true, ..Default::default() }),
        ..Default::default()
    }
}

#[cfg(target_arch = "wasm32")]
palantarr_sdk::export_wasm!(PalantarrReader, PalantarrReader);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn manifest_declares_comic_epub_pdf_and_image_read_viewers_and_serves_ui() {
        let plugin = PalantarrReader;
        let m = plugin.manifest();
        assert_eq!(m.id, "palantarr-reader");
        assert_eq!(m.viewers.len(), 4);
        assert!(m.viewers.iter().all(|v| v.verb == ViewerVerb::Read));
        assert!(plugin.ui_file("reader.js").is_some());
        assert!(plugin.ui_file("book.js").is_some());
        assert_eq!(plugin.ui_file("zip.js").map(|f| f.body), Some(palantarr_zip_js::ZIP_JS.as_bytes().into()));
        assert!(plugin.doc_file("README.md").is_some());
    }

    #[test]
    fn its_ready_made_frontend_is_of_what_is_read_and_listened_to() {
        let m = PalantarrReader.manifest();
        assert_eq!(m.problems(), Vec::<String>::new());
        assert_eq!(m.frontends[0].media_types, ["book", "audiobook"]);
        assert!(m.frontends[0].keep.as_ref().is_some_and(KeepRules::any));
    }

    #[test]
    fn each_viewer_accepts_what_the_sdk_names_its_formats() {
        let accepts = |id: &str| {
            PalantarrReader.manifest().viewers.into_iter().find(|v| v.id == id).map(|v| v.accepts).unwrap_or_default()
        };
        let of = |exts: &[&str]| exts.iter().filter_map(|e| palantarr_sdk::content_type_of(e)).collect::<Vec<_>>();
        assert_eq!(accepts("comic"), of(&["cbz", "cbr"]));
        assert_eq!(accepts("epub"), of(&["epub"]));
        assert_eq!(accepts("pdf"), of(&["pdf"]));
    }
}
