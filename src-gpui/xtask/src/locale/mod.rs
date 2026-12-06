//! `cargo xtask locale:check` and `cargo xtask locale:generate`: the locale contract of the
//! client (`media_tagger_client/src/i18n/contract.rs`, shared through `#[path]`, ADR 0082) and
//! the generator that fills a locale file with machine translations (`generate`).

pub mod generate;

use std::{ffi::OsString, path::Path};

use crate::USAGE;

#[allow(dead_code)]
#[path = "../../../crates/media_tagger_client/src/i18n/contract.rs"]
pub mod contract;

/// `cargo xtask locale:check`: every locale file against the English one. Read-only, no
/// network. The errors go to stderr, one per line.
pub fn check_main(root: &Path, args: &[OsString]) -> u8 {
    if !args.is_empty() {
        eprintln!("error: Usage: cargo xtask locale:check");
        return USAGE;
    }
    match contract::validate_all_locales(&root.join(contract::LOCALES_DIR)) {
        Ok((codes, errors)) if errors.is_empty() => {
            println!("Locale contract valid for {} languages.", codes.len());
            0
        }
        Ok((_, errors)) => {
            eprintln!("{}", errors.join("\n"));
            1
        }
        Err(message) => {
            eprintln!("error: {message}");
            1
        }
    }
}

/// `cargo xtask locale:generate [--overwrite]`.
pub fn generate_main(root: &Path, args: &[OsString]) -> u8 {
    let unsupported: Vec<String> = args
        .iter()
        .map(|argument| argument.to_string_lossy().into_owned())
        .filter(|argument| argument != "--overwrite")
        .collect();
    if !unsupported.is_empty() {
        eprintln!("error: Unknown option(s): {}", unsupported.join(", "));
        return USAGE;
    }
    let overwrite = !args.is_empty();
    let mut fetch = generate::curl_fetch;
    match generate::generate_locales(
        &root.join(contract::LOCALES_DIR),
        overwrite,
        &mut fetch,
        &|duration| std::thread::sleep(duration),
        &mut |line| println!("{line}"),
    ) {
        Ok(()) => 0,
        Err(message) => {
            eprintln!("error: {message}");
            1
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn checkout() -> &'static Path {
        Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../.."))
    }

    #[test]
    fn the_locale_files_of_the_checkout_are_valid() {
        let (codes, errors) =
            contract::validate_all_locales(&checkout().join(contract::LOCALES_DIR))
                .expect("the locale files load");
        assert_eq!(codes.len(), 11, "{codes:?}");
        assert!(errors.is_empty(), "{}", errors.join("\n"));
    }

    #[test]
    fn the_commands_take_the_arguments_of_their_script() {
        assert_eq!(check_main(checkout(), &[OsString::from("x")]), USAGE);
        assert_eq!(
            generate_main(checkout(), &[OsString::from("--force")]),
            USAGE
        );
    }
}
