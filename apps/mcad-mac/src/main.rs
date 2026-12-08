//! mcad-mac: native app shell. Opens the CrustaceanCAD desktop shell; `--smoke` draws one frame and exits.

fn main() -> std::process::ExitCode {
    let smoke = std::env::args().any(|a| a == "--smoke");
    match mcad_app::run(smoke) {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("mcad-mac: {e}");
            std::process::ExitCode::FAILURE
        }
    }
}
