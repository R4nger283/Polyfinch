//! A server for the Model Context Protocol (modelcontextprotocol.io), over standard input and
//! output only: one JSON-RPC message in each line. Nothing here opens a port.
//!
//! It speaks the current version, in which every request stands for itself, and the one before,
//! which begins with a handshake.

use std::io::{self, BufRead, Read, Write};

use base64::Engine;
use base64::engine::general_purpose::STANDARD as BASE64;
use serde_json::{Value, json};

use crate::problem::Problem;
use crate::tools::Tool;
use crate::workshop::{Answer, Workshop};

const CURRENT: &str = "2026-07-28";
/// With `initialize`; the newest first.
const WITH_HANDSHAKE: [&str; 2] = ["2025-11-25", "2025-06-18"];

const META_VERSION: &str = "io.modelcontextprotocol/protocolVersion";
const META_CAPABILITIES: &str = "io.modelcontextprotocol/clientCapabilities";
const META_SERVER: &str = "io.modelcontextprotocol/serverInfo";

/// Tools never change while the program runs.
const KEEP_FOR_MS: u32 = 3_600_000;

/// Geometry in a command is the only thing that gets long.
const MOST_BYTES: u64 = 64 << 20;

/// The names in backticks are subjects of the catalogue.
const INSTRUCTIONS: &str = "Polyfinch makes 3D models out of simple shapes, in metres. \
Call catalog once without parameters: it gives the rules and says what every command is for. \
Then call it once more about all the subjects that you need. `objects` is enough for models out \
of simple shapes, such as furniture; `arranging` lines objects up and groups them; to change the \
faces, edges or points of an object you need `selecting` and `shaping`. \
Then build with run: many steps in one call, with names for the parts. \
Look at the result with picture, compare the measures in the answers with what you intended, \
and correct what is wrong before you save or export.";

struct Refusal {
    code: i32,
    message: String,
    data: Value,
}

impl Refusal {
    fn new(code: i32, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
            data: Value::Null,
        }
    }

    fn invalid_params(message: impl Into<String>) -> Self {
        Self::new(-32602, message)
    }
}

pub struct Server {
    workshop: Workshop,
    tools: Vec<Tool>,
    has_handshake: bool,
}

impl Server {
    pub fn new(workshop: Workshop) -> Self {
        Self {
            workshop,
            tools: Tool::all(),
            has_handshake: false,
        }
    }

    /// Answers until the input ends, which is how a client says goodbye.
    pub fn serve(&mut self, mut input: impl BufRead, mut output: impl Write) -> io::Result<()> {
        let mut line = Vec::new();
        loop {
            line.clear();
            let read = input
                .by_ref()
                .take(MOST_BYTES)
                .read_until(b'\n', &mut line)?;
            if read == 0 {
                return Ok(());
            }
            if read as u64 == MOST_BYTES && !line.ends_with(b"\n") {
                let text = "the message is longer than 64 MB";
                return Err(io::Error::new(io::ErrorKind::InvalidData, text));
            }
            if line.iter().all(u8::is_ascii_whitespace) {
                continue;
            }
            if let Some(answer) = self.answer(&line) {
                // A JSON text never has a line break in it.
                writeln!(output, "{answer}")?;
                output.flush()?;
            }
        }
    }

    /// `None` if the message wants no answer.
    pub fn answer(&mut self, message: &[u8]) -> Option<Value> {
        let failed = |id: Value, refusal: Refusal| {
            let mut error = json!({ "code": refusal.code, "message": refusal.message });
            if !refusal.data.is_null() {
                error["data"] = refusal.data;
            }
            Some(json!({ "jsonrpc": "2.0", "id": id, "error": error }))
        };
        let Ok(message) = serde_json::from_slice::<Value>(message) else {
            return failed(Value::Null, Refusal::new(-32700, "This is not JSON."));
        };
        let id = message["id"].clone();
        let Some(method) = message["method"].as_str() else {
            // Answers to questions, which this server never asks.
            let is_answer = message.get("result").or(message.get("error")).is_some();
            let refusal = Refusal::new(-32600, "This is not a JSON-RPC request.");
            return if is_answer { None } else { failed(id, refusal) };
        };
        // A notification. Everything is done in the order in which it came, so there is never
        // anything left to cancel.
        message.get("id")?;
        match self.result(method, &message["params"]) {
            Ok(result) => Some(json!({ "jsonrpc": "2.0", "id": id, "result": result })),
            Err(refusal) => failed(id, refusal),
        }
    }

