//! A sample plugin. It adds `SAMPLEHELLO`, which asks for a name and keeps it in the session
//! scratch list. It shows the shape of a plugin and is the plugin the tests load.

use mcad_cmd::{Outcome, Session};

use crate::{API_VERSION, Plugin, PluginInfo, Registrar};

/// The sample plugin.
pub struct SamplePlugin;

impl Plugin for SamplePlugin {
    fn info(&self) -> PluginInfo {
        PluginInfo {
            name: "sample".into(),
            version: "0.1.0".into(),
            api_version: API_VERSION,
        }
    }

    fn register(&self, reg: &mut Registrar) {
        reg.command("SAMPLEHELLO", hello);
    }
}

fn hello(s: &mut Session, text: &str) -> Outcome {
    if text.is_empty() {
        return Outcome::Ask("Enter a name:".into());
    }
    s.scratch().push(text.to_string());
    Outcome::Done
}
