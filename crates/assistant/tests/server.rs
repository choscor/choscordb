use choscordb_assistant::{
    Databases, LEGACY_VERSIONS, Link, MAX_RUNNING_CALLS, MODERN_VERSION, RelayError, ToolCall,
    ToolFailure, relay, serve,
};
use choscordb_driver_api::CancelSignal;
use proptest::prelude::*;
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::io::{Read, Write};
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader, DuplexStream, ReadHalf, WriteHalf};

#[derive(Default)]
struct Fake {
    stopped: AtomicUsize,
}

#[async_trait::async_trait]
impl Databases for Fake {
    async fn call(&self, call: ToolCall, stop: Arc<CancelSignal>) -> Result<Value, ToolFailure> {
        match call {
            ToolCall::ListConnections => Ok(json!({"connections": []})),
            ToolCall::RunQuery(statement) if statement.sql == "wait" => {
                stop.wait().await;
                self.stopped.fetch_add(1, Ordering::SeqCst);
                Err(ToolFailure("stopped".into()))
            }
            ToolCall::RunQuery(statement) if statement.sql == "panic" => panic!("a planted fault"),
            ToolCall::RunQuery(statement) => Ok(json!({"rows": statement.max_rows})),
            ToolCall::RunChange(_) => Err(ToolFailure("The person did not approve it.".into())),
            ToolCall::ListObjects(call) => Ok(json!({"parent": call.parent})),
        }
    }
}

struct Client {
    fake: Arc<Fake>,
    lines: tokio::io::Lines<BufReader<ReadHalf<DuplexStream>>>,
    writer: Option<WriteHalf<DuplexStream>>,
    server: tokio::task::JoinHandle<std::io::Result<()>>,
}

impl Client {
    fn new() -> Self {
        let fake = Arc::new(Fake::default());
        let (near, far) = tokio::io::duplex(1 << 16);
        let (reader, writer) = tokio::io::split(far);
        let server = tokio::spawn({
            let fake = fake.clone();
            async move { serve(BufReader::new(reader), writer, fake, CancelSignal::new()).await }
        });
        let (reader, writer) = tokio::io::split(near);
        Self {
            fake,
            lines: BufReader::new(reader).lines(),
            writer: Some(writer),
            server,
        }
    }
    async fn raw(&mut self, line: &str) {
        let writer = self.writer.as_mut().unwrap();
        writer.write_all(line.as_bytes()).await.unwrap();
        writer.write_all(b"\n").await.unwrap();
    }
    async fn answer(&mut self) -> Value {
        let line = tokio::time::timeout(std::time::Duration::from_secs(5), self.lines.next_line())
            .await
            .unwrap()
            .unwrap()
            .unwrap();
        serde_json::from_str(&line).unwrap()
    }
    async fn send(&mut self, message: Value) -> Value {
        self.raw(&message.to_string()).await;
        self.answer().await
    }
}

fn meta() -> Value {
    json!({
        "io.modelcontextprotocol/protocolVersion": MODERN_VERSION,
        "io.modelcontextprotocol/clientCapabilities": {},
    })
}

fn modern(id: u64, method: &str, mut params: Value) -> Value {
    params["_meta"] = meta();
    json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params})
}

fn query(id: u64, sql: &str) -> Value {
    modern(
        id,
        "tools/call",
        json!({"name": "run_query", "arguments": {"connection": "c", "sql": sql}}),
    )
}

#[tokio::test]
async fn a_current_client_discovers_lists_and_calls_without_a_session() {
    let mut client = Client::new();
    let found = client.send(modern(1, "server/discover", json!({}))).await;
    assert_eq!(
        found["result"]["supportedVersions"],
        json!([MODERN_VERSION])
    );
    assert_eq!(found["result"]["resultType"], "complete");
    assert_eq!(
        found["result"]["_meta"]["io.modelcontextprotocol/serverInfo"]["name"],
        "choscordb"
    );
    let listed = client.send(modern(2, "tools/list", json!({}))).await;
    let names: Vec<_> = listed["result"]["tools"]
        .as_array()
        .unwrap()
        .iter()
        .map(|tool| tool["name"].as_str().unwrap())
        .collect();
    assert_eq!(
        names,
        [
            "list_connections",
            "list_objects",
            "run_query",
            "run_change"
        ]
    );
    assert!(listed["result"]["ttlMs"].is_u64());
    let called = client.send(query(3, "SELECT 1")).await;
    assert_eq!(called["result"]["isError"], false);
    assert_eq!(called["result"]["content"][0]["text"], "{\"rows\":100}");
}

