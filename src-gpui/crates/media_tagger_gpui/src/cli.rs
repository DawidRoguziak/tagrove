//! Command line of the binary.
//!
//! `media_tagger_gpui` starts the application, `--identifier` prints the identifier
//! baked into the binary, and `--scenario <id>` starts the application in a named
//! comparison state (`crate::scenario`). Everything else is refused, so a mistyped
//! flag never starts the application in its default state.
//!
//! A build for the E2E profile also knows `--control`, which starts the E2E control
//! surface (`crate::control`, ADR 0053). Every other build refuses it as an unknown
//! argument, like any other text: the flag is not part of its command line.

use std::fmt::{Display, Formatter};

pub const IDENTIFIER_FLAG: &str = "--identifier";
pub const SCENARIO_FLAG: &str = "--scenario";
pub const CONTROL_FLAG: &str = "--control";

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Command {
    /// Print the baked identifier and exit; touches neither a display nor the disk.
    PrintIdentifier,
    /// Start the application, in the named scenario when one is given, and with the
    /// E2E control surface when `control` is set.
    Run {
        scenario: Option<String>,
        control: bool,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CliError {
    /// `--scenario` without an id.
    MissingScenarioId,
    /// An argument next to `--identifier`, or a second `--scenario` or `--control`.
    Conflict(String),
    Unknown(String),
}

impl Display for CliError {
    fn fmt(&self, f: &mut Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::MissingScenarioId => write!(f, "{SCENARIO_FLAG} needs a scenario id"),
            Self::Conflict(argument) => {
                write!(
                    f,
                    "argument {argument:?} cannot be combined with the others"
                )
            }
            Self::Unknown(argument) => write!(
                f,
                "unknown argument {argument:?}; expected {IDENTIFIER_FLAG} or {SCENARIO_FLAG} <id>"
            ),
        }
    }
}

impl std::error::Error for CliError {}

/// Parses the arguments after the program name, for this build: `--control` is known
/// only where the control surface is built in ([`crate::control::BUILT_IN`]).
pub fn parse(arguments: impl IntoIterator<Item = String>) -> Result<Command, CliError> {
    parse_for(arguments, crate::control::BUILT_IN)
}

/// [`parse`] for a build with or without the control surface.
pub fn parse_for(
    arguments: impl IntoIterator<Item = String>,
    control_built_in: bool,
) -> Result<Command, CliError> {
    let mut arguments = arguments.into_iter();
    let mut scenario = None;
    let mut control = false;
    let mut first = true;
    while let Some(argument) = arguments.next() {
        match argument.as_str() {
            IDENTIFIER_FLAG if first => {
                return match arguments.next() {
                    None => Ok(Command::PrintIdentifier),
                    Some(extra) => Err(CliError::Conflict(extra)),
                };
            }
            IDENTIFIER_FLAG => return Err(CliError::Conflict(argument)),
            SCENARIO_FLAG if scenario.is_some() => return Err(CliError::Conflict(argument)),
            SCENARIO_FLAG => {
                let id = arguments
                    .next()
                    .filter(|id| !id.is_empty() && !id.starts_with('-'))
                    .ok_or(CliError::MissingScenarioId)?;
                scenario = Some(id);
            }
            CONTROL_FLAG if control_built_in && control => {
                return Err(CliError::Conflict(argument))
            }
            CONTROL_FLAG if control_built_in => control = true,
            _ => return Err(CliError::Unknown(argument)),
        }
        first = false;
    }
    Ok(Command::Run { scenario, control })
}

#[cfg(test)]
mod tests {
    use super::{parse, parse_for, CliError, Command};

    fn parsed(arguments: &[&str]) -> Result<Command, CliError> {
        parse(arguments.iter().map(|argument| (*argument).to_owned()))
    }

    /// The command line of a build with the control surface.
    fn parsed_with_control(arguments: &[&str]) -> Result<Command, CliError> {
        parse_for(
            arguments.iter().map(|argument| (*argument).to_owned()),
            true,
        )
    }

    #[test]
    fn no_argument_starts_the_application_in_its_default_state() {
        assert_eq!(
            parsed(&[]),
            Ok(Command::Run {
                scenario: None,
                control: false
            })
        );
    }

    /// The build under test is the dev profile's unless the E2E identifier was baked
    /// in: its command line knows the flag exactly when the surface is built in.
    #[test]
    fn this_build_knows_the_control_flag_only_when_the_surface_is_built_in() {
        let outcome = parsed(&["--control"]);
        if crate::control::BUILT_IN {
            assert_eq!(
                outcome,
                Ok(Command::Run {
                    scenario: None,
                    control: true
                })
            );
        } else {
            assert_eq!(outcome, Err(CliError::Unknown("--control".to_owned())));
        }
    }

    #[test]
    fn a_build_without_the_surface_refuses_the_control_flag_as_unknown() {
        let without = |arguments: &[&str]| {
            parse_for(
                arguments.iter().map(|argument| (*argument).to_owned()),
                false,
            )
        };
        assert_eq!(
            without(&["--control"]),
            Err(CliError::Unknown("--control".to_owned()))
        );
        assert_eq!(
            without(&["--scenario", "shell-empty", "--control"]),
            Err(CliError::Unknown("--control".to_owned()))
        );
    }

    #[test]
    fn a_build_with_the_surface_takes_the_control_flag_once_beside_a_scenario() {
        assert_eq!(
            parsed_with_control(&["--control"]),
            Ok(Command::Run {
                scenario: None,
                control: true
            })
        );
        for arguments in [
            &["--control", "--scenario", "gallery-default"][..],
            &["--scenario", "gallery-default", "--control"],
        ] {
            assert_eq!(
                parsed_with_control(arguments),
                Ok(Command::Run {
                    scenario: Some("gallery-default".to_owned()),
                    control: true
                }),
                "{arguments:?}"
            );
        }
        assert_eq!(
            parsed_with_control(&["--control", "--control"]),
            Err(CliError::Conflict("--control".to_owned()))
        );
        assert_eq!(
            parsed_with_control(&["--identifier", "--control"]),
            Err(CliError::Conflict("--control".to_owned()))
        );
        assert_eq!(
            parsed_with_control(&["--control", "--identifier"]),
            Err(CliError::Conflict("--identifier".to_owned()))
        );
        for argument in ["--control=1", "--Control", "control"] {
            assert_eq!(
                parsed_with_control(&[argument]),
                Err(CliError::Unknown(argument.to_owned())),
                "{argument}"
            );
        }
        // The flag takes no value: what follows it is an argument of its own.
        assert_eq!(
            parsed_with_control(&["--control", "on"]),
            Err(CliError::Unknown("on".to_owned()))
        );
    }

    #[test]
    fn identifier_flag_stands_alone() {
        assert_eq!(parsed(&["--identifier"]), Ok(Command::PrintIdentifier));
        assert_eq!(
            parsed(&["--identifier", "--scenario"]),
            Err(CliError::Conflict("--scenario".to_owned()))
        );
        assert_eq!(
            parsed(&["--scenario", "shell-empty", "--identifier"]),
            Err(CliError::Conflict("--identifier".to_owned()))
        );
    }

    #[test]
    fn scenario_flag_takes_exactly_one_id() {
        assert_eq!(
            parsed(&["--scenario", "shell-empty"]),
            Ok(Command::Run {
                scenario: Some("shell-empty".to_owned()),
                control: false
            })
        );
        for arguments in [
            &["--scenario"][..],
            &["--scenario", ""],
            &["--scenario", "--identifier"],
        ] {
            assert_eq!(
                parsed(arguments),
                Err(CliError::MissingScenarioId),
                "{arguments:?}"
            );
        }
        assert_eq!(
            parsed(&[
                "--scenario",
                "shell-empty",
                "--scenario",
                "shell-empty-light"
            ]),
            Err(CliError::Conflict("--scenario".to_owned()))
        );
    }

    #[test]
    fn anything_else_is_refused_with_its_text() {
        for argument in ["--help", "shell-empty", "--scenario=shell-empty", "-s"] {
            let error = parsed(&[argument]).expect_err("refused");

            assert_eq!(error, CliError::Unknown(argument.to_owned()));
            assert!(error.to_string().contains(argument), "{error}");
        }
        assert_eq!(
            parsed(&["--scenario", "shell-empty", "extra"]),
            Err(CliError::Unknown("extra".to_owned()))
        );
    }
}
