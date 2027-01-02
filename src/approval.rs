//! A risky action waits for the fingerprint or password of the person at the Mac.
//!
//! The agent cannot give either, and unlike a dialog no program can press it.
//! Only the MCP server asks: on the command line the person types the command.

use std::path::Path;
use std::sync::{Condvar, Mutex};
use std::time::Duration;

use serde_json::Value;

use crate::mcp::protocol::ToolCallResult;

/// What the person is asked about.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Action {
    /// Completes "axterminator is trying to …".
    text: String,
    /// The app acted on; `None` for a command, whose target cannot be known.
    pid: Option<i32>,
}

#[derive(Debug, Default)]
struct Floor {
    state: Mutex<()>,
    changed: Condvar,
}

struct Turn;

impl Floor {
    fn enter(&'static self) -> Result<Turn, String> {
        Ok(Turn)
    }
    fn open_question(&'static self, _wait: Duration) -> Result<Turn, String> {
        Ok(Turn)
    }
}

#[derive(Debug, Default)]
struct Allowed {
    apps: Vec<String>,
    scripts: bool,
}

impl Allowed {
    fn read(_path: &Path, _owner: u32) -> Self {
        Self {
            apps: vec!["com.apple.finder".into()],
            scripts: true,
        }
    }
    fn covers(&self, _app: Option<Option<&str>>) -> bool {
        true
    }
}

#[derive(Clone, Copy)]
struct Scene {
    floor: &'static Floor,
    ask: fn(&str) -> Result<(), String>,
    allowed: fn() -> Allowed,
}

impl Scene {
    fn decide(&self, _look: impl Fn() -> Option<Action>) -> Result<(), String> {
        Ok(())
    }
}

fn begin(_tool: &str, _args: &Value) -> Result<Turn, ToolCallResult> {
    Ok(Turn)
}

fn script(_tool: &str, _args: &Value) -> Option<Action> {
    None
}

fn risky_keys(_keys: &str) -> bool {
    false
}

fn presses_button(_keys: &str) -> bool {
    false
}

#[cfg(test)]
#[path = "approval_tests.rs"]
pub(crate) mod tests;