#[tokio::test]
async fn each_older_version_can_initialize() {
    for version in LEGACY_VERSIONS {
        let mut client = Client::new();
        let early = client
            .send(json!({"jsonrpc": "2.0", "id": 0, "method": "tools/list"}))
            .await;
        assert_eq!(early["error"]["code"], -32602);
        let hello = client
            .send(json!({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {
                "protocolVersion": version, "capabilities": {}, "clientInfo": {"name": "t", "version": "1"},
            }}))
            .await;
        assert_eq!(hello["result"]["protocolVersion"], version);
        client
            .raw(r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#)
            .await;
        let pong = client
            .send(json!({"jsonrpc": "2.0", "id": 2, "method": "ping"}))
            .await;
        assert_eq!(pong["result"], json!({}));
        let called = client
            .send(json!({"jsonrpc": "2.0", "id": "a", "method": "tools/call",
                "params": {"name": "list_connections"}}))
            .await;
        assert_eq!(called["id"], "a");
        assert_eq!(called["result"]["isError"], false);
    }
}

#[tokio::test]
async fn wrong_messages_get_typed_errors_and_the_conversation_goes_on() {
    let mut client = Client::new();
    let mut wrong_version = modern(1, "tools/list", json!({}));
    wrong_version["params"]["_meta"]["io.modelcontextprotocol/protocolVersion"] = json!("1999");
    let mut no_capabilities = modern(1, "tools/list", json!({}));
    no_capabilities["params"]["_meta"]
        .as_object_mut()
        .unwrap()
        .remove("io.modelcontextprotocol/clientCapabilities");
    for (line, code) in [
        ("{".to_owned(), -32700),
        ("[]".to_owned(), -32600),
        ("7".to_owned(), -32600),
        (
            r#"{"jsonrpc":"2.0","id":{},"method":"ping"}"#.to_owned(),
            -32600,
        ),
        (
            r#"{"jsonrpc":"1.0","id":1,"method":"ping"}"#.to_owned(),
            -32600,
        ),
        (modern(1, "resources/list", json!({})).to_string(), -32601),
        (
            modern(1, "tools/call", json!({"name": "drop"})).to_string(),
            -32602,
        ),
        (modern(1, "tools/call", json!({})).to_string(), -32602),
        (wrong_version.to_string(), -32022),
        (no_capabilities.to_string(), -32602),
    ] {
        client.raw(&line).await;
        assert_eq!(client.answer().await["error"]["code"], code, "{line}");
    }
    for arguments in [
        json!({"connection": "c"}),
        json!({"connection": "c", "sql": "x", "max_rows": 0}),
        json!({"connection": "c", "sql": "x", "max_rows": 1001}),
        json!({"connection": "c", "sql": "x", "approved": true}),
        json!([]),
    ] {
        let called = client
            .send(modern(
                9,
                "tools/call",
                json!({"name": "run_change", "arguments": arguments}),
            ))
            .await;
        assert_eq!(called["result"]["isError"], true, "{arguments}");
    }
    let fault = client.send(query(10, "panic")).await;
    assert_eq!(fault["error"]["code"], -32603);
    assert_eq!(
        client.send(query(11, "SELECT 1")).await["result"]["isError"],
        false
    );
}

#[tokio::test]
async fn a_message_that_is_too_long_ends_the_conversation() {
    let mut client = Client::new();
    let mut writer = client.writer.take().unwrap();
    let flood = tokio::spawn(async move {
        let chunk = vec![b'a'; 1 << 16];
        while writer.write_all(&chunk).await.is_ok() {}
    });
    assert_eq!(client.answer().await["error"]["code"], -32600);
    assert!(client.server.await.unwrap().is_err());
    drop(client.lines);
    flood.await.unwrap();
}

#[tokio::test]
async fn calls_over_the_limit_are_refused_and_the_end_of_input_stops_the_rest() {
    let mut client = Client::new();
    for id in 0..MAX_RUNNING_CALLS as u64 {
        client.raw(&query(id, "wait").to_string()).await;
    }
    let refused = client.send(query(99, "SELECT 1")).await;
    assert_eq!(refused["id"], 99);
    assert_eq!(refused["result"]["isError"], true);
    let duplicate = client.send(query(1, "SELECT 1")).await;
    assert_eq!(duplicate["error"]["code"], -32600);
    client.writer.take().unwrap().shutdown().await.unwrap();
    client.server.await.unwrap().unwrap();
    assert_eq!(
        client.fake.stopped.load(Ordering::SeqCst),
        MAX_RUNNING_CALLS
    );
}

#[derive(Clone, Debug)]
enum Step {
    Wait(u64),
    Read(u64),
    Cancel(u64),
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]
    #[test]
    fn each_request_gets_one_answer_unless_it_was_cancelled(
        steps in prop::collection::vec(
            prop_oneof![
                (0..6u64).prop_map(Step::Wait),
                (0..6u64).prop_map(Step::Read),
                (0..6u64).prop_map(Step::Cancel),
            ],
            0..30,
        )
    ) {
        tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap().block_on(async {
            let mut client = Client::new();
            let mut waiting: BTreeMap<u64, bool> = BTreeMap::new();
            for step in steps {
                match step {
                    Step::Wait(id) if !waiting.contains_key(&id) => {
                        client.raw(&query(id, "wait").to_string()).await;
                        waiting.insert(id, false);
                    }
                    Step::Wait(id) | Step::Read(id) => {
                        let taken = waiting.contains_key(&id);
                        let answer = client.send(query(id, "SELECT 1")).await;
                        assert_eq!(answer["id"], id);
                        assert_eq!(answer.get("error").is_some(), taken);
                    }
                    Step::Cancel(id) => {
                        client.raw(&json!({"jsonrpc": "2.0", "method": "notifications/cancelled",
                            "params": {"requestId": id}}).to_string()).await;
                        let before = client.fake.stopped.load(Ordering::SeqCst);
                        if waiting.remove(&id).is_some() {
                            while client.fake.stopped.load(Ordering::SeqCst) == before {
                                tokio::task::yield_now().await;
                            }
                            for _ in 0..8 {
                                tokio::task::yield_now().await;
                            }
                        }
                    }
                }
            }
            let last = client.send(query(77, "SELECT 1")).await;
            assert_eq!(last["id"], 77);
        });
    }
}

