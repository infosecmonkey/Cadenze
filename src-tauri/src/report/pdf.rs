//! Renders PDFs with Typst: the minutes (`minutes.typ`) and the action items
//! (`action_items.typ`). Each template is compiled against one virtual file,
//! `/data.json`, holding its serialized content.

use std::sync::OnceLock;

use typst::diag::{FileError, FileResult, Severity};
use typst::foundations::{Bytes, Datetime};
use typst::syntax::{FileId, RootedPath, Source, VirtualPath, VirtualRoot};
use typst::text::{Font, FontBook};
use typst::utils::LazyHash;
use typst::{Library, LibraryExt, World};
use typst_kit::fonts::{self, FontStore};
use typst_layout::PagedDocument;

use serde::Serialize;

use crate::error::{AppError, AppResult};
use crate::report::action_items::Sheet;
use crate::report::minutes::Minutes;

const MINUTES: &str = include_str!("minutes.typ");
const ACTION_ITEMS: &str = include_str!("action_items.typ");

/// Bundled fonts plus the system's, scanned once per process (it takes a
/// moment and fonts don't change while the app runs).
fn font_store() -> &'static FontStore {
    static FONTS: OnceLock<FontStore> = OnceLock::new();
    FONTS.get_or_init(|| {
        let mut store = FontStore::new();
        store.extend(fonts::embedded());
        store.extend(fonts::system());
        store
    })
}

fn file_id(path: &str) -> FileId {
    FileId::new(RootedPath::new(
        VirtualRoot::Project,
        VirtualPath::new(path).expect("static path"),
    ))
}

struct MinutesWorld {
    library: LazyHash<Library>,
    fonts: &'static FontStore,
    main: Source,
    data_id: FileId,
    data: Bytes,
    logo_id: FileId,
    today: Option<Datetime>,
}

/// The Cadenze logo for the minutes header (1200 px wide; sharp at
/// the size it prints).
const LOGO: &[u8] = include_bytes!("../../assets/logo.png");

impl World for MinutesWorld {
    fn library(&self) -> &LazyHash<Library> {
        &self.library
    }

    fn book(&self) -> &LazyHash<FontBook> {
        self.fonts.book()
    }

    fn main(&self) -> FileId {
        self.main.id()
    }

    fn source(&self, id: FileId) -> FileResult<Source> {
        if id == self.main.id() {
            Ok(self.main.clone())
        } else {
            Err(FileError::NotSource)
        }
    }

    fn file(&self, id: FileId) -> FileResult<Bytes> {
        if id == self.data_id {
            Ok(self.data.clone())
        } else if id == self.logo_id {
            Ok(Bytes::new(LOGO))
        } else {
            Err(FileError::AccessDenied)
        }
    }

    fn font(&self, index: usize) -> Option<Font> {
        self.fonts.font(index)
    }

    fn today(&self, _offset: Option<typst::foundations::Duration>) -> Option<Datetime> {
        self.today
    }
}

pub fn render(minutes: &Minutes) -> AppResult<Vec<u8>> {
    render_template("/minutes.typ", MINUTES, minutes, "minutes")
}

pub fn render_action_items(sheet: &Sheet) -> AppResult<Vec<u8>> {
    render_template("/action_items.typ", ACTION_ITEMS, sheet, "action items")
}

fn render_template(
    path: &str,
    template: &str,
    content: &impl Serialize,
    what: &str,
) -> AppResult<Vec<u8>> {
    let data = serde_json::to_vec(content).map_err(|e| AppError::Validation(e.to_string()))?;
    let now = chrono::Local::now().date_naive();
    use chrono::Datelike;
    let world = MinutesWorld {
        library: LazyHash::new(Library::builder().build()),
        fonts: font_store(),
        main: Source::new(file_id(path), template.to_string()),
        data_id: file_id("/data.json"),
        data: Bytes::new(data),
        logo_id: file_id("/logo.png"),
        today: Datetime::from_ymd(now.year(), now.month() as u8, now.day() as u8),
    };
    let document = typst::compile::<PagedDocument>(&world)
        .output
        .map_err(|errors| typst_error("lay out", what, errors.as_slice()))?;
    typst_pdf::pdf(&document, &typst_pdf::PdfOptions::default())
        .map_err(|errors| typst_error("write", what, errors.as_slice()))
}

fn typst_error(stage: &str, what: &str, errors: &[typst::diag::SourceDiagnostic]) -> AppError {
    let messages: Vec<String> = errors
        .iter()
        .filter(|d| d.severity == Severity::Error)
        .map(|d| d.message.to_string())
        .collect();
    AppError::Validation(format!(
        "Could not {stage} the {what} PDF: {}",
        messages.join("; ")
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::report::minutes::sample;

    #[test]
    fn renders_a_pdf() {
        let pdf = render(&sample()).unwrap();
        assert!(pdf.starts_with(b"%PDF-"));
        // FM_DUMP_PDF=/path/to/file.pdf cargo test renders_a_pdf  -> look at it.
        if let Some(path) = std::env::var_os("FM_DUMP_PDF") {
            std::fs::write(path, &pdf).unwrap();
        }
        assert!(pdf.len() > 5_000);
    }

    #[test]
    fn renders_empty_sections_and_odd_text() {
        let mut m = sample();
        m.decisions.clear();
        m.new_tasks.clear();
        m.updated_tasks.clear();
        m.notes.clear();
        m.summary = None;
        // Characters with meaning in Typst markup must come through as text.
        m.title = "Q4 review #2 — *draft* [v1] $cost$ @team _x_ \\ <tag>".into();
        assert!(render(&m).unwrap().starts_with(b"%PDF-"));
    }
}
