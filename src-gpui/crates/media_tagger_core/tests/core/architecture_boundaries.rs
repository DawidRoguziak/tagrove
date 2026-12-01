//! Architecture guard of the application (ADR 0034, ADR 0036, ADR 0060).
//!
//! The backend core is the crate `media_tagger_core`, so the compiler keeps the GUI
//! stack out of it and stops it from importing the interface.
//! `core_manifest_has_no_gui_dependencies` keeps those crates out of the core manifest.
//! The import rules below cover what the compiler cannot: `db` does not reach upper core
//! layers and the startup bootstrap does not reach the use cases.
//!
//! The interface crates of the same workspace (`src-gpui/crates`) are scanned from here
//! as well: `media_tagger_client` names no GUI crate and reaches the core beyond
//! `models` and `error` only in `backend/core_backend.rs`; `media_tagger_gpui` reaches
//! it only in `boot.rs` and never touches SQLite or the workflow locks.
//!
//! Until the cutover (epic E22) this test lived in the Tauri workspace and also guarded
//! the Tauri adapter (thin command handlers, `AppState` managed last, `video/` apart
//! from `commands/`) and froze the IPC wire contract; those rules left with the adapter.

use std::{
    fs,
    path::{Path, PathBuf},
};

// ---------------------------------------------------------------------------
// Source scanner (std only)
// ---------------------------------------------------------------------------

/// What `strip` keeps of string literals.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Literals {
    /// Blank string and char literals: only code tokens remain.
    Blank,
    /// Keep string literals verbatim (comments are still removed).
    Keep,
}

fn is_ident_start(c: char) -> bool {
    c.is_alphabetic() || c == '_'
}

