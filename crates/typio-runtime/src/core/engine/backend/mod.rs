//! Out-of-process, OS-sandboxed engine backend support.
//!
//! The registry owns concrete [`process::ProcessBackend`] values. Engines run
//! exclusively as isolated, Landlock-sandboxed worker processes speaking Typio
//! Engine Protocol v2 over a private `socketpair`.

mod convert;
pub mod engine_protocol;
pub mod process;
pub mod sandbox;
pub mod transport;

pub use process::ProcessBackend;