    fn result(&mut self, method: &str, params: &Value) -> Result<Value, Refusal> {
        if method == "initialize" {
            return Ok(self.greet(params));
        }
        if self.has_handshake && params["_meta"].get(META_VERSION).is_none() {
            return self.dispatch(method, params);
        }
        check_meta(&params["_meta"])?;
        let mut result = match method {
            "server/discover" => json!({
                "supportedVersions": [CURRENT],
                "capabilities": { "tools": {} },
                "instructions": INSTRUCTIONS,
            }),
            _ => self.dispatch(method, params)?,
        };
        result["resultType"] = "complete".into();
        result["_meta"] = json!({ META_SERVER: about_server() });
        if matches!(method, "server/discover" | "tools/list") {
            result["ttlMs"] = KEEP_FOR_MS.into();
            result["cacheScope"] = "public".into();
        }
        Ok(result)
    }

    fn greet(&mut self, params: &Value) -> Value {
        self.has_handshake = true;
        let wanted = params["protocolVersion"].as_str();
        let version = WITH_HANDSHAKE.into_iter().find(|it| Some(*it) == wanted);
        json!({
            "protocolVersion": version.unwrap_or(WITH_HANDSHAKE[0]),
            "capabilities": { "tools": {} },
            "serverInfo": about_server(),
            "instructions": INSTRUCTIONS,
        })
    }

    fn dispatch(&mut self, method: &str, params: &Value) -> Result<Value, Refusal> {
        match method {
            "ping" => Ok(json!({})),
            "tools/list" => {
                let tools = self.tools.iter().map(|tool| &tool.described);
                Ok(json!({ "tools": tools.collect::<Vec<_>>() }))
            }
            "tools/call" => self.call(params),
            _ => Err(Refusal::new(-32601, format!("Unknown method: {method}"))),
        }
    }

    fn call(&mut self, params: &Value) -> Result<Value, Refusal> {
        let name = params["name"].as_str();
        let name = name.ok_or_else(|| Refusal::invalid_params("The name of a tool is missing."))?;
        let tool = self.tools.iter().find(|tool| tool.name == name);
        let tool = tool.ok_or_else(|| Refusal::invalid_params(format!("Unknown tool: {name}")))?;
        let input = match &params["arguments"] {
            Value::Null => json!({}),
            input => input.clone(),
        };
        let answer = tool.call(&mut self.workshop, input);
        Ok(content(answer))
    }
}

fn about_server() -> Value {
    json!({ "name": "polyfinch", "title": "Polyfinch", "version": env!("CARGO_PKG_VERSION") })
}

fn check_meta(meta: &Value) -> Result<(), Refusal> {
    let Some(version) = meta[META_VERSION].as_str() else {
        let text = format!("_meta[\"{META_VERSION}\"] is missing.");
        return Err(Refusal::invalid_params(text));
    };
    if version != CURRENT {
        return Err(Refusal {
            data: json!({ "supported": [CURRENT], "requested": version }),
            ..Refusal::new(-32022, "Unsupported protocol version")
        });
    }
    if !meta[META_CAPABILITIES].is_object() {
        let text = format!("_meta[\"{META_CAPABILITIES}\"] is missing.");
        return Err(Refusal::invalid_params(text));
    }
    Ok(())
}

