//! Running programs for the commands that look at the machine or start something beyond editing a
//! config file: `brew list sbrs`, `git ls-remote`, and the upgrade command `upgrade --run` starts.
//!
//! Everything goes through the [`Runner`] an `Env` holds, so a test hands the
//! code a runner that answers from a script and records what it was asked to run. No test starts a
//! real program through it.

use std::fmt;
use std::io;
use std::process::{Command, ExitStatus, Stdio};

use super::external::Cmd;

/// Error returned when a [`Runner`] cannot start or complete an external command.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum RunError {
    /// Spawning the external command failed.
    #[error("cannot run `{command}`: {source:#}")]
    Spawn {
        /// Human-readable command line that failed to start.
        command: String,
        /// Underlying operating system spawn error.
        #[source]
        source: io::Error,
    },
    /// The command started and exited with a non-zero status.
    #[error("`{command}` exited with {status}")]
    ExitStatus {
        /// Human-readable command line that failed.
        command: String,
        /// Non-zero exit status reported by the child process.
        status: ExitStatus,
    },
    /// The runner refused to execute the command (for example, [`NoRunner`] in tests).
    #[error("`{command}` was not run: {reason}")]
    Skipped {
        /// Human-readable command line that was not started.
        command: String,
        /// Explanation of why execution was skipped.
        reason: String,
    },
}

/// Runs programs on behalf of `upgrade`.
pub trait Runner: fmt::Debug + Send + Sync {
    /// Runs `cmd` with this program's terminal, so the person sees what it prints, and waits.
    ///
    /// # Errors
    ///
    /// Returns [`RunError::Spawn`] when the program cannot be started, [`RunError::ExitStatus`]
    /// when it exits with a non-zero status, or [`RunError::Skipped`] when a test runner declines
    /// to execute external commands.
    fn run(&self, cmd: &Cmd) -> Result<(), RunError>;

    /// What `cmd` writes to standard output when it exits with status 0. Nothing is shown and
    /// nothing is read from the terminal. `None` when the program cannot be started or fails.
    fn output(&self, cmd: &Cmd) -> Option<String>;
}

/// The runner of the real program: starts the processes.
#[derive(Clone, Copy, Debug, Default)]
pub struct SystemRunner;

impl Runner for SystemRunner {
    fn run(&self, cmd: &Cmd) -> Result<(), RunError> {
        let mut command = Command::new(&cmd.program);
        command.args(&cmd.args);
        if let Some(cwd) = &cmd.cwd {
            command.current_dir(cwd);
        }
        let status = command.status().map_err(|source| RunError::Spawn {
            command: cmd.display(),
            source,
        })?;
        if status.success() {
            Ok(())
        } else {
            Err(RunError::ExitStatus {
                command: cmd.display(),
                status,
            })
        }
    }

    fn output(&self, cmd: &Cmd) -> Option<String> {
        let mut command = Command::new(&cmd.program);
        command
            .args(&cmd.args)
            .stdin(Stdio::null())
            .stderr(Stdio::null())
            // `git` asks for a password on the terminal when a repository wants one; a lookup
            // must fail instead of waiting for it.
            .env("GIT_TERMINAL_PROMPT", "0");
        if let Some(cwd) = &cmd.cwd {
            command.current_dir(cwd);
        }
        let output = command.output().ok()?;
        output
            .status
            .success()
            .then(|| String::from_utf8_lossy(&output.stdout).into_owned())
    }
}

/// The runner of an environment built for a test: it starts nothing and finds nothing.
#[derive(Clone, Copy, Debug, Default)]
pub struct NoRunner;

impl Runner for NoRunner {
    fn run(&self, cmd: &Cmd) -> Result<(), RunError> {
        Err(RunError::Skipped {
            command: cmd.display(),
            reason: "this is a test".to_owned(),
        })
    }

    fn output(&self, _cmd: &Cmd) -> Option<String> {
        None
    }
}

#[cfg(test)]
mod tests {
    use std::error::Error;
    use std::path::PathBuf;

    use super::*;

    #[test]
    fn no_runner_returns_typed_skipped_error() {
        let cmd = Cmd {
            program: PathBuf::from("echo"),
            args: vec!["hello".to_owned()],
            cwd: None,
        };
        let err = NoRunner.run(&cmd).expect_err("NoRunner should skip");
        assert!(matches!(err, RunError::Skipped { .. }));
        assert!(err.to_string().contains("was not run: this is a test"));
    }

    #[test]
    fn system_runner_preserves_io_error_source_on_spawn_failure() {
        let cmd = Cmd {
            program: PathBuf::from("/nonexistent-mcp-dock-test-binary-42"),
            args: Vec::new(),
            cwd: None,
        };
        let err = SystemRunner
            .run(&cmd)
            .expect_err("missing binary must fail");
        assert!(matches!(err, RunError::Spawn { .. }));
        assert!(
            err.source().is_some(),
            "Spawn error must preserve io::Error source"
        );
    }
}
