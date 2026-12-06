//! The runner of the X tools of a session (xprop, import, xdotool; port of `createXTool›).
//! Display and authority come from the session manifest only, and the display proof
//! (`display::assert_private_display›, the proof the specs use before a native capture) sees
//! that environment before the program runs; when it refuses, nothing runs. The proof, the
//! program runner and the manifest are parameters, so a test needs neither a display nor a
//! process. A runner without its proof cannot be built: the proof is an argument.

use serde_json::Value;

use super::{
    env::{display_env_of, display_environment},
    Env,
};
use crate::display::DisplayEnv;

/// The timeout of an X tool unless the caller names one.
pub const TOOL_TIMEOUT_MS: u64 = 15_000;

/// How one program is run: its whole environment and the time it may take.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ToolRun {
    pub env: Env,
    pub timeout_ms: u64,
}

/// What a program wrote when it exited 0.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ToolOutput {
    pub stdout: String,
    pub stderr: String,
}

/// A program that did not exit 0 or did not run. `exit_code› is the nonzero code of a
/// program that ran and said no (an unknown window); `None› for a timeout or a program that
/// could not be started.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ToolError {
    pub message: String,
    pub exit_code: Option<i32>,
    pub stderr: String,
}

impl From<String> for ToolError {
    fn from(message: String) -> Self {
        Self {
            message,
            exit_code: None,
            stderr: String::new(),
        }
    }
}

type Manifest = Box<dyn Fn() -> Value + Send + Sync>;
type Prove = Box<dyn Fn(&DisplayEnv) -> Result<(), String> + Send + Sync>;
type Execute =
    Box<dyn Fn(&str, &[String], &ToolRun) -> Result<ToolOutput, ToolError> + Send + Sync>;

pub struct XTool {
    manifest: Manifest,
    search_path: String,
    prove: Prove,
    execute: Execute,
    timeout_ms: u64,
}

impl XTool {
    pub fn new(
        manifest: impl Fn() -> Value + Send + Sync + 'static,
        search_path: &str,
        prove: impl Fn(&DisplayEnv) -> Result<(), String> + Send + Sync + 'static,
        execute: impl Fn(&str, &[String], &ToolRun) -> Result<ToolOutput, ToolError>
            + Send
            + Sync
            + 'static,
        timeout_ms: u64,
    ) -> Self {
        Self {
            manifest: Box::new(manifest),
            search_path: search_path.to_owned(),
            prove: Box::new(prove),
            execute: Box::new(execute),
            timeout_ms,
        }
    }

    /// The manifest of the session now.
    pub fn manifest(&self) -> Value {
        (self.manifest)()
    }

    /// Runs `command› with the environment of the manifest's private display, after the proof
    /// that it is one. `timeout_ms› replaces the timeout of the runner for this call.
    pub fn run(
        &self,
        command: &str,
        args: &[String],
        timeout_ms: Option<u64>,
    ) -> Result<ToolOutput, ToolError> {
        let env = display_environment(&self.manifest(), &self.search_path)?;
        (self.prove)(&display_env_of(&env))?;
        let run = ToolRun {
            env,
            timeout_ms: timeout_ms.unwrap_or(self.timeout_ms),
        };
        (self.execute)(command, args, &run)
    }
}

#[cfg(test)]
mod tests;
