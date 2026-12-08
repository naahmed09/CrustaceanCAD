//! `crustacean-mcp`: the MCP server, on standard input and output.

use std::process::ExitCode;

fn main() -> ExitCode {
    let stdin = std::io::stdin();
    let stdout = std::io::stdout();
    match crustacean_mcp::Server::new().serve(stdin.lock(), stdout.lock()) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("crustacean-mcp: {e}");
            ExitCode::FAILURE
        }
    }
}