fn is_ident_char(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

/// Removes comments (line, nested block and doc comments) and, with
/// `Literals::Blank`, the contents of string, byte-string, raw-string and char
/// literals. Every removed character becomes a space and newlines are kept, so
/// line numbers stay valid. Lifetimes (`'a`, `'_`, `'static`) are code.
fn strip(src: &str, literals: Literals) -> String {
    let chars: Vec<char> = src.chars().collect();
    let n = chars.len();
    let mut out = String::with_capacity(src.len());
    let blank = |c: char| if c == '\n' { '\n' } else { ' ' };
    let mut i = 0;
    while i < n {
        let c = chars[i];
        let next = chars.get(i + 1).copied();
        let prev_is_ident = i > 0 && is_ident_char(chars[i - 1]);

        if c == '/' && next == Some('/') {
            while i < n && chars[i] != '\n' {
                out.push(' ');
                i += 1;
            }
            continue;
        }
        if c == '/' && next == Some('*') {
            let mut depth = 0usize;
            while i < n {
                if chars[i] == '/' && chars.get(i + 1) == Some(&'*') {
                    depth += 1;
                    out.push_str("  ");
                    i += 2;
                } else if chars[i] == '*' && chars.get(i + 1) == Some(&'/') {
                    depth -= 1;
                    out.push_str("  ");
                    i += 2;
                    if depth == 0 {
                        break;
                    }
                } else {
                    out.push(blank(chars[i]));
                    i += 1;
                }
            }
            continue;
        }

        // Raw strings: r"…", r#"…"#, br"…", br#"…"#.
        if !prev_is_ident && (c == 'r' || (c == 'b' && next == Some('r'))) {
            let mut j = if c == 'b' { i + 2 } else { i + 1 };
            let mut hashes = 0;
            while j < n && chars[j] == '#' {
                hashes += 1;
                j += 1;
            }
            if j < n && chars[j] == '"' {
                let open_end = j + 1;
                let mut k = open_end;
                while k < n {
                    if chars[k] == '"' && (0..hashes).all(|h| chars.get(k + 1 + h) == Some(&'#')) {
                        break;
                    }
                    k += 1;
                }
                let close_end = (k + 1 + hashes).min(n);
                for (index, &ch) in chars.iter().enumerate().take(close_end).skip(i) {
                    let keep = literals == Literals::Keep || index < open_end || index >= k;
                    out.push(if keep { ch } else { blank(ch) });
                }
                i = close_end;
                continue;
            }
        }

        // Strings and byte strings with escapes.
        if c == '"' || (c == 'b' && next == Some('"') && !prev_is_ident) {
            let open_end = if c == 'b' { i + 2 } else { i + 1 };
            let mut k = open_end;
            while k < n && chars[k] != '"' {
                k += if chars[k] == '\\' { 2 } else { 1 };
            }
            let close_end = (k + 1).min(n);
            for (index, &ch) in chars.iter().enumerate().take(close_end).skip(i) {
                let keep = literals == Literals::Keep || index < open_end || index >= k;
                out.push(if keep { ch } else { blank(ch) });
            }
            i = close_end;
            continue;
        }

        // Char literals ('x', '\n', '\u{..}', '"'); anything else is a lifetime.
        if c == '\'' {
            let end = if next == Some('\\') {
                let mut k = i + 2;
                while k < n && chars[k] != '\'' {
                    k += 1;
                }
                Some(k)
            } else if chars.get(i + 2) == Some(&'\'') {
                Some(i + 2)
            } else {
                None
            };
            if let Some(end) = end {
                let close_end = (end + 1).min(n);
                for &ch in &chars[i..close_end] {
                    out.push(if literals == Literals::Keep {
                        ch
                    } else {
                        blank(ch)
                    });
                }
                i = close_end;
                continue;
            }
        }

        out.push(c);
        i += 1;
    }
    out
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Token {
    line: usize,
    text: String,
}

impl Token {
    fn is(&self, text: &str) -> bool {
        self.text == text
    }

    fn is_ident(&self) -> bool {
        self.text.chars().next().is_some_and(is_ident_start)
    }
}

/// Splits stripped code into identifiers, `::` and single punctuation chars.
fn tokens(code: &str) -> Vec<Token> {
    let chars: Vec<char> = code.chars().collect();
    let mut out = Vec::new();
    let mut line = 1;
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        if c == '\n' {
            line += 1;
            i += 1;
        } else if c.is_whitespace() {
            i += 1;
        } else if is_ident_char(c) {
            let start = i;
            while i < chars.len() && is_ident_char(chars[i]) {
                i += 1;
            }
            out.push(Token {
                line,
                text: chars[start..i].iter().collect(),
            });
        } else if c == ':' && chars.get(i + 1) == Some(&':') {
            out.push(Token {
                line,
                text: "::".into(),
            });
            i += 2;
        } else {
            out.push(Token {
                line,
                text: c.to_string(),
            });
            i += 1;
        }
    }
    out
}

/// Top-level crate modules a file refers to: `crate::X`, the members of
/// `crate::{X::…, Y::{…}}`, and the same after `super::super::` (the crate
/// root as seen from `db/*.rs`).
fn crate_root_refs(toks: &[Token]) -> Vec<(usize, String)> {
    let mut refs = Vec::new();
    let mut i = 0;
    while i < toks.len() {
        let after = if toks[i].is("crate") && toks.get(i + 1).is_some_and(|t| t.is("::")) {
            Some(i + 2)
        } else if toks[i].is("super")
            && toks.get(i + 1).is_some_and(|t| t.is("::"))
            && toks.get(i + 2).is_some_and(|t| t.is("super"))
            && toks.get(i + 3).is_some_and(|t| t.is("::"))
        {
            Some(i + 4)
        } else {
            None
        };
        let Some(start) = after else {
            i += 1;
            continue;
        };
        i = path_heads(toks, start, &mut refs);
    }
    refs
}

/// Pushes the first segment of the path that continues at `start` (the token
/// after a `root::`): the identifier itself, or the first segment of every
/// member of a `{…}` group. Returns the index to continue scanning from.
fn path_heads(toks: &[Token], start: usize, refs: &mut Vec<(usize, String)>) -> usize {
    match toks.get(start) {
        Some(t) if t.is("{") => {
            let mut depth = 0usize;
            let mut expect_segment = true;
            let mut k = start;
            while k < toks.len() {
                let t = &toks[k];
                if t.is("{") {
                    depth += 1;
                    expect_segment = depth == 1;
                } else if t.is("}") {
                    depth -= 1;
                    if depth == 0 {
                        break;
                    }
                } else if depth == 1 && t.is(",") {
                    expect_segment = true;
                } else if depth == 1 && expect_segment && t.is_ident() {
                    refs.push((t.line, t.text.clone()));
                    expect_segment = false;
                } else {
                    expect_segment = false;
                }
                k += 1;
            }
            k
        }
        Some(t) if t.is_ident() => {
            refs.push((t.line, t.text.clone()));
            start + 1
        }
        _ => start,
    }
}

/// Top-level modules of the external crate `krate` a file refers to:
/// `krate::X` and the members of `krate::{X::…, Y}`. Access that hides the
/// module (`use krate;`, `use krate as k;`, `extern crate krate;`,
/// `krate::*`) is reported as `*`.
fn extern_crate_refs(toks: &[Token], krate: &str) -> Vec<(usize, String)> {
    let mut refs = Vec::new();
    let mut i = 0;
    while i < toks.len() {
        if !toks[i].is(krate) {
            i += 1;
            continue;
        }
        let line = toks[i].line;
        if toks.get(i + 1).is_some_and(|t| t.is("::")) {
            let before = refs.len();
            i = path_heads(toks, i + 2, &mut refs);
            if refs.len() == before {
                refs.push((line, "*".into()));
            }
        } else {
            refs.push((line, "*".into()));
            i += 1;
        }
    }
    refs
}

/// The packages whose sources this test scans, the three crates of the workspace
/// `src-gpui` (ADR 0060).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Root {
    /// `media_tagger_core`: storage, queries, use cases, bootstrap.
    Core,
    /// `media_tagger_client`: presentation logic, no GUI.
    Client,
    /// `media_tagger_gpui`: the GPUI adapter (views, executor glue, startup).
    GpuiAdapter,
}

