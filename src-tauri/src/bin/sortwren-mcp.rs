//! The helper that an agent starts to reach Sortwren. For now it only says its
//! version: this is the trial of how a second program gets into the packages.
//! Standard output will carry the agent's protocol, so nothing else is printed.

fn main() {
    println!("sortwren-mcp {}", env!("CARGO_PKG_VERSION"));
}
