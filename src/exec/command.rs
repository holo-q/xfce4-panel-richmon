//! Command spawning and output capture

use std::process::{Command, Stdio};
use std::io::Read;
use anyhow::Result;

pub struct CommandRunner;

impl CommandRunner {
    /// Spawn a command and call the callback with the result
    ///
    /// Runs the command asynchronously using glib's spawn mechanism
    /// to avoid blocking the GTK main loop.
    #[tracing::instrument(skip_all, fields(command = %command))]
    pub fn spawn<F>(command: &str, callback: F)
    where
        F: FnOnce(Result<String>) + 'static,
    {
        let command = command.to_string();

        // Use glib's thread pool to run command without blocking UI
        glib::MainContext::default().spawn_local(async move {
            let result = Self::run_command(&command);
            callback(result);
        });
    }

    /// Run a command synchronously and capture output
    #[tracing::instrument]
    fn run_command(command: &str) -> Result<String> {
        let output = Command::new("sh")
            .args(["-c", command])
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .output()?;

        if output.status.success() {
            Ok(String::from_utf8_lossy(&output.stdout).to_string())
        } else {
            let stderr = String::from_utf8_lossy(&output.stderr);
            anyhow::bail!("Command failed: {}", stderr)
        }
    }

    /// Spawn a click command (fire-and-forget)
    #[tracing::instrument]
    pub fn spawn_click(command: &str) {
        let command = command.to_string();

        std::thread::spawn(move || {
            let _ = Command::new("sh")
                .args(["-c", &command])
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn();
        });
    }
}
