mod cli;
mod ipc;
mod mcp;
mod reference;
mod schema;

pub use cli::run_ctl;
pub use ipc::{Call, Server, listen};
pub use mcp::run_mcp;
