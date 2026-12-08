//! Drives the server with protocol messages, as an agent host would.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use crustacean_mcp::{Server, json::Json};

fn call(s: &mut Server, id: u32, name: &str, args: Json) -> Json {
    let msg = Json::obj([
        ("jsonrpc", Json::str("2.0")),
        ("id", Json::Num(f64::from(id))),
        ("method", Json::str("tools/call")),
        (
            "params",
            Json::obj([("name", Json::str(name)), ("arguments", args)]),
        ),
    ]);
    s.handle_line(&msg.to_string())
        .unwrap()
        .get("result")
        .unwrap()
        .clone()
}

fn text(r: &Json) -> String {
    r.get("content")
        .and_then(|c| match c {
            Json::Arr(a) => a.first(),
            _ => None,
        })
        .and_then(|c| c.get("text"))
        .and_then(Json::as_str)
        .unwrap()
        .to_string()
}

#[test]
fn handshake_lists_tools_and_ignores_notifications() {
    let mut s = Server::new();
    let init = s
        .handle_line(r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-03-26"}}"#)
        .unwrap();
    let v = init.get("result").unwrap();
    assert_eq!(
        v.get("protocolVersion").and_then(Json::as_str),
        Some("2025-03-26")
    );
    assert!(
        s.handle_line(r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#)
            .is_none()
    );
    let list = s
        .handle_line(r#"{"jsonrpc":"2.0","id":2,"method":"tools/list"}"#)
        .unwrap();
    assert!(list.to_string().contains("run_commands"));
    let bad = s
        .handle_line(r#"{"jsonrpc":"2.0","id":3,"method":"nope"}"#)
        .unwrap();
    assert!(bad.to_string().contains("-32601"));
    assert!(
        s.handle_line("not json")
            .unwrap()
            .to_string()
            .contains("-32700")
    );
}

#[test]
fn an_agent_can_draw_query_and_save() {
    let mut s = Server::new();
    let r = call(
        &mut s,
        1,
        "run_commands",
        Json::obj([("script", Json::str("LINE\n0,0\n4,3\n<enter>"))]),
    );
    assert_eq!(r.get("isError"), Some(&Json::Bool(false)));
    let sum = Json::parse(&text(&call(&mut s, 2, "drawing_summary", Json::obj([])))).unwrap();
    assert_eq!(sum.get("entities").and_then(Json::as_usize), Some(1));
    let list = text(&call(
        &mut s,
        3,
        "list_entities",
        Json::obj([("type", Json::str("LINE"))]),
    ));
    assert!(list.contains("\"LINE\""));
    let path = std::env::temp_dir().join(format!("crustacean-mcp-{}.dxf", std::process::id()));
    let path = path.to_string_lossy().into_owned();
    let r = call(
        &mut s,
        4,
        "save_drawing",
        Json::obj([("path", Json::str(path.clone()))]),
    );
    assert_eq!(r.get("isError"), Some(&Json::Bool(false)));
    call(&mut s, 5, "new_drawing", Json::obj([]));
    call(
        &mut s,
        6,
        "open_drawing",
        Json::obj([("path", Json::str(path))]),
    );
    let sum = Json::parse(&text(&call(&mut s, 7, "drawing_summary", Json::obj([])))).unwrap();
    assert_eq!(sum.get("entities").and_then(Json::as_usize), Some(1));
}

#[test]
fn failures_come_back_as_tool_errors() {
    let mut s = Server::new();
    let r = call(
        &mut s,
        1,
        "run_commands",
        Json::obj([("script", Json::str("NOSUCHTHING"))]),
    );
    assert_eq!(r.get("isError"), Some(&Json::Bool(true)));
    assert!(text(&r).contains("ERROR"));
    let r = call(&mut s, 2, "open_drawing", Json::obj([]));
    assert_eq!(r.get("isError"), Some(&Json::Bool(true)));
    let r = call(&mut s, 3, "bogus", Json::obj([]));
    assert_eq!(r.get("isError"), Some(&Json::Bool(true)));
}
