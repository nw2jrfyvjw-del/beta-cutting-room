//! fix15a (C15-04, C15-05): one open job database in memory.
//!
//! Before, every command sent the whole project into Rust as JSON and got the whole project
//! back (31.6 MB per change with 200 orders). A session keeps the project; a command sends only
//! the command and returns its answer and a [`Delta`] of what it changed, which the browser
//! store writes record by record. A command that fails leaves the project as it was.
use crate::delta::{self, Delta};
use crate::model::{Command, Project, Request};
use anyhow::Result;
use serde_json::Value;

pub struct Session {
    project: Project,
}

impl Session {
    /// Open a project: the same check (and the same upgrades of old records) as the `validate`
    /// command. Returns the session and the changes the upgrades made, if any, to store them.
    pub fn open(project: Project, user: &str, now: u64) -> Result<(Self, Option<Delta>)> {
        let mut s = Self { project };
        let (_, d) = s.request(Command::Validate, user, now)?;
        Ok((s, d))
    }
    /// Run one command. Returns its answer and, when the project changed (a new revision), what
    /// changed.
    pub fn request(
        &mut self,
        command: Command,
        user: &str,
        now: u64,
    ) -> Result<(Value, Option<Delta>)> {
        let r = crate::execute(Request {
            project: self.project.clone(),
            command,
            user: user.into(),
            now,
        })?;
        if r.project.revision == self.project.revision {
            return Ok((r.data, None));
        }
        let d = delta::diff(&self.project, &r.project);
        self.project = r.project;
        Ok((r.data, Some(d)))
    }
    /// Apply changes made elsewhere (the shared server) from this project's revision.
    pub fn apply(&mut self, d: &Delta) -> Result<()> {
        let mut next = self.project.clone();
        delta::apply(&mut next, d)?;
        self.project = next;
        Ok(())
    }
    pub fn project(&self) -> &Project {
        &self.project
    }
    pub fn into_project(self) -> Project {
        self.project
    }
}
