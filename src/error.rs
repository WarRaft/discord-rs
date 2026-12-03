//! The library's error: a key, where it was made, and its causes (a tree,
//! [`Error::print_tree`]).

use std::panic::Location;
use std::{fmt, sync::Arc};

#[derive(Debug, Clone)]
pub enum Cause {
    Any(Error),
    Std(Arc<dyn std::error::Error + Send + Sync>),
}

#[derive(Debug, Clone)]
pub struct Error {
    pub key: &'static str,
    pub causes: Vec<Cause>,
    pub file: &'static str,
    pub line: u32,
}

impl Error {
    #[track_caller]
    pub fn new(key: &'static str) -> Self {
        let loc = Location::caller();
        Self { key, causes: Vec::new(), file: loc.file(), line: loc.line() }
    }

    pub fn push_str(mut self, message: String) -> Self {
        self.causes.push(Cause::Std(Arc::new(std::io::Error::other(message))));
        self
    }

    pub fn push_std(mut self, cause: impl std::error::Error + Send + Sync + 'static) -> Self {
        self.causes.push(Cause::Std(Arc::new(cause)));
        self
    }

    /// The error and its causes as a tree, to stderr.
    pub fn print_tree(&self) {
        eprintln!("[ERROR] {}:{} - {}", self.file, self.line, self.key);
        self.print_causes("");
    }

    fn print_causes(&self, prefix: &str) {
        for (i, cause) in self.causes.iter().enumerate() {
            let last = i == self.causes.len() - 1;
            let branch = if last { "└── " } else { "├── " };
            let extension = if last { "    " } else { "│   " };
            match cause {
                Cause::Any(e) => {
                    eprintln!("{prefix}{branch}[{}:{}] {}", e.file, e.line, e.key);
                    e.print_causes(&format!("{prefix}{extension}"));
                }
                Cause::Std(e) => {
                    eprintln!("{prefix}{branch}{e}");
                    let mut source = e.source();
                    let mut depth = 0;
                    while let Some(err) = source {
                        eprintln!("{prefix}{extension}{}  ↳ {err}", "  ".repeat(depth));
                        source = err.source();
                        depth += 1;
                    }
                }
            }
        }
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "[{}:{}] {}", self.file, self.line, self.key)?;
        if !self.causes.is_empty() {
            write!(f, " (causes: {})", self.causes.len())?;
        }
        Ok(())
    }
}

impl std::error::Error for Error {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        self.causes.first().map(|c| match c {
            Cause::Any(e) => e as &dyn std::error::Error,
            Cause::Std(e) => e.as_ref() as &dyn std::error::Error,
        })
    }
}

macro_rules! from {
    ($t:ty, $key:literal) => {
        impl From<$t> for Error {
            #[track_caller]
            fn from(e: $t) -> Self {
                Error::new($key).push_std(e)
            }
        }
    };
}

from!(reqwest::Error, "reqwest");
from!(serde_json::Error, "serde_json");
from!(tokio_tungstenite::tungstenite::Error, "websocket");
from!(std::io::Error, "io");