impl Root {
    /// Source directory relative to the workspace `src-gpui/`.
    fn dir(self) -> &'static str {
        match self {
            Root::Core => "crates/media_tagger_core/src",
            Root::Client => "crates/media_tagger_client/src",
            Root::GpuiAdapter => "crates/media_tagger_gpui/src",
        }
    }
}

/// The workspace directory `src-gpui/`.
fn workspace_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// Source roots of the core.
fn source_roots() -> Vec<(Root, PathBuf)> {
    [Root::Core]
        .into_iter()
        .map(|root| (root, workspace_dir().join(root.dir())))
        .collect()
}

struct SourceFile {
    root: Root,
    /// Path relative to its source root, with `/` separators.
    rel: String,
    text: String,
}

impl SourceFile {
    /// `src-gpui/`-relative path for messages.
    fn display(&self) -> String {
        format!("{}/{}", self.root.dir(), self.rel)
    }
}

fn collect_rs(dir: &Path, root: Root, root_dir: &Path, out: &mut Vec<SourceFile>) {
    let mut entries: Vec<_> = fs::read_dir(dir)
        .unwrap_or_else(|e| panic!("read {}: {e}", dir.display()))
        .map(|entry| entry.unwrap().path())
        .collect();
    entries.sort();
    for path in entries {
        if path.is_dir() {
            collect_rs(&path, root, root_dir, out);
        } else if path.extension().is_some_and(|ext| ext == "rs") {
            let rel = path
                .strip_prefix(root_dir)
                .unwrap()
                .components()
                .map(|c| c.as_os_str().to_string_lossy().into_owned())
                .collect::<Vec<_>>()
                .join("/");
            let text = fs::read_to_string(&path)
                .unwrap_or_else(|e| panic!("read {}: {e}", path.display()));
            out.push(SourceFile { root, rel, text });
        }
    }
}

fn source_files() -> Vec<SourceFile> {
    let mut files = Vec::new();
    for (root, dir) in source_roots() {
        collect_rs(&dir, root, &dir, &mut files);
        assert!(
            files.iter().any(|f| f.root == root && f.rel == "lib.rs"),
            "source scan found no lib.rs in {}",
            root.dir()
        );
    }
    files
}

