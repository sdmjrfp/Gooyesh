//! Platform services for Gooyesh.
//!
//! This crate holds adapters that talk to the operating system. Business logic
//! lives in `gooyesh-core`; the Tauri shell wires both together.

pub mod credentials;
