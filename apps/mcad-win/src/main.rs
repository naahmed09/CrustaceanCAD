//! mcad-win: native app shell. Phase 0 opens an empty window; `--smoke` draws one frame and exits.

fn main() -> std::process::ExitCode {
    let smoke = std::env::args().any(|a| a == "--smoke");
    let options = mcad_ui::WindowOptions {
        title: "Meridian CAD".into(),
        smoke,
    };
    match mcad_ui::run_empty_window(options) {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("mcad-win: {e}");
            std::process::ExitCode::FAILURE
        }
    }
}