/// Sources of the two interface crates.
fn gpui_port_files() -> Vec<SourceFile> {
    let mut files = Vec::new();
    for root in [Root::Client, Root::GpuiAdapter] {
        let dir = workspace_dir().join(root.dir());
        collect_rs(&dir, root, &dir, &mut files);
        assert!(
            files.iter().any(|f| f.root == root && f.rel == "lib.rs"),
            "source scan found no lib.rs in {}",
            root.dir()
        );
    }
    files
}

#[test]
fn scanner_ignores_comments_and_literals() {
    let src = r##"
// tauri in a comment
/* gtk /* nested glib */ libmpv2 */
/// doc: use gtk::AppHandle;
const ORIGIN: &str = "tauri://localhost";
const RAW: &str = r#"gtk "quoted" glib"#;
const BYTES: &[u8] = b"webkit2gtk";
const QUOTE: char = '"';
const ESCAPED: char = '\'';
fn f<'a>(x: &'a str) -> &'a str { x }
let my_tauri_x = 1;
"##;
    let code = strip(src, Literals::Blank);
    let leaked: Vec<_> = tokens(&code)
        .into_iter()
        .filter(|t| {
            ["tauri", "gtk", "glib", "libmpv2", "webkit2gtk", "AppHandle"]
                .contains(&t.text.as_str())
        })
        .map(|t| (t.line, t.text))
        .collect();
    assert!(
        leaked.is_empty(),
        "comment or literal text leaked: {leaked:?}"
    );
    assert_eq!(code.lines().count(), src.lines().count());
}

#[test]
fn scanner_finds_identifiers_with_lines() {
    let src = "use gtk::{AppHandle, Manager};\nfn f(c: async_channel::Sender<()>) {}\n\
               fn g() { tauri_plugin_dialog::init(); }";
    let names: Vec<_> = tokens(&strip(src, Literals::Blank))
        .into_iter()
        .filter(|t| t.is_ident() && !["use", "fn", "f", "g", "c"].contains(&t.text.as_str()))
        .map(|t| format!("{}:{}", t.line, t.text))
        .collect();
    assert_eq!(
        names,
        [
            "1:gtk",
            "1:AppHandle",
            "1:Manager",
            "2:async_channel",
            "2:Sender",
            "3:tauri_plugin_dialog",
            "3:init"
        ]
    );
}

#[test]
fn scanner_expands_crate_groups() {
    let src = "use crate::{\n    app::state::AppState,\n    commands::video::{VideoBounds, VideoControlLabels},\n    db,\n};\n\
               fn f() { crate::services::x(); super::super::indexer::y(); super::thumbs::z(); }";
    let refs = crate_root_refs(&tokens(&strip(src, Literals::Blank)));
    assert_eq!(
        refs,
        [
            (2, "app".to_string()),
            (3, "commands".to_string()),
            (4, "db".to_string()),
            (6, "services".to_string()),
            (6, "indexer".to_string()),
        ]
    );
}

#[test]
fn scanner_keeps_strings_on_request() {
    let src = "app.emit(\"process-progress\", p); // \"not-an-event\"";
    let kept = strip(src, Literals::Keep);
    assert!(kept.contains("\"process-progress\""), "{kept}");
    assert!(!kept.contains("not-an-event"), "{kept}");
}

// ---------------------------------------------------------------------------
// Import rules
// ---------------------------------------------------------------------------

/// Top-level core modules `db` must not reach (rule 2).
const DB_FORBIDDEN_MODULES: &[&str] = &["services", "app", "usecases"];

fn is_db(file: &SourceFile) -> bool {
    file.root == Root::Core && (file.rel == "db.rs" || file.rel.starts_with("db/"))
}

fn rule2_violations(file: &SourceFile) -> Vec<String> {
    crate_root_refs(&tokens(&strip(&file.text, Literals::Blank)))
        .into_iter()
        .filter(|(_, module)| DB_FORBIDDEN_MODULES.contains(&module.as_str()))
        .map(|(line, module)| format!("{}:{line}: rule 2: `crate::{module}`", file.display()))
        .collect()
}

