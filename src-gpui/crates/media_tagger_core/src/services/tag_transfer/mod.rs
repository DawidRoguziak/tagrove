//! Metadata transfer (ADR 0084): the export is a ZIP archive of CSV files — the asset
//! assignments (`assets.csv`, the legacy five columns), the tag categories, the defined
//! tags with their colours, category and icon, the meta-tag links — plus the icons as PNG
//! files. The import reads that archive, or a legacy single CSV, and only fills gaps.
//!
//! - `format`: names, headers, limits, the manifest, colours, the table parser;
//! - `export`: one read transaction, a temporary file, a re-parse, an atomic publish;
//! - `import`: format detection by content, the parse into a temporary database, then
//!   one transaction in `db::import_metadata`.
//!
//! `csv_service` stays the parser and writer of `assets.csv`.

mod export;
mod format;
mod import;
#[cfg(test)]
mod test_support;

pub use export::export_metadata;
pub use import::import_metadata;