struct Shared(Arc<std::sync::Mutex<Vec<u8>>>);
impl Write for Shared {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        self.0.lock().unwrap().extend_from_slice(bytes);
        Ok(bytes.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

fn ask(file: &Path) -> Result<Vec<Value>, RelayError> {
    let output = Arc::default();
    let input = format!("{}\n", modern(1, "server/discover", json!({})));
    relay(
        file,
        std::io::Cursor::new(input.into_bytes()),
        Shared(Arc::clone(&output)),
    )?;
    let bytes = output.lock().unwrap().clone();
    Ok(String::from_utf8(bytes)
        .unwrap()
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect())
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_relay_reaches_only_the_app_that_wrote_the_file() {
    let folder = tempfile::tempdir().unwrap();
    let file = folder.path().join("assistant.json");
    let ask_now = || {
        let file = file.clone();
        tokio::task::spawn_blocking(move || ask(&file))
    };
    assert!(matches!(
        ask_now().await.unwrap(),
        Err(RelayError::NotAvailable)
    ));
    let link = Link::start(&file, Arc::new(Fake::default())).await.unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(&file).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o600);
    }
    let answers = ask_now().await.unwrap().unwrap();
    assert_eq!(answers.len(), 1);
    assert_eq!(answers[0]["id"], 1);

    let original = std::fs::read_to_string(&file).unwrap();
    let mut changed: Value = serde_json::from_str(&original).unwrap();
    changed["token"] = json!("0".repeat(64));
    std::fs::write(&file, changed.to_string()).unwrap();
    assert!(matches!(
        ask_now().await.unwrap(),
        Err(RelayError::NotTrusted)
    ));
    std::fs::write(&file, &original).unwrap();
    drop(link);
    assert!(!file.exists());
    std::fs::write(&file, &original).unwrap();
    tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    assert!(ask_now().await.unwrap().is_err());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_program_without_the_token_gets_no_answer_and_learns_no_token() {
    let folder = tempfile::tempdir().unwrap();
    let file = folder.path().join("assistant.json");
    let link = Link::start(&file, Arc::new(Fake::default())).await.unwrap();
    let endpoint: Value = serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
    let address = endpoint["address"].as_str().unwrap().to_owned();
    let token = endpoint["token"].as_str().unwrap().to_owned();
    let answers = tokio::task::spawn_blocking(move || {
        let request = modern(1, "server/discover", json!({}));
        [
            format!("{request}\n"),
            format!(
                "{}\n{}\n{request}\n",
                json!({"protocol": "choscordb-assistant-1", "nonce": "n"}),
                json!({"proof": "0".repeat(64)})
            ),
            "GET / HTTP/1.1\r\nHost: localhost\r\n\r\n".to_owned(),
        ]
        .map(|text| {
            let mut socket = std::net::TcpStream::connect(&address).unwrap();
            socket.write_all(text.as_bytes()).unwrap();
            let mut seen = Vec::new();
            if let Err(error) = socket.read_to_end(&mut seen) {
                assert_eq!(error.kind(), std::io::ErrorKind::ConnectionReset);
            }
            String::from_utf8(seen).unwrap()
        })
    })
    .await
    .unwrap();
    for answer in answers {
        assert!(!answer.contains("jsonrpc"), "{answer}");
        assert!(!answer.contains(&token));
    }
    drop(link);
    assert!(!file.exists());
}