fn report(rule: &str, hint: &str, violations: &[String]) {
    assert!(
        violations.is_empty(),
        "{rule}\n{}\n\n{hint} (ADR 0034, docs/architecture/system-overview.md).",
        violations.join("\n")
    );
}

/// Rule 1 (since stage 08 the compiler enforces the rest): the core manifest
/// names no crate of the GUI runtime, in any dependency table.
const GUI_CRATES: &[&str] = &[
    "tauri",
    "gtk",
    "gdk",
    "glib",
    "webkit2gtk",
    "libmpv2",
    "libmpv2-sys",
    "async-channel",
    "libloading",
    "wry",
    "tao",
];

fn is_gui_crate(name: &str) -> bool {
    GUI_CRATES.contains(&name) || name.starts_with("tauri-")
}

/// Crate names of every dependency table of a Cargo manifest: the
/// `[dependencies]`, `[dev-dependencies]` and `[build-dependencies]` tables,
/// their `[target.….*]` forms, `[dependencies.NAME]` headers and the
/// `package = "…"` of a renamed dependency.
fn manifest_dependencies(manifest: &str) -> Vec<String> {
    const TABLES: &[&str] = &["dependencies", "dev-dependencies", "build-dependencies"];
    let mut names = Vec::new();
    let mut in_table = false;
    for raw in manifest.lines() {
        let line = raw.split('#').next().unwrap_or("").trim();
        if line.is_empty() {
            continue;
        }
        if let Some(header) = line.strip_prefix('[') {
            let header = header.trim_end_matches(']').trim();
            in_table = false;
            for table in TABLES {
                if header == *table || header.ends_with(&format!(".{table}")) {
                    in_table = true;
                } else if let Some(at) = header.find(&format!("{table}.")) {
                    let before_ok = at == 0 || header[..at].ends_with('.');
                    if before_ok {
                        names.push(header[at + table.len() + 1..].trim_matches('"').to_string());
                    }
                }
            }
            continue;
        }
        if !in_table {
            continue;
        }
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        let key = key.trim().trim_matches('"');
        names.push(key.split('.').next().unwrap_or(key).to_string());
        if let Some(at) = value.find("package") {
            if let Some(open) = value[at..].find('"') {
                let rest = &value[at + open + 1..];
                if let Some(close) = rest.find('"') {
                    names.push(rest[..close].to_string());
                }
            }
        }
    }
    names
}

#[test]
fn manifest_parser_finds_every_dependency_shape() {
    let manifest = r#"
[package]
name = "tauri-lookalike" # package name, not a dependency

[dependencies]
serde = "1"
tauri = "2"
gtk.workspace = true
renamed = { package = "webkit2gtk", version = "2" }

[dependencies.libmpv2]
version = "6"

[target.'cfg(target_os = "linux")'.dependencies]
glib = "0.18"

[dev-dependencies]
tauri-plugin-dialog = "2"

[build-dependencies]
tauri-build = "2"

[features]
tauri-ish = []
"#;
    let gui: Vec<String> = manifest_dependencies(manifest)
        .into_iter()
        .filter(|name| is_gui_crate(name))
        .collect();
    assert_eq!(
        gui,
        [
            "tauri",
            "gtk",
            "webkit2gtk",
            "libmpv2",
            "glib",
            "tauri-plugin-dialog",
            "tauri-build"
        ]
    );
}

#[test]
fn core_manifest_has_no_gui_dependencies() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("Cargo.toml");
    let manifest =
        fs::read_to_string(&path).unwrap_or_else(|e| panic!("read {}: {e}", path.display()));
    let names = manifest_dependencies(&manifest);
    assert!(
        names.iter().any(|name| name == "rusqlite"),
        "manifest parser found no dependencies in {}: {names:?}",
        path.display()
    );
    let gui: Vec<&String> = names.iter().filter(|name| is_gui_crate(name)).collect();
    assert!(
        gui.is_empty(),
        "media_tagger_core depends on the GUI runtime: {gui:?}. Keep GPUI, GTK, WebKit and \
         libmpv in the adapter package media_tagger_gpui (ADR 0034)."
    );
}

