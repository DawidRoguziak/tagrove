//! Opening a link in the system's browser, with an answer.
//!
//! The About section shows the address of a link that could not be opened, as the
//! Tauri interface does when its opener plugin rejects. GPUI's own `App::open_url`
//! answers nothing: on Linux it starts the launchers on a background task and writes
//! a failure to the log only (`crates/gpui_linux/src/linux/platform.rs` of the pinned
//! commit, lines 811 to 813 and 1182 to 1238). The opener here makes the call the
//! Tauri plugin makes, `open::that_detached` (`tauri-plugin-opener`, `src/open.rs`):
//! it starts `xdg-open`, `gio open`, `gnome-open` or `kde-open`, whichever is found
//! first, detached from this process, and fails when none could be started. Whether
//! the launcher then finds a browser is not known to either interface.
//!
//! The opener is installed by the composition of the application
//! ([`install`], `window::run_until_closed`). Nothing installs one for a test, so a
//! test never starts a launcher: without an opener a link counts as not opened
//! ([`open`]). A test that follows a link installs its own.
//!
//! [`UrlOpener::open`] starts a process: it is called off the UI thread.

use std::sync::Arc;

use gpui::{App, Global};

/// Hands an address to the system.
pub trait UrlOpener: Send + Sync {
    /// Asks the system to open `url`; an error when nothing could be asked. Blocks
    /// while the launcher is started.
    fn open(&self, url: &str) -> Result<(), String>;
}

/// The system's launcher, through the `open` crate.
#[derive(Debug, Clone, Copy, Default)]
pub struct SystemOpener;

impl UrlOpener for SystemOpener {
    fn open(&self, url: &str) -> Result<(), String> {
        // A launcher opens whatever it is given, a local file included. The interface
        // has only links to the project's pages (the Tauri capability allows nothing
        // but those), so anything that is not an `https` address is refused here,
        // before a process is started.
        if !is_web_address(url) {
            return Err(format!("not an https address: {url}"));
        }
        open::that_detached(url).map_err(|error| error.to_string())
    }
}

/// Whether `url` is an `https` address with a host and without a character a
/// launcher or a shell wrapper could read as something else (whitespace, a control
/// character).
pub fn is_web_address(url: &str) -> bool {
    url.strip_prefix("https://").is_some_and(|rest| {
        rest.chars()
            .next()
            .is_some_and(|first| first.is_ascii_alphanumeric())
            && !url.chars().any(|c| c.is_whitespace() || c.is_control())
    })
}

struct Installed(Arc<dyn UrlOpener>);

impl Global for Installed {}

/// Makes `opener` the one the application's links are opened with.
pub fn install(opener: Arc<dyn UrlOpener>, cx: &mut App) {
    cx.set_global(Installed(opener));
}

/// The installed opener, if there is one.
pub fn installed(cx: &App) -> Option<Arc<dyn UrlOpener>> {
    cx.try_global::<Installed>()
        .map(|installed| installed.0.clone())
}

/// Opens `url` with `opener`: `true` when the system was asked. Without an opener
/// nothing is opened. Blocks; call it off the UI thread.
pub fn open(opener: Option<&dyn UrlOpener>, url: &str) -> bool {
    opener.is_some_and(|opener| opener.open(url).is_ok())
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use super::*;

    struct Recording {
        asked: Mutex<Vec<String>>,
        answer: Result<(), String>,
    }

    impl UrlOpener for Recording {
        fn open(&self, url: &str) -> Result<(), String> {
            self.asked.lock().unwrap().push(url.to_owned());
            self.answer.clone()
        }
    }

    #[test]
    fn a_link_counts_as_opened_only_when_an_opener_says_so() {
        assert!(!open(None, "https://example.invalid/"), "no opener");
        let works = Recording {
            asked: Mutex::default(),
            answer: Ok(()),
        };
        assert!(open(Some(&works), "https://example.invalid/"));
        let fails = Recording {
            asked: Mutex::default(),
            answer: Err("no launcher".into()),
        };
        assert!(!open(Some(&fails), "https://example.invalid/issues"));
        assert_eq!(
            *fails.asked.lock().unwrap(),
            ["https://example.invalid/issues"]
        );
    }

    /// Refused before any launcher is started, so this starts none.
    #[test]
    fn the_system_opener_takes_https_addresses_only() {
        for refused in [
            "",
            "https://",
            "https:///etc/passwd",
            "http://example.invalid/",
            "file:///etc/passwd",
            "/etc/passwd",
            "example.invalid",
            "javascript:alert(1)",
            "https://example.invalid/a b",
            "https://example.invalid/\n--flag",
            " https://example.invalid/",
        ] {
            assert!(!is_web_address(refused), "{refused:?}");
            assert!(SystemOpener.open(refused).is_err(), "{refused:?}");
        }
        assert!(is_web_address("https://example.invalid"));
        assert!(is_web_address("https://example.invalid/project/issues"));
    }

    /// The two links the interface has are addresses the system opener takes.
    #[test]
    fn the_links_of_the_about_section_are_https_addresses() {
        for link in media_tagger_client::settings::about::AboutLink::ALL {
            assert!(is_web_address(&link.url()), "{link:?}");
        }
    }
}