/// What went wrong with the work itself is an answer too, so that the model sees it.
fn content(answer: Result<Answer, Problem>) -> Value {
    let text = |text: String| json!({ "type": "text", "text": text });
    match answer {
        Ok(answer) => {
            let mut blocks = vec![text(answer.value.to_string())];
            for picture in answer.pictures {
                let data = BASE64.encode(&picture.png);
                blocks.push(text(picture.caption));
                blocks.push(json!({ "type": "image", "data": data, "mimeType": "image/png" }));
            }
            json!({ "content": blocks })
        }
        Err(problem) => {
            let problem = serde_json::to_string(&problem).unwrap_or(problem.problem);
            json!({ "content": [text(problem)], "isError": true })
        }
    }
}

#[cfg(test)]
mod tests {
    use polyfinch_files::testing::TempDir;

    use super::*;
    use crate::texts::Language;

    fn server(name: &str) -> (Server, TempDir) {
        let dir = TempDir::created(name);
        let workshop = Workshop::new(&dir.0, Language::English);
        (Server::new(workshop.map_err(|it| it.problem).unwrap()), dir)
    }

    fn ask(server: &mut Server, method: &str, params: &Value) -> Value {
        let message = json!({ "jsonrpc": "2.0", "id": 7, "method": method, "params": params });
        let answer = server.answer(message.to_string().as_bytes()).unwrap();
        assert_eq!(
            (&answer["jsonrpc"], &answer["id"]),
            (&json!("2.0"), &json!(7))
        );
        answer
    }

    fn meta(version: &str) -> Value {
        json!({ META_VERSION: version, META_CAPABILITIES: {} })
    }

    #[test]
    fn the_current_version_needs_no_greeting() {
        let (mut server, _dir) = server("mcp-current");
        let answer = ask(
            &mut server,
            "server/discover",
            &json!({ "_meta": meta(CURRENT) }),
        );
        let result = &answer["result"];
        assert_eq!(result["supportedVersions"], json!([CURRENT]));
        assert_eq!(result["resultType"], "complete");
        assert!(result["capabilities"]["tools"].is_object() && result["ttlMs"].is_number());
        assert_eq!(result["_meta"][META_SERVER]["name"], "polyfinch");

        let answer = ask(
            &mut server,
            "tools/list",
            &json!({ "_meta": meta(CURRENT) }),
        );
        assert_eq!(answer["result"]["tools"][0]["name"], "catalog");
        assert_eq!(answer["result"]["cacheScope"], "public");
    }

    #[test]
    fn a_newcomer_is_sent_to_subjects_that_exist() {
        let (mut server, _dir) = server("mcp-newcomer");
        ask(&mut server, "initialize", &json!({}));
        let mut catalog = |arguments: Value| {
            let params = json!({ "name": "catalog", "arguments": arguments });
            ask(&mut server, "tools/call", &params)["result"].clone()
        };
        let overview = catalog(json!({}));
        assert!(
            overview["content"][0]["text"]
                .as_str()
                .unwrap()
                .contains("object.add")
        );
        let named: Vec<_> = INSTRUCTIONS.split('`').skip(1).step_by(2).collect();
        assert_eq!(named.len(), 4);
        // They also fit into one answer together.
        let answer = catalog(json!({ "about": named }));
        assert!(answer.get("isError").is_none(), "{answer}");

        // The same for the example in the description of the parameter.
        let tools = Tool::all();
        let about = &tools[0].described["inputSchema"]["properties"]["about"]["description"];
        let named: Vec<_> = about
            .as_str()
            .unwrap()
            .split('"')
            .skip(1)
            .step_by(2)
            .collect();
        assert_eq!(named.len(), 2);
        let answer = catalog(json!({ "about": named }));
        assert!(answer.get("isError").is_none(), "{answer}");
    }

    #[test]
    fn wrong_versions_are_refused_with_the_right_one() {
        let (mut server, _dir) = server("mcp-versions");
        let answer = ask(
            &mut server,
            "tools/list",
            &json!({ "_meta": meta("2031-01-01") }),
        );
        assert_eq!(answer["error"]["code"], -32022);
        assert_eq!(answer["error"]["data"]["supported"], json!([CURRENT]));
        for params in [json!({}), json!({ "_meta": { META_VERSION: CURRENT } })] {
            let answer = ask(&mut server, "tools/list", &params);
            assert_eq!(answer["error"]["code"], -32602, "{params}");
        }
    }

