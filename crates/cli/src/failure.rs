// SPDX-License-Identifier: GPL-3.0-or-later
//! The three ways a run can fail.
//!
//! Each prints as `error: KIND` on its own line, then one labelled line for
//! each thing wrong, so that a program can pick out the ones it wants.

/// Why a run gave no result.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Failure {
    /// An input can't be turned into a fact or question.
    Unreadable(String),
    /// The closest fit found misses some facts: its `unmet:`, `stopped:` and
    /// `hint:` lines.
    Unmet(String),
    /// An answer depends on something the facts leave free: its `free:` and
    /// `hint:` lines.
    Free(String),
}

impl Failure {
    /// What the program exits with: 2 for input it can't read, as for a
    /// mistake in the command line, and 1 otherwise.
    pub fn status(&self) -> u8 {
        match self {
            Failure::Unreadable(_) => 2,
            Failure::Unmet(_) | Failure::Free(_) => 1,
        }
    }

    /// The text for stderr, without a final newline.
    pub fn text(&self) -> String {
        match self {
            Failure::Unreadable(why) => format!("error: unreadable\nunreadable: {why}"),
            Failure::Unmet(lines) => format!("error: unmet\n{lines}"),
            Failure::Free(lines) => format!("error: free\n{lines}"),
        }
    }
}

impl From<String> for Failure {
    fn from(why: String) -> Self {
        Failure::Unreadable(why)
    }
}

impl From<&str> for Failure {
    fn from(why: &str) -> Self {
        Failure::Unreadable(why.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_failure_names_its_kind_first() {
        let read = Failure::from("load.bc: no unit");
        assert_eq!(
            read.text(),
            "error: unreadable\nunreadable: load.bc: no unit"
        );
        assert_eq!(read.status(), 2);
        let unmet = Failure::Unmet("unmet: a\nstopped: b".into());
        assert_eq!(unmet.text().lines().next(), Some("error: unmet"));
        assert_eq!(unmet.status(), 1);
        assert_eq!(Failure::Free("free: c".into()).status(), 1);
    }
}
