//! What a step gets (port of `context` and `command` of `e2e/gpui/gpui-e2e.js`): the
//! session's commands through a [`Control`], the spec's name, the session's evidence folder,
//! its manifest read anew, `halt`, `restart` and `seed`, and a state of the spec's own that
//! starts empty with each spec.

use std::{
    any::Any,
    path::{Path, PathBuf},
};

use serde_json::Value;

use super::{select::Check, snap::Snap};
use crate::session_files;

/// The commands of one session, one at a time: `command(name, args)` is the value of the
/// `gpui:control` command `name` of the session, or why it failed.
pub trait Control {
    fn command(&mut self, name: &str, args: &[String]) -> Result<Value, String>;
}

/// The context of a step.
pub struct Cx<'a> {
    control: &'a mut dyn Control,
    /// The name of the running spec (the tests of the runner read it).
    #[allow(dead_code)]
    pub spec: String,
    /// The session's evidence folder (`artifacts/gpui-control/<session>/`).
    pub evidence: PathBuf,
    root: PathBuf,
    state: Option<Box<dyn Any>>,
}

impl<'a> Cx<'a> {
    /// The context of a spec: its state starts empty.
    pub fn new(control: &'a mut dyn Control, spec: &str, evidence: &Path, root: &Path) -> Self {
        Self {
            control,
            spec: spec.to_owned(),
            evidence: evidence.to_path_buf(),
            root: root.to_path_buf(),
            state: None,
        }
    }

    /// The session's commands, for the evidence of a failed step.
    pub fn control(&mut self) -> &mut dyn Control {
        self.control
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    /// The value of one command of the session.
    pub fn cmd(&mut self, name: &str, args: &[&str]) -> Check<Snap> {
        let args: Vec<String> = args.iter().map(|arg| (*arg).to_owned()).collect();
        self.control.command(name, &args).map(Snap)
    }

    /// An input command: the snapshot its answer carries, taken once the application was idle.
    pub fn input(&mut self, name: &str, args: &[&str]) -> Check<Snap> {
        Ok(self.cmd(name, args)?.part("snapshot"))
    }

    /// The snapshot of `probe`.
    pub fn probe(&mut self) -> Check<Snap> {
        Ok(self.cmd("probe", &[])?.part("snapshot"))
    }

    /// `locate <name>`: `{command, name, bounds, center}`; an error when the last frame did not
    /// draw the target.
    pub fn locate(&mut self, name: &str) -> Check<Snap> {
        self.cmd("locate", &[name])
    }

    /// The session's `session.json`, read anew (`halt` and `restart` change `appPid`).
    pub fn manifest(&self) -> Check<Value> {
        session_files::read_manifest(&self.evidence)
    }

    /// The application stopped alone, so the session's `media.db` can be read.
    pub fn halt(&mut self) -> Check<Snap> {
        self.cmd("halt", &[])
    }

    /// The application again on the same profile and media.
    pub fn restart(&mut self, timeout_ms: Option<u64>) -> Check<Snap> {
        match timeout_ms {
            Some(ms) => self.cmd("restart", &[&ms.to_string()]),
            None => self.cmd("restart", &[]),
        }
    }

    /// Writes the generated seed `large:<n>` into the session's empty media directory.
    pub fn seed(&mut self, seed: &str) -> Check<usize> {
        let manifest = self.manifest()?;
        session_files::seed_session_media(&self.root, &manifest, seed, None)
    }

    /// The state of the running spec, made with `T::default()` on first use.
    pub fn state<T: Default + 'static>(&mut self) -> &mut T {
        if !self.state.as_ref().is_some_and(|state| state.is::<T>()) {
            self.state = Some(Box::new(T::default()));
        }
        self.state
            .as_mut()
            .and_then(|state| state.downcast_mut::<T>())
            .expect("the state was just set to this type")
    }
}
