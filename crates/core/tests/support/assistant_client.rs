use serde_json::{Value as Json, json};
use std::io::{BufRead, BufReader, PipeReader, PipeWriter, Write};
use std::path::Path;

pub struct Assistant {
    pub input: PipeWriter,
    output: BufReader<PipeReader>,
    id: u64,
}

impl Assistant {
    pub fn new(file: &Path) -> Self {
        let (near, input) = std::io::pipe().unwrap();
        let (output, far) = std::io::pipe().unwrap();
        let file = file.to_owned();
        std::thread::spawn(move || choscordb_assistant::relay(&file, near, far));
        Self {
            input,
            output: BufReader::new(output),
            id: 0,
        }
    }

    pub fn send(&mut self, tool: &str, arguments: Json) -> u64 {
        self.id += 1;
        let request = json!({"jsonrpc": "2.0", "id": self.id, "method": "tools/call", "params": {
            "name": tool,
            "arguments": arguments,
            "_meta": {
                "io.modelcontextprotocol/protocolVersion": "2026-07-28",
                "io.modelcontextprotocol/clientCapabilities": {},
            },
        }});
        writeln!(self.input, "{request}").unwrap();
        self.id
    }

    pub fn sql(&mut self, tool: &str, sql: &str) -> u64 {
        self.send(tool, json!({"connection": "shop", "sql": sql}))
    }

    pub fn answer(&mut self) -> std::result::Result<Json, String> {
        let mut line = String::new();
        self.output.read_line(&mut line).unwrap();
        let answer: Json = serde_json::from_str(&line).unwrap();
        let text = answer["result"]["content"][0]["text"].as_str().unwrap();
        if answer["result"]["isError"] == json!(false) {
            Ok(serde_json::from_str(text).unwrap())
        } else {
            Err(text.to_owned())
        }
    }

    pub fn call(&mut self, tool: &str, arguments: Json) -> std::result::Result<Json, String> {
        self.send(tool, arguments);
        self.answer()
    }

    pub fn run(&mut self, tool: &str, sql: &str) -> std::result::Result<Json, String> {
        self.sql(tool, sql);
        self.answer()
    }
}