    #[test]
    fn older_clients_are_greeted() {
        for (wanted, given) in [
            ("2025-11-25", "2025-11-25"),
            ("2025-06-18", "2025-06-18"),
            ("1999-01-01", "2025-11-25"),
        ] {
            let (mut server, _dir) = server("mcp-greeting");
            let answer = ask(
                &mut server,
                "initialize",
                &json!({ "protocolVersion": wanted }),
            );
            assert_eq!(answer["result"]["protocolVersion"], given);
            let ready = json!({ "jsonrpc": "2.0", "method": "notifications/initialized" });
            assert_eq!(server.answer(ready.to_string().as_bytes()), None);
            assert_eq!(ask(&mut server, "ping", &Value::Null)["result"], json!({}));
            let answer = ask(&mut server, "tools/list", &json!({}));
            assert!(answer["result"].get("resultType").is_none());
            assert!(!answer["result"]["tools"].as_array().unwrap().is_empty());
        }
    }

    #[test]
    fn broken_messages_get_the_codes_of_the_protocol() {
        let (mut server, _dir) = server("mcp-broken");
        assert_eq!(server.answer(b"{").unwrap()["error"]["code"], -32700);
        assert_eq!(server.answer(b"[]").unwrap()["error"]["code"], -32600);
        assert_eq!(server.answer(b"{\"id\":1,\"result\":{}}"), None);
        ask(&mut server, "initialize", &json!({}));
        let code = |answer: Value| answer["error"]["code"].clone();
        assert_eq!(code(ask(&mut server, "resources/list", &json!({}))), -32601);
        assert_eq!(
            code(ask(&mut server, "tools/call", &json!({ "name": "rm" }))),
            -32602
        );
        assert_eq!(code(ask(&mut server, "tools/call", &json!({}))), -32602);
    }

    #[test]
    fn mistakes_in_the_work_are_answers_and_pictures_are_pictures() {
        let (mut server, _dir) = server("mcp-work");
        ask(&mut server, "initialize", &json!({}));
        let mut call = |name: &str, arguments: Value| {
            let params = json!({ "name": name, "arguments": arguments });
            ask(&mut server, "tools/call", &params)["result"].clone()
        };
        let result = call("run", json!({ "steps": [{ "name": "object.ad" }] }));
        assert_eq!(result["isError"], true);
        let text = result["content"][0]["text"].as_str().unwrap();
        assert!(text.contains("object.add"), "{text}");
        assert_eq!(call("picture", json!({ "view": "front" }))["isError"], true);

        let cube = json!({ "shape": { "kind": "cube", "size": 1 }, "position": [0, 0, 0] });
        let result = call(
            "run",
            json!({ "steps": [{ "name": "object.add", "params": cube }] }),
        );
        assert!(result.get("isError").is_none(), "{result}");
        let result = call("picture", json!({ "views": ["front", "top"] }));
        let kinds = result["content"].as_array().unwrap().iter();
        let kinds: Vec<_> = kinds.map(|block| block["type"].as_str().unwrap()).collect();
        assert_eq!(kinds, ["text", "text", "image", "text", "image"]);
        // The first bytes of a PNG.
        let data = result["content"][2]["data"].as_str().unwrap();
        assert!(data.starts_with("iVBORw0KGgo"));
    }

    #[test]
    fn it_serves_line_by_line_until_the_input_ends() {
        let (mut server, _dir) = server("mcp-lines");
        let input = concat!(
            r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{}}"#,
            "\r\n\n",
            r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#,
            "\n",
            r#"{"jsonrpc":"2.0","id":"b","method":"ping"}"#,
        );
        let mut output = Vec::new();
        server.serve(input.as_bytes(), &mut output).unwrap();
        let lines: Vec<Value> = String::from_utf8(output)
            .unwrap()
            .lines()
            .map(|line| serde_json::from_str(line).unwrap())
            .collect();
        assert_eq!(lines.len(), 2);
        assert_eq!((&lines[0]["id"], &lines[1]["id"]), (&json!(1), &json!("b")));
    }
}
