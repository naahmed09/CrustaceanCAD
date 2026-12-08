//! crustacean-mcp: a Model Context Protocol server that lets an AI agent drive CrustaceanCAD.
//!
//! The server speaks JSON-RPC 2.0 over standard input and output, one message per line. It
//! owns one headless drawing session ([`crustacean_cli::Headless`]) and offers tools to open
//! and save files, run typed commands, and query entities.

pub mod json;

use crustacean_cli::Headless;
use json::Json;
use std::io::{BufRead, Write};

/// Protocol revision the server answers with when the client does not ask for another.
const PROTOCOL: &str = "2025-06-18";

/// The server state: one drawing session.
#[derive(Default)]
pub struct Server {
    session: Headless,
}

impl Server {
    /// A server with an empty drawing.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Reads messages from `input` until it ends, writing replies to `out`.
    ///
    /// # Errors
    /// An I/O error from reading or writing.
    pub fn serve(&mut self, input: impl BufRead, mut out: impl Write) -> std::io::Result<()> {
        for line in input.lines() {
            let line = line?;
            if line.trim().is_empty() {
                continue;
            }
            if let Some(reply) = self.handle_line(&line) {
                writeln!(out, "{reply}")?;
                out.flush()?;
            }
        }
        Ok(())
    }

    /// Handles one message. Returns the reply, or `None` for a notification.
    pub fn handle_line(&mut self, line: &str) -> Option<Json> {
        let msg = match Json::parse(line) {
            Ok(m) => m,
            Err(e) => return Some(error(Json::Null, -32700, &e)),
        };
        let id = msg.get("id").cloned();
        let method = msg.get("method").and_then(Json::as_str).unwrap_or("");
        let params = msg.get("params").cloned().unwrap_or(Json::Null);
        // A message without an id is a notification and gets no reply.
        let id = id?;
        Some(match self.dispatch(method, &params) {
            Ok(result) => Json::obj([
                ("jsonrpc", Json::str("2.0")),
                ("id", id),
                ("result", result),
            ]),
            Err((code, m)) => error(id, code, &m),
        })
    }

    fn dispatch(&mut self, method: &str, params: &Json) -> Result<Json, (i32, String)> {
        match method {
            "initialize" => {
                let version = params
                    .get("protocolVersion")
                    .and_then(Json::as_str)
                    .unwrap_or(PROTOCOL);
                Ok(Json::obj([
                    ("protocolVersion", Json::str(version)),
                    ("capabilities", Json::obj([("tools", Json::obj([]))])),
                    (
                        "serverInfo",
                        Json::obj([
                            ("name", Json::str("crustacean-mcp")),
                            ("version", Json::str(env!("CARGO_PKG_VERSION"))),
                        ]),
                    ),
                    ("instructions", Json::str(INSTRUCTIONS)),
                ]))
            }
            "ping" => Ok(Json::obj([])),
            "tools/list" => Ok(Json::obj([("tools", Json::Arr(tool_list()))])),
            "tools/call" => {
                let name = params
                    .get("name")
                    .and_then(Json::as_str)
                    .ok_or((-32602, "tools/call needs a name".to_string()))?;
                let args = params.get("arguments").cloned().unwrap_or(Json::Null);
                Ok(match self.call(name, &args) {
                    Ok(text) => tool_result(&text, false),
                    Err(text) => tool_result(&text, true),
                })
            }
            other => Err((-32601, format!("method not found: {other}"))),
        }
    }

