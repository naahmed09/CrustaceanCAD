//! mcad-win: native app shell. Opens the RustCad desktop shell; `--smoke` draws one frame and exits.

fn main() -> std::process::ExitCode {
    let smoke = std::env::args().any(|a| a == "--smoke");
    match mcad_app::run(smoke) {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("mcad-win: {e}");
            std::process::ExitCode::FAILURE
        }
    }
}
