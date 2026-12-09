//! The About section (ported from the Solid `AboutSection.tsx`): the build metadata, the
//! two links and the legal texts. The version and licence are the workspace's
//! (`[workspace.package]` of `src-gpui/Cargo.toml`, the version of the application, ADR
//! 0061); the publisher and repository come from `packaging/flatpak/publisher.json`, which
//! the packaging reads too.

use std::sync::OnceLock;

const PUBLISHER_JSON: &str = include_str!("../../../../../packaging/flatpak/publisher.json");
/// The full GPL text (`LICENSE`), shown in English.
pub const LICENSE_TEXT: &str = include_str!("../../../../../LICENSE");
/// The privacy notice (`PRIVACY.md`), shown in English.
pub const PRIVACY_TEXT: &str = include_str!("../../../../../PRIVACY.md");

/// What the About section lists.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AboutInfo {
    /// `version` of the workspace (`CARGO_PKG_VERSION`).
    pub version: String,
    /// `license` of the workspace (`CARGO_PKG_LICENSE`).
    pub license: String,
    /// `developerName` of `packaging/flatpak/publisher.json`.
    pub publisher: String,
    /// `repository` of `packaging/flatpak/publisher.json`.
    pub repository: String,
}

fn field(json: &serde_json::Value, name: &str) -> String {
    json[name].as_str().unwrap_or_default().to_owned()
}

/// The metadata of this build.
pub fn info() -> &'static AboutInfo {
    static INFO: OnceLock<AboutInfo> = OnceLock::new();
    INFO.get_or_init(|| {
        let publisher: serde_json::Value = serde_json::from_str(PUBLISHER_JSON).unwrap_or_default();
        AboutInfo {
            version: env!("CARGO_PKG_VERSION").to_owned(),
            license: env!("CARGO_PKG_LICENSE").to_owned(),
            publisher: field(&publisher, "developerName"),
            repository: field(&publisher, "repository"),
        }
    })
}

/// A link button of the section.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AboutLink {
    Source,
    Contact,
}

impl AboutLink {
    pub const ALL: [Self; 2] = [Self::Source, Self::Contact];

    pub const fn label_key(self) -> &'static str {
        match self {
            Self::Source => "settings.about.source",
            Self::Contact => "settings.about.contact",
        }
    }

    /// The repository, or its issue tracker.
    pub fn url(self) -> String {
        let repository = &info().repository;
        match self {
            Self::Source => repository.clone(),
            Self::Contact => format!("{repository}/issues"),
        }
    }
}

/// What the section says when a link could not be opened, and the name of the field
/// that then holds the address (`role="alert"` with `settings.about.openError`, and the
/// read-only `input` named `settings.about.linkAddress`).
pub const OPEN_ERROR_KEY: &str = "settings.about.openError";
pub const LINK_ADDRESS_KEY: &str = "settings.about.linkAddress";

/// A link the section asks the adapter to open. The answer names the request
/// ([`LinkOpening::finished`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OpenRequest {
    pub id: u64,
    pub url: String,
}

/// What the section knows of the links it asked the system to open (`opening` and
/// `failedUrl` of `AboutSection.tsx`, the state of `openLink`).
///
/// While a link is being opened both buttons are disabled, so one request is on its
/// way at most. A request clears the address of the failure before it; a request that
/// fails leaves its address for the reader to copy, and one that succeeds leaves
/// nothing. The state belongs to the page: a page made anew starts without it, as the
/// remounted Solid section does.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct LinkOpening {
    /// The request that has not been answered.
    opening: Option<OpenRequest>,
    /// The address the last answered request could not open.
    failed: Option<String>,
    issued: u64,
}

impl LinkOpening {
    pub fn new() -> Self {
        Self::default()
    }

    /// A click on the button of `link`: the request to hand to the opener, or nothing
    /// while another one is on its way (its button is disabled).
    pub fn start(&mut self, link: AboutLink) -> Option<OpenRequest> {
        if self.opening.is_some() {
            return None;
        }
        self.issued += 1;
        let request = OpenRequest {
            id: self.issued,
            url: link.url(),
        };
        self.failed = None;
        self.opening = Some(request.clone());
        Some(request)
    }

    /// The opener answered the request `id`: `opened` when the system's launcher was
    /// started. An answer to a request that is not the one on its way changes nothing.
    pub fn finished(&mut self, id: u64, opened: bool) {
        if self.opening.as_ref().is_none_or(|request| request.id != id) {
            return;
        }
        let request = self.opening.take();
        if !opened {
            self.failed = request.map(|request| request.url);
        }
    }

    /// A link is being opened: the buttons are disabled.
    pub fn is_opening(&self) -> bool {
        self.opening.is_some()
    }

    /// The address to show for copying: the one the last request could not open.
    pub fn failed_url(&self) -> Option<&str> {
        self.failed.as_deref()
    }
}

/// The two folding legal texts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LegalText {
    License,
    Privacy,
}

impl LegalText {
    pub const ALL: [Self; 2] = [Self::License, Self::Privacy];

