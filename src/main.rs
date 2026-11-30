//! `planner-server` binary — the service composition root.
//!
//! G5 wires config / TLS / auth / rate limiting / storage / API here and
//! serves until graceful shutdown. Until then: version banner only.
//! **No business logic in this file** (AGENTS.md §3).

fn main() {
    println!(
        "planner-server {} — scaffolding; see TASKS.md",
        env!("CARGO_PKG_VERSION")
    );
}
