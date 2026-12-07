//! The Rust plugin API (P9.6): the sample plugin, and the checks that refuse a bad plugin.

use mcad_plugin::sample::SamplePlugin;
use mcad_plugin::{
    API_VERSION, Outcome, Plugin, PluginError, PluginHost, PluginInfo, Registrar, Session,
};

fn noop(_: &mut Session, _: &str) -> Outcome {
    Outcome::Done
}

struct Custom {
    name: &'static str,
    api: u32,
    commands: Vec<&'static str>,
}

impl Plugin for Custom {
    fn info(&self) -> PluginInfo {
        PluginInfo {
            name: self.name.into(),
            version: "1".into(),
            api_version: self.api,
        }
    }
    fn register(&self, reg: &mut Registrar) {
        for c in &self.commands {
            reg.command(c, noop);
        }
    }
}

fn session_with_line() -> Session {
    let mut s = Session::new();
    s.register("LINE", noop);
    s
}

#[test]
fn the_sample_plugin_adds_a_command_that_runs() {
    let mut s = Session::new();
    let mut host = PluginHost::new();
    host.load(&SamplePlugin, &mut s).expect("loads");
    assert_eq!(host.loaded()[0].name, "sample");
    assert!(s.has_command("SAMPLEHELLO"));
    assert_eq!(s.input("SAMPLEHELLO"), Outcome::Ask("Enter a name:".into()));
    assert_eq!(s.input("Ana"), Outcome::Done);
    assert_eq!(s.scratch().clone(), vec!["Ana".to_string()]);
}

#[test]
fn a_plugin_for_another_api_version_is_refused() {
    let mut s = Session::new();
    let p = Custom {
        name: "old",
        api: API_VERSION + 1,
        commands: vec!["OLDCMD"],
    };
    let err = PluginHost::new().load(&p, &mut s).expect_err("refused");
    assert!(matches!(err, PluginError::ApiMismatch { found, .. } if found == API_VERSION + 1));
    assert!(
        !s.has_command("OLDCMD"),
        "nothing is added from a refused plugin"
    );
}

#[test]
fn a_duplicate_plugin_name_is_refused() {
    let mut s = Session::new();
    let mut host = PluginHost::new();
    host.load(&SamplePlugin, &mut s).expect("loads");
    let err = host.load(&SamplePlugin, &mut s).expect_err("refused");
    assert_eq!(err, PluginError::DuplicatePlugin("sample".into()));
}

#[test]
fn a_command_clash_refuses_the_whole_plugin() {
    let mut s = session_with_line();
    let p = Custom {
        name: "clash",
        api: API_VERSION,
        commands: vec!["ARCX", "line"],
    };
    let err = PluginHost::new().load(&p, &mut s).expect_err("refused");
    assert!(matches!(err, PluginError::CommandConflict { ref command, .. } if command == "line"));
    assert!(
        !s.has_command("ARCX"),
        "no command from a refused plugin is added"
    );
}

#[test]
fn a_command_repeated_inside_one_plugin_is_refused() {
    let mut s = Session::new();
    let p = Custom {
        name: "twice",
        api: API_VERSION,
        commands: vec!["MYCMD", "mycmd"],
    };
    assert!(matches!(
        PluginHost::new().load(&p, &mut s),
        Err(PluginError::CommandConflict { .. })
    ));
}

#[test]
fn an_empty_name_is_refused() {
    let mut s = Session::new();
    let p = Custom {
        name: "  ",
        api: API_VERSION,
        commands: vec![],
    };
    assert_eq!(
        PluginHost::new().load(&p, &mut s),
        Err(PluginError::EmptyName)
    );
}

#[test]
fn a_longer_name_that_starts_with_an_existing_one_is_allowed() {
    let mut s = session_with_line();
    let p = Custom {
        name: "extra",
        api: API_VERSION,
        commands: vec!["LINEX"],
    };
    PluginHost::new().load(&p, &mut s).expect("loads");
    assert!(s.has_command("LINEX"));
}