    pub const fn summary_key(self) -> &'static str {
        match self {
            Self::License => "settings.about.fullLicense",
            Self::Privacy => "settings.about.privacy",
        }
    }

    pub const fn text(self) -> &'static str {
        match self {
            Self::License => LICENSE_TEXT,
            Self::Privacy => PRIVACY_TEXT,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_metadata_comes_from_the_shared_files() {
        let info = info();
        assert!(!info.version.is_empty());
        assert_eq!(info.license, "GPL-3.0-or-later");
        assert!(!info.publisher.is_empty());
        assert!(info.repository.starts_with("https://"));
        assert_eq!(
            AboutLink::Contact.url(),
            format!("{}/issues", info.repository)
        );
        assert!(LICENSE_TEXT.contains("GNU GENERAL PUBLIC LICENSE"));
        assert!(!PRIVACY_TEXT.is_empty());
    }

    // about.e2e "shows the build version, exact offline documents": the texts shown are
    // the files of the repository byte for byte, and the version is the workspace's
    // `[workspace.package].version`, the one version the packages carry (ADR 0082).
    #[test]
    fn the_legal_texts_are_the_bundled_license_and_privacy_files() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..");
        let license = std::fs::read_to_string(root.join("LICENSE")).expect("read LICENSE");
        let privacy = std::fs::read_to_string(root.join("PRIVACY.md")).expect("read PRIVACY.md");
        assert_eq!(LICENSE_TEXT, license);
        assert_eq!(PRIVACY_TEXT, privacy);
        assert!(!license.is_empty() && !privacy.is_empty());
        // The workspace manifest, read inside the workspace (a mutation sandbox copies
        // only `src-gpui/`).
        let workspace = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../Cargo.toml");
        let manifest = std::fs::read_to_string(workspace).expect("read src-gpui/Cargo.toml");
        let version = manifest
            .split("[workspace.package]")
            .nth(1)
            .and_then(|section| {
                section
                    .lines()
                    .find_map(|line| line.trim().strip_prefix("version = \""))
            })
            .and_then(|value| value.strip_suffix('"'))
            .expect("[workspace.package].version");
        assert_eq!(version, info().version);
    }

    // AboutSection.test.tsx, "uses the system opener only after a click and shows a
    // selectable address on failure": the failed address shows until the next link is
    // asked for, and a link that opens leaves none.
    #[test]
    fn a_link_that_cannot_be_opened_leaves_its_address_until_the_next_request() {
        let mut opening = LinkOpening::new();
        assert!(!opening.is_opening());
        assert_eq!(opening.failed_url(), None);

        let source = opening.start(AboutLink::Source).expect("a request");
        assert_eq!(source.url, info().repository);
        assert!(opening.is_opening());
        assert_eq!(opening.failed_url(), None);
        opening.finished(source.id, false);
        assert!(!opening.is_opening());
        assert_eq!(opening.failed_url(), Some(info().repository.as_str()));

        // The next request takes the address away at once, before it is answered.
        let contact = opening.start(AboutLink::Contact).expect("a request");
        assert_eq!(contact.url, format!("{}/issues", info().repository));
        assert_ne!(contact.id, source.id);
        assert_eq!(opening.failed_url(), None);
        opening.finished(contact.id, true);
        assert!(!opening.is_opening());
        assert_eq!(opening.failed_url(), None);
    }

    // `disabled={opening()}`: no second request while one is on its way, and only the
    // answer to that one counts.
    #[test]
    fn one_link_is_opened_at_a_time_and_only_its_own_answer_counts() {
        let mut opening = LinkOpening::new();
        let first = opening.start(AboutLink::Source).expect("a request");
        assert_eq!(opening.start(AboutLink::Contact), None);
        assert_eq!(opening.start(AboutLink::Source), None);

        opening.finished(first.id + 1, false);
        assert!(opening.is_opening(), "an answer to nothing asked");
        assert_eq!(opening.failed_url(), None);

        opening.finished(first.id, false);
        let failed = opening.clone();
        // Answered twice: the second answer finds no request.
        opening.finished(first.id, true);
        assert_eq!(opening, failed);
        assert_eq!(opening.failed_url(), Some(first.url.as_str()));
    }

    /// The Solid `AboutSection.tsx` used both keys (`t("settings.about.openError")`,
    /// `t("settings.about.linkAddress")`) as it stood at the cutover (E22).
    #[test]
    fn the_fallback_texts_are_those_of_the_solid_section() {
        let i18n = crate::i18n::I18n::new(crate::i18n::Language::En);
        assert_eq!(
            i18n.t(OPEN_ERROR_KEY),
            "Could not open the browser. Copy the address and open it manually."
        );
        assert_eq!(i18n.t(LINK_ADDRESS_KEY), "Link address");
    }

    // The link buttons and the legal summaries read as their English texts, so each
    // label key is the one of its own control.
    #[test]
    fn the_links_and_legal_texts_are_labelled_with_their_own_keys() {
        let i18n = crate::i18n::I18n::new(crate::i18n::Language::En);
        assert_eq!(
            i18n.t(AboutLink::Source.label_key()),
            "Source code on GitHub"
        );
        assert_eq!(i18n.t(AboutLink::Contact.label_key()), "Contact on GitHub");
        assert_eq!(
            i18n.t(LegalText::License.summary_key()),
            "Full GPL license \u{b7} English"
        );
        assert_eq!(
            i18n.t(LegalText::Privacy.summary_key()),
            "Privacy notice \u{b7} English"
        );
    }

    #[test]
    fn each_legal_text_is_its_own_bundled_document() {
        assert_eq!(LegalText::License.text(), LICENSE_TEXT);
        assert_eq!(LegalText::Privacy.text(), PRIVACY_TEXT);
        assert_ne!(LegalText::License.text(), LegalText::Privacy.text());
        assert!(LegalText::License
            .text()
            .contains("GNU GENERAL PUBLIC LICENSE"));
        assert!(LegalText::Privacy.text().len() > 100);
    }
}
