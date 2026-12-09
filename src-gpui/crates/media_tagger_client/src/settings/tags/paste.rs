//! What Ctrl+V in the tag editor found on the clipboard, turned into the source of an
//! icon (plan "tag icon from the clipboard"). The adapter reads the clipboard; this
//! module only decides, so the rules are tested without a GUI.
//!
//! - A picture in a format the core makes icons from (PNG, JPEG, WebP, GIF) is sent as
//!   bytes ([`IconSource::Bytes`]); one over [`MAX_PASTED_PICTURE_BYTES`] is refused
//!   before it is copied ([`IconSource::TooLarge`]); another format is
//!   [`IconSource::Unsupported`].
//! - Text that names exactly one local file, as a file manager copies it (a `file://`
//!   URI, a `text/uri-list` with comment lines, GNOME's `copy` / `cut` line before the
//!   URIs, or an absolute path), is sent as a path ([`IconSource::Path`]); the core's
//!   checks of the file stay the guard.
//! - Anything else is [`IconSource::Empty`]: the clipboard holds no picture.

/// The largest picture taken from the clipboard: the core's limit of an icon's source
/// (`MAX_TAG_ICON_SOURCE_BYTES`, 32 MiB), checked here too so a larger one is not
/// copied into the write queue only to be refused.
pub const MAX_PASTED_PICTURE_BYTES: usize = 32 * 1024 * 1024;

/// The source of an icon pasted into the tag editor.
#[derive(Clone, PartialEq, Eq)]
pub enum IconSource {
    /// The bytes of a picture in a supported format.
    Bytes(Vec<u8>),
    /// The path of one local file.
    Path(String),
    /// A picture larger than [`MAX_PASTED_PICTURE_BYTES`].
    TooLarge,
    /// A picture in a format icons are not made from.
    Unsupported,
    /// No picture and no file.
    Empty,
}

impl std::fmt::Debug for IconSource {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            // Never the bytes themselves: a picture may be megabytes.
            Self::Bytes(bytes) => write!(f, "Bytes({} bytes)", bytes.len()),
            Self::Path(path) => f.debug_tuple("Path").field(path).finish(),
            Self::TooLarge => f.write_str("TooLarge"),
            Self::Unsupported => f.write_str("Unsupported"),
            Self::Empty => f.write_str("Empty"),
        }
    }
}

impl IconSource {
    /// A picture of the clipboard; `supported` says whether its format is one the core
    /// makes icons from. The bytes are copied only when they will be sent.
    pub fn from_picture(supported: bool, bytes: &[u8]) -> Self {
        if !supported {
            Self::Unsupported
        } else if bytes.len() > MAX_PASTED_PICTURE_BYTES {
            Self::TooLarge
        } else if bytes.is_empty() {
            Self::Empty
        } else {
            Self::Bytes(bytes.to_vec())
        }
    }

    /// The text of the clipboard: a path when it names exactly one local file.
    pub fn from_text(text: &str) -> Self {
        let mut lines = text
            .lines()
            .map(|line| line.trim_end_matches('\r'))
            .filter(|line| !line.trim().is_empty() && !line.starts_with('#'))
            .peekable();
        // GNOME's x-special/gnome-copied-files puts the action first.
        if lines
            .peek()
            .is_some_and(|line| matches!(*line, "copy" | "cut"))
        {
            lines.next();
        }
        let (Some(only), None) = (lines.next(), lines.next()) else {
            return Self::Empty;
        };
        local_path(only.trim()).map_or(Self::Empty, Self::Path)
    }
}

/// The local path named by a `file://` URI (empty or `localhost` host, percent-encoded)
/// or an absolute path; `None` for anything else.
fn local_path(text: &str) -> Option<String> {
    if let Some(rest) = text.strip_prefix("file://") {
        let path = if rest.starts_with('/') {
            rest
        } else {
            rest.strip_prefix("localhost")
                .filter(|path| path.starts_with('/'))?
        };
        let path = percent_decode(path)?;
        return (path.len() > 1 && !path.contains('\0')).then_some(path);
    }
    (text.starts_with('/') && text.len() > 1 && !text.contains('\0')).then(|| text.to_owned())
}

/// `%XX` sequences decoded; `None` for a broken one or a result that is not UTF-8.
fn percent_decode(text: &str) -> Option<String> {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'%' {
            let hex = bytes.get(index + 1..index + 3)?;
            let hex = std::str::from_utf8(hex).ok()?;
            out.push(u8::from_str_radix(hex, 16).ok()?);
            index += 3;
        } else {
            out.push(bytes[index]);
            index += 1;
        }
    }
    String::from_utf8(out).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn path(text: &str) -> IconSource {
        IconSource::Path(text.to_owned())
    }

    #[test]
    fn a_picture_is_sent_as_bytes_within_the_limit_and_in_a_supported_format() {
        assert_eq!(
            IconSource::from_picture(true, b"png"),
            IconSource::Bytes(b"png".to_vec())
        );
        assert_eq!(
            IconSource::from_picture(false, b"bmp"),
            IconSource::Unsupported
        );
        assert_eq!(IconSource::from_picture(true, b""), IconSource::Empty);
        let exact = vec![0; MAX_PASTED_PICTURE_BYTES];
        assert!(matches!(
            IconSource::from_picture(true, &exact),
            IconSource::Bytes(bytes) if bytes.len() == MAX_PASTED_PICTURE_BYTES
        ));
        let large = vec![0; MAX_PASTED_PICTURE_BYTES + 1];
        assert_eq!(IconSource::from_picture(true, &large), IconSource::TooLarge);
        assert_eq!(MAX_PASTED_PICTURE_BYTES, 32 << 20, "the core's limit");
    }

    #[test]
    fn text_naming_one_local_file_is_a_path() {
        assert_eq!(
            IconSource::from_text("file:///tmp/a.png"),
            path("/tmp/a.png")
        );
        assert_eq!(
            IconSource::from_text("file://localhost/tmp/a.png"),
            path("/tmp/a.png")
        );
        assert_eq!(
            IconSource::from_text("file:///tmp/a%20b%C5%BC.png\r\n"),
            path("/tmp/a bż.png")
        );
        assert_eq!(IconSource::from_text("/tmp/a.png"), path("/tmp/a.png"));
        assert_eq!(IconSource::from_text("  /tmp/a.png\n"), path("/tmp/a.png"));
        assert_eq!(
            IconSource::from_text("# a comment\r\nfile:///tmp/a.png\r\n"),
            path("/tmp/a.png")
        );
        assert_eq!(
            IconSource::from_text("copy\nfile:///tmp/a.png"),
            path("/tmp/a.png")
        );
        assert_eq!(
            IconSource::from_text("cut\nfile:///tmp/a.png"),
            path("/tmp/a.png")
        );
    }

    #[test]
    fn other_text_is_no_picture() {
        for text in [
            "",
            "  \n",
            "a tag name",
            "relative/a.png",
            "/",
            "file://",
            "file:///",
            "file://host/tmp/a.png",
            "https://example.com/a.png",
            "file:///tmp/a.png\nfile:///tmp/b.png",
            "copy",
            "file:///tmp/%zz.png",
            "file:///tmp/%2",
            "file:///tmp/%FF.png",
            "file:///tmp/a%00.png",
            "/tmp/a\0.png",
        ] {
            assert_eq!(IconSource::from_text(text), IconSource::Empty, "{text:?}");
        }
    }

    #[test]
    fn the_debug_form_never_prints_the_bytes() {
        assert_eq!(
            format!("{:?}", IconSource::Bytes(vec![1, 2, 3])),
            "Bytes(3 bytes)"
        );
    }
}