/// Rule 2: `db` does not depend on services, app state or use cases.
#[test]
fn db_does_not_import_upper_layers() {
    let violations: Vec<String> = source_files()
        .iter()
        .filter(|f| is_db(f))
        .flat_map(rule2_violations)
        .collect();
    report(
        "The db layer imports an upper layer:",
        "db.rs and db/* may use only models, error, utils, thumbs and db itself.",
        &violations,
    );
}

/// A token that reaches SQLite or the workflow locks directly (the GPUI adapter
/// rule): a `db::` path, a `with_*lock` helper, `Connection`,
/// `admit` or any `locks` path.
fn is_db_or_lock_token(toks: &[Token], index: usize) -> bool {
    let t = &toks[index];
    let db_path = t.is("db") && toks.get(index + 1).is_some_and(|n| n.is("::"));
    let lock_helper = t.text.starts_with("with_") && t.text.ends_with("lock");
    db_path || lock_helper || t.is("Connection") || t.is("admit") || t.is("locks")
}

/// The core's startup phases never reach the use cases: `app/bootstrap.rs`
/// prepares storage and `AppState`, `usecases/` run on a ready `AppState`.
#[test]
fn bootstrap_does_not_import_usecases() {
    let files = source_files();
    let bootstrap = files
        .iter()
        .find(|f| f.root == Root::Core && f.rel == "app/bootstrap.rs")
        .expect("core app/bootstrap.rs exists");
    let violations: Vec<String> =
        crate_root_refs(&tokens(&strip(&bootstrap.text, Literals::Blank)))
            .into_iter()
            .filter(|(_, module)| module == "usecases")
            .map(|(line, module)| format!("{}:{line}: `crate::{module}`", bootstrap.display()))
            .collect();
    report(
        "The startup bootstrap imports the use cases:",
        "Keep app/bootstrap.rs to storage, snapshots and workers; use cases run on a managed AppState.",
        &violations,
    );
}

// ---------------------------------------------------------------------------
// The interface crates: media_tagger_client and media_tagger_gpui (ADR 0036)
// ---------------------------------------------------------------------------

const CORE_CRATE: &str = "media_tagger_core";
/// Core modules every file of the GPUI port may name: the models and errors of the
/// `Backend` port, and the pure parser of animation headers that the indexer, the
/// client and the adapter share (`media_header`, ADR 0067; it names nothing else of
/// the core).
const PORT_SHARED_CORE_MODULES: &[&str] = &["models", "error", "media_header"];
/// The one client file that reaches the core's use cases, services and state:
/// the adapter of the client's `Backend` port.
const CLIENT_CORE_BACKEND: &str = "backend/core_backend.rs";
/// Startup composition of the GPUI adapter.
const GPUI_STARTUP_COMPOSITION: &str = "boot.rs";

/// The client names none of the Tauri-side GUI crates and none of the GPUI
/// stack (`gpui*`, `wgpu*`, `blade*`), nor the adapter built on top of it.
fn is_port_gui_crate(name: &str) -> bool {
    is_gui_crate(name)
        || name == "media_tagger_gpui"
        || ["gpui", "wgpu", "blade"]
            .iter()
            .any(|prefix| name.starts_with(prefix))
}

/// The dependencies of a manifest, `rel` relative to the workspace `src-gpui/`.
fn read_manifest(rel: &str) -> Vec<String> {
    let path = workspace_dir().join(rel);
    let manifest =
        fs::read_to_string(&path).unwrap_or_else(|e| panic!("read {}: {e}", path.display()));
    manifest_dependencies(&manifest)
}

/// References to core modules other than `models` and `error`.
fn core_reach_violations(file: &SourceFile, rule: &str) -> Vec<String> {
    extern_crate_refs(&tokens(&strip(&file.text, Literals::Blank)), CORE_CRATE)
        .into_iter()
        .filter(|(_, module)| !PORT_SHARED_CORE_MODULES.contains(&module.as_str()))
        .map(|(line, module)| {
            format!(
                "{}:{line}: {rule}: `{CORE_CRATE}::{module}`",
                file.display()
            )
        })
        .collect()
}