    fn call(&mut self, name: &str, args: &Json) -> Result<String, String> {
        let text = |key: &str| args.get(key).and_then(Json::as_str);
        let need = |key: &str| text(key).ok_or_else(|| format!("missing argument: {key}"));
        match name {
            "new_drawing" => {
                self.session.new_drawing();
                Ok("Started an empty drawing.".into())
            }
            "open_drawing" => self.session.open(need("path")?),
            "run_commands" => {
                let r = self.session.run_script(need("script")?);
                let mut out = r.log.join("\n");
                for e in &r.errors {
                    out.push_str(&format!("\nERROR: {e}"));
                }
                if let Some(p) = &r.unfinished {
                    out.push_str(&format!(
                        "\nERROR: a command was still waiting for input ({p}) and was cancelled"
                    ));
                }
                if r.is_clean() { Ok(out) } else { Err(out) }
            }
            "drawing_summary" => {
                let s = self.session.summary();
                let counts = |m: &std::collections::BTreeMap<String, usize>| {
                    Json::Obj(
                        m.iter()
                            .map(|(k, v)| (k.clone(), Json::Num(*v as f64)))
                            .collect(),
                    )
                };
                let extents = s.extents.map_or(Json::Null, |(lo, hi)| {
                    Json::obj([
                        ("min", Json::Arr(lo.iter().map(|v| Json::Num(*v)).collect())),
                        ("max", Json::Arr(hi.iter().map(|v| Json::Num(*v)).collect())),
                    ])
                });
                Ok(Json::obj([
                    ("entities", Json::Num(s.total() as f64)),
                    ("by_type", counts(&s.entities)),
                    ("by_layer", counts(&s.layers)),
                    ("extents", extents),
                ])
                .to_string())
            }
            "list_entities" => {
                let limit = args.get("limit").and_then(Json::as_usize).unwrap_or(100);
                let list = self.session.entities(text("type"), text("layer"), limit);
                Ok(Json::Arr(
                    list.into_iter()
                        .map(|e| {
                            Json::obj([
                                ("handle", Json::str(e.handle)),
                                ("type", Json::str(e.kind)),
                                ("layer", Json::str(e.layer)),
                                ("detail", Json::str(e.detail)),
                            ])
                        })
                        .collect(),
                )
                .to_string())
            }
            "save_drawing" => {
                let path = need("path")?;
                let note = self.session.save(path)?;
                Ok(format!("Saved {path}. {note}").trim().to_string())
            }
            other => Err(format!("unknown tool: {other}")),
        }
    }
}

const INSTRUCTIONS: &str = "Drives a 2D CAD drawing. Use run_commands with one command or answer per line, \
exactly as typed on the command line, for example LINE, 0,0, 10,0, <enter>. A command that needs more input \
than the script gives is cancelled and reported as an error. Save with a .dxf, .dwg or .pdf path.";

fn error(id: Json, code: i32, message: &str) -> Json {
    Json::obj([
        ("jsonrpc", Json::str("2.0")),
        ("id", id),
        (
            "error",
            Json::obj([
                ("code", Json::Num(f64::from(code))),
                ("message", Json::str(message)),
            ]),
        ),
    ])
}

fn tool_result(text: &str, is_error: bool) -> Json {
    Json::obj([
        (
            "content",
            Json::Arr(vec![Json::obj([
                ("type", Json::str("text")),
                ("text", Json::str(text)),
            ])]),
        ),
        ("isError", Json::Bool(is_error)),
    ])
}

fn tool(name: &str, description: &str, props: &[(&str, &str)], required: &[&str]) -> Json {
    let properties = Json::Obj(
        props
            .iter()
            .map(|(k, d)| {
                let ty = if *k == "limit" { "integer" } else { "string" };
                (
                    (*k).to_string(),
                    Json::obj([("type", Json::str(ty)), ("description", Json::str(*d))]),
                )
            })
            .collect(),
    );
    Json::obj([
        ("name", Json::str(name)),
        ("description", Json::str(description)),
        (
            "inputSchema",
            Json::obj([
                ("type", Json::str("object")),
                ("properties", properties),
                (
                    "required",
                    Json::Arr(required.iter().map(|r| Json::str(*r)).collect()),
                ),
            ]),
        ),
    ])
}

fn tool_list() -> Vec<Json> {
    vec![
        tool(
            "new_drawing",
            "Replace the drawing with an empty one.",
            &[],
            &[],
        ),
        tool(
            "open_drawing",
            "Open a DWG or DXF file, replacing the current drawing.",
            &[("path", "File to open.")],
            &["path"],
        ),
        tool(
            "run_commands",
            "Run commands as typed on the command line: one command or answer per line, \
             `;` starts a comment, `<enter>` presses Enter. Returns the transcript.",
            &[("script", "The lines to run.")],
            &["script"],
        ),
        tool(
            "drawing_summary",
            "Entity counts by type and layer, and the drawing extents, as JSON.",
            &[],
            &[],
        ),
        tool(
            "list_entities",
            "List entities as JSON, optionally of one type (such as LINE) or one layer.",
            &[
                ("type", "Entity type to keep, such as LINE or CIRCLE."),
                ("layer", "Layer name to keep."),
                ("limit", "Most entities to return. Default 100."),
            ],
            &[],
        ),
        tool(
            "save_drawing",
            "Write the drawing to a file. The extension picks the format: .dxf, .dwg or .pdf.",
            &[("path", "File to write.")],
            &["path"],
        ),
    ]
}
