//! WASM plugins (P9.7): manifests, capabilities, the load flow and the sample plugin, run
//! through the test runtime.

use mcad_plugin::wasm::{
    Capability, Policy, SAMPLE_MANIFEST, SAMPLE_MODULE, WasmError, WasmHost, parse_manifest,
    sample_runtime,
};
use mcad_plugin::{Outcome, Session};

fn load(manifest: &str, policy: &Policy, s: &mut Session) -> Result<(), WasmError> {
    let mut rt = sample_runtime();
    WasmHost::load(manifest, SAMPLE_MODULE, policy, &mut rt, s, 1_000_000).map(|_| ())
}

#[test]
fn the_manifest_parses() {
    let m = parse_manifest(SAMPLE_MANIFEST).expect("parses");
    assert_eq!(m.name, "sample-wasm");
    assert_eq!(m.api_version, 1);
    assert!(m.capabilities.contains(&Capability::RegisterCommands));
    assert_eq!(m.commands.len(), 2);
}

#[test]
fn bad_manifests_are_refused() {
    assert!(
        matches!(parse_manifest("version = 1\napi = 1\n"), Err(WasmError::Manifest(m)) if m.contains("name"))
    );
    assert!(matches!(
        parse_manifest("name = a\nversion = 1\napi = 1\ncolour = red\n"),
        Err(WasmError::Manifest(_))
    ));
    assert!(
        matches!(parse_manifest("name = a\nversion = 1\napi = 1\ncapability = fly\n"), Err(WasmError::Manifest(m)) if m.contains("unknown capability"))
    );
    assert!(matches!(
        parse_manifest("name = a\nversion = 1\napi = x\n"),
        Err(WasmError::Manifest(_))
    ));
    assert!(matches!(
        parse_manifest("name = a\nversion = 1\napi = 1\ncommand = ONLYNAME\n"),
        Err(WasmError::Manifest(_))
    ));
    assert!(matches!(
        parse_manifest("just words"),
        Err(WasmError::Manifest(_))
    ));
}

#[test]
fn the_sample_plugin_runs_its_command() {
    let mut s = Session::new();
    load(
        SAMPLE_MANIFEST,
        &Policy::deny_all().grant(Capability::RegisterCommands),
        &mut s,
    )
    .expect("loads");
    assert_eq!(s.input("SAMPLEWASM"), Outcome::Ask("Enter a name:".into()));
    assert_eq!(s.input("Ana"), Outcome::Done);
    assert_eq!(s.scratch().clone(), vec!["Ana".to_string()]);
}

#[test]
fn a_capability_the_policy_does_not_grant_refuses_the_plugin() {
    let mut s = Session::new();
    let policy = Policy::deny_all().grant(Capability::RegisterCommands);
    let manifest = format!("{SAMPLE_MANIFEST}capability = write_drawing\n");
    let err = load(&manifest, &policy, &mut s).expect_err("refused");
    assert!(matches!(
        err,
        WasmError::CapabilityDenied {
            capability: Capability::WriteDrawing,
            ..
        }
    ));
    assert!(
        !s.has_command("SAMPLEWASM"),
        "nothing is added from a refused plugin"
    );
}

#[test]
fn registering_commands_needs_the_register_capability() {
    let mut s = Session::new();
    let err = load(SAMPLE_MANIFEST, &Policy::deny_all(), &mut s).expect_err("refused");
    assert!(matches!(
        err,
        WasmError::CapabilityDenied {
            capability: Capability::RegisterCommands,
            ..
        }
    ));
}

#[test]
fn an_instance_only_sees_what_its_manifest_asked_for() {
    // The manifest does not ask for write_drawing, so the instance refuses SAMPLEWRITE even
    // though the policy would grant it.
    let mut s = Session::new();
    let policy = Policy::deny_all()
        .grant(Capability::RegisterCommands)
        .grant(Capability::WriteDrawing);
    load(SAMPLE_MANIFEST, &policy, &mut s).expect("loads");
    assert!(matches!(s.input("SAMPLEWRITE"), Outcome::Error(m) if m.contains("write_drawing")));
}

#[test]
fn an_instance_with_the_capability_can_use_it() {
    let mut s = Session::new();
    let policy = Policy::deny_all()
        .grant(Capability::RegisterCommands)
        .grant(Capability::WriteDrawing);
    let manifest = format!("{SAMPLE_MANIFEST}capability = write_drawing\n");
    load(&manifest, &policy, &mut s).expect("loads");
    assert_eq!(s.input("SAMPLEWRITE"), Outcome::Done);
}

#[test]
fn a_clash_with_an_existing_command_refuses_the_plugin() {
    let mut s = Session::new();
    s.register("SAMPLEWRITE", |_, _| Outcome::Done);
    let policy = Policy::deny_all().grant(Capability::RegisterCommands);
    assert!(matches!(
        load(SAMPLE_MANIFEST, &policy, &mut s),
        Err(WasmError::CommandConflict { command, .. }) if command == "SAMPLEWRITE"
    ));
    assert!(!s.has_command("SAMPLEWASM"));
}

#[test]
fn an_api_mismatch_is_refused() {
    let mut s = Session::new();
    let manifest = SAMPLE_MANIFEST.replace("api = 1", "api = 9");
    let policy = Policy::deny_all().grant(Capability::RegisterCommands);
    assert!(matches!(
        load(&manifest, &policy, &mut s),
        Err(WasmError::ApiMismatch {
            expected: 1,
            found: 9
        })
    ));
}

#[test]
fn an_unknown_module_is_a_runtime_error() {
    let mut s = Session::new();
    let mut rt = sample_runtime();
    let policy = Policy::deny_all().grant(Capability::RegisterCommands);
    let err = WasmHost::load(SAMPLE_MANIFEST, b"other", &policy, &mut rt, &mut s, 10)
        .expect_err("refused");
    assert!(matches!(err, WasmError::Runtime(_)));
}

#[test]
fn a_failing_export_reports_an_error_outcome() {
    // SAMPLEWASM calls `hello`, so a manifest that names a missing export fails on use.
    let mut s = Session::new();
    let manifest = "name = broken\nversion = 1\napi = 1\ncapability = register_commands\ncommand = BROKEN missing\n";
    let policy = Policy::deny_all().grant(Capability::RegisterCommands);
    load(manifest, &policy, &mut s).expect("loads");
    assert!(
        matches!(s.input("BROKEN"), Outcome::Error(m) if m.contains("no export named missing"))
    );
}