/// Client rule: outside `backend/core_backend.rs` the client uses only the
/// core's `models` and `error`.
fn client_violations(file: &SourceFile) -> Vec<String> {
    if file.rel == CLIENT_CORE_BACKEND {
        return Vec::new();
    }
    core_reach_violations(file, "client rule")
}

/// GPUI adapter rule: outside `boot.rs` the adapter uses only the core's
/// `models` and `error` and names no use case; no file, `boot.rs` included,
/// touches SQLite or the workflow locks.
fn gpui_adapter_violations(file: &SourceFile) -> Vec<String> {
    let startup = file.rel == GPUI_STARTUP_COMPOSITION;
    let mut violations = if startup {
        Vec::new()
    } else {
        core_reach_violations(file, "gpui rule")
    };
    let toks = tokens(&strip(&file.text, Literals::Blank));
    for (index, t) in toks.iter().enumerate() {
        if is_db_or_lock_token(&toks, index) || (!startup && t.is("usecases")) {
            violations.push(format!(
                "{}:{}: gpui rule: `{}`",
                file.display(),
                t.line,
                t.text
            ));
        }
    }
    violations
}

#[test]
fn scanner_finds_external_crate_modules() {
    let src = "use media_tagger_core::{\n    error::AppError,\n    models::{ScanRoot, Tag},\n};\n\
               fn f() { media_tagger_core::usecases::scan::run(); }\n\
               use media_tagger_core as core;\n\
               use media_tagger_core::*;\n\
               // media_tagger_core::db in a comment\n\
               const NAME: &str = \"media_tagger_core::services\";\n\
               use media_tagger_core_extras::db;";
    let refs = extern_crate_refs(&tokens(&strip(src, Literals::Blank)), CORE_CRATE);
    assert_eq!(
        refs,
        [
            (2, "error".to_string()),
            (3, "models".to_string()),
            (5, "usecases".to_string()),
            (6, "*".to_string()),
            (7, "*".to_string()),
        ]
    );
}

#[test]
fn gpui_port_rules_flag_core_access_outside_the_allowed_files() {
    let file = |root, rel: &str, text: &str| SourceFile {
        root,
        rel: rel.into(),
        text: text.into(),
    };
    let shared = "use media_tagger_core::{error::AppError, models::ScanRoot};\n\
                  fn f(_: media_tagger_core::error::AppResult<()>) {}";
    let reaching = "use media_tagger_core::{models, usecases::assets};\n\
                    use media_tagger_core::app::state::AppState;\n\
                    use media_tagger_core as core;";

    assert!(client_violations(&file(Root::Client, "library/query.rs", shared)).is_empty());
    assert!(client_violations(&file(Root::Client, CLIENT_CORE_BACKEND, reaching)).is_empty());
    assert_eq!(
        client_violations(&file(Root::Client, "library/query.rs", reaching)),
        [
            "crates/media_tagger_client/src/library/query.rs:1: client rule: `media_tagger_core::usecases`",
            "crates/media_tagger_client/src/library/query.rs:2: client rule: `media_tagger_core::app`",
            "crates/media_tagger_client/src/library/query.rs:3: client rule: `media_tagger_core::*`",
        ]
    );

    assert!(gpui_adapter_violations(&file(Root::GpuiAdapter, "views/shell.rs", shared)).is_empty());
    let startup = "use media_tagger_core::app::{bootstrap, instance_lock::InstanceLock};\n\
                   use media_tagger_core::usecases::scan;";
    assert!(
        gpui_adapter_violations(&file(Root::GpuiAdapter, GPUI_STARTUP_COMPOSITION, startup))
            .is_empty()
    );
    assert_eq!(
        gpui_adapter_violations(&file(Root::GpuiAdapter, "views/shell.rs", startup)),
        [
            "crates/media_tagger_gpui/src/views/shell.rs:1: gpui rule: `media_tagger_core::app`",
            "crates/media_tagger_gpui/src/views/shell.rs:2: gpui rule: `media_tagger_core::usecases`",
            "crates/media_tagger_gpui/src/views/shell.rs:2: gpui rule: `usecases`",
        ]
    );
    let storage = "use media_tagger_core::app::locks::with_scan_and_thumb_lock;\n\
                   fn f(c: &rusqlite::Connection) { db::list_tags(c); state.database.admit(); }";
    let flagged: Vec<String> =
        gpui_adapter_violations(&file(Root::GpuiAdapter, GPUI_STARTUP_COMPOSITION, storage))
            .into_iter()
            .map(|violation| violation.rsplit(": ").next().unwrap().to_string())
            .collect();
    assert_eq!(
        flagged,
        [
            "`locks`",
            "`with_scan_and_thumb_lock`",
            "`Connection`",
            "`db`",
            "`admit`"
        ]
    );
}

#[test]
fn client_manifest_has_no_gui_dependencies() {
    for name in [
        "gpui",
        "gpui_platform",
        "gpui-component",
        "wgpu",
        "wgpu-core",
        "blade-graphics",
        "media_tagger_gpui",
        "tauri",
        "gtk",
    ] {
        assert!(is_port_gui_crate(name), "{name} is a GUI crate");
    }
    for name in ["serde_json", "media_tagger_core", "media_tagger_client"] {
        assert!(!is_port_gui_crate(name), "{name} is not a GUI crate");
    }

    let names = read_manifest("crates/media_tagger_client/Cargo.toml");
    assert!(
        names.iter().any(|name| name == CORE_CRATE),
        "manifest parser found no core dependency in the client manifest: {names:?}"
    );
    let gui: Vec<&String> = names
        .iter()
        .filter(|name| is_port_gui_crate(name))
        .collect();
    assert!(
        gui.is_empty(),
        "media_tagger_client depends on a GUI runtime: {gui:?}. Views and executor glue belong \
         in media_tagger_gpui (ADR 0036)."
    );
}

/// Dependency direction of the port: `media_tagger_gpui` → `media_tagger_client`
/// → `media_tagger_core`; the core names neither of them nor the GPUI stack.
#[test]
fn gpui_port_dependency_direction() {
    let adapter = read_manifest("crates/media_tagger_gpui/Cargo.toml");
    for required in ["gpui", "media_tagger_client"] {
        assert!(
            adapter.iter().any(|name| name == required),
            "media_tagger_gpui does not depend on {required}: {adapter:?}"
        );
    }
    let core = read_manifest("crates/media_tagger_core/Cargo.toml");
    let upward: Vec<&String> = core
        .iter()
        .filter(|name| is_port_gui_crate(name) || *name == "media_tagger_client")
        .collect();
    assert!(
        upward.is_empty(),
        "media_tagger_core depends on the GPUI port: {upward:?} (ADR 0034, ADR 0036)"
    );
}

/// Client rule over the real sources.
#[test]
fn client_reaches_the_core_only_through_its_backend_adapter() {
    let violations: Vec<String> = gpui_port_files()
        .iter()
        .filter(|f| f.root == Root::Client)
        .flat_map(client_violations)
        .collect();
    assert!(
        violations.is_empty(),
        "The client crate reaches the core outside its Backend adapter:\n{}\n\nOnly \
         backend/core_backend.rs may import media_tagger_core::{{usecases, services, app, …}}; \
         every other file uses models, error and the Backend port (ADR 0036).",
        violations.join("\n")
    );
}

/// GPUI adapter rule over the real sources.
#[test]
fn gpui_adapter_reaches_the_core_only_in_startup_composition() {
    let violations: Vec<String> = gpui_port_files()
        .iter()
        .filter(|f| f.root == Root::GpuiAdapter)
        .flat_map(gpui_adapter_violations)
        .collect();
    assert!(
        violations.is_empty(),
        "The GPUI adapter reaches the core outside startup composition:\n{}\n\nViews go through \
         media_tagger_client; only boot.rs composes the core's startup phases, and nothing in \
         the adapter touches SQLite or the workflow locks (ADR 0036).",
        violations.join("\n")
    );
}
