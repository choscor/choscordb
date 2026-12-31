use choscordb_driver_api::*;
use choscordb_driver_redis::RedisDriver;
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::net::{TcpListener, TcpStream};

const NEW_KEYS: usize = 60;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Fault {
    Refused,
    LostBefore,
    LostAfter,
    TakenByOthers,
}

type Keys = BTreeMap<Vec<u8>, Vec<u8>>;

#[derive(Default)]
struct Database {
    keys: Keys,
    others: Keys,
    faults: Vec<(usize, Fault)>,
    commands: usize,
    queue: Option<Vec<Vec<Vec<u8>>>>,
}

fn text(bytes: &[u8]) -> Vec<u8> {
    [format!("${}\r\n", bytes.len()).as_bytes(), bytes, b"\r\n"].concat()
}

fn list(items: &[Vec<u8>]) -> Vec<u8> {
    let mut answer = format!("*{}\r\n", items.len()).into_bytes();
    answer.extend(items.concat());
    answer
}

impl Database {
    fn answer(&mut self, command: &[Vec<u8>]) -> Vec<u8> {
        let key = command.get(1).cloned().unwrap_or_default();
        match command[0].as_slice() {
            b"PING" => b"+PONG\r\n".to_vec(),
            b"HELLO" => b"-ERR unknown command\r\n".to_vec(),
            b"CLIENT" => b":7\r\n".to_vec(),
            b"INFO" => text(b"cluster_enabled:0\r\n"),
            b"MEMORY" => b":64\r\n".to_vec(),
            b"SCAN" => {
                let keys: Vec<_> = self.keys.keys().map(|key| text(key)).collect();
                list(&[text(b"0"), list(&keys)])
            }
            b"MULTI" => {
                self.queue = Some(Vec::new());
                b"+OK\r\n".to_vec()
            }
            b"EXEC" => {
                let queue = self.queue.take().unwrap();
                let answers: Vec<_> = queue.iter().map(|command| self.answer(command)).collect();
                list(&answers)
            }
            b"DUMP" => text(&self.keys[&key]),
            b"PTTL" => b":-1\r\n".to_vec(),
            b"EXISTS" => format!(":{}\r\n", u8::from(self.keys.contains_key(&key))).into_bytes(),
            b"RESTORE" if self.keys.contains_key(&key) => {
                b"-BUSYKEY Target key name already exists.\r\n".to_vec()
            }
            b"RESTORE" => {
                self.keys.insert(key, command[3].clone());
                b"+OK\r\n".to_vec()
            }
            b"DEL" => format!(":{}\r\n", u8::from(self.keys.remove(&key).is_some())).into_bytes(),
            _ => b"+OK\r\n".to_vec(),
        }
    }

    fn handle(&mut self, command: Vec<Vec<u8>>) -> Option<Vec<u8>> {
        if let Some(queue) = self.queue.as_mut().filter(|_| command[0] != *b"EXEC") {
            queue.push(command);
            return Some(b"+QUEUED\r\n".to_vec());
        }
        let at = self.commands;
        self.commands += 1;
        let fault = self.faults.iter().find(|fault| fault.0 == at);
        match fault.map(|fault| fault.1) {
            None => Some(self.answer(&command)),
            Some(Fault::Refused) => Some(b"-ERR refused\r\n".to_vec()),
            Some(Fault::LostBefore) => None,
            Some(Fault::LostAfter) => {
                self.answer(&command);
                None
            }
            Some(Fault::TakenByOthers) => {
                let key = command.get(1).cloned().unwrap_or_default();
                if command[0] == *b"RESTORE" && !self.keys.contains_key(&key) {
                    self.keys.insert(key.clone(), b"theirs".to_vec());
                    self.others.insert(key, b"theirs".to_vec());
                }
                Some(self.answer(&command))
            }
        }
    }
}

async fn next_command(stream: &mut BufReader<TcpStream>) -> Option<Vec<Vec<u8>>> {
    let mut line = String::new();
    stream.read_line(&mut line).await.ok()?;
    let Some(count) = line.trim_end().strip_prefix('*') else {
        return (!line.is_empty()).then(|| vec![line.trim_end().as_bytes().to_vec()]);
    };
    let mut words = Vec::new();
    for _ in 0..count.parse::<usize>().ok()? {
        line.clear();
        stream.read_line(&mut line).await.ok()?;
        let length: usize = line.trim_end().strip_prefix('$')?.parse().ok()?;
        let mut word = vec![0; length + 2];
        stream.read_exact(&mut word).await.ok()?;
        word.truncate(length);
        words.push(word);
    }
    Some(words)
}

async fn serve(database: Arc<Mutex<Database>>) -> u16 {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    tokio::spawn(async move {
        while let Ok((stream, _)) = listener.accept().await {
            stream.set_nodelay(true).unwrap();
            let database = database.clone();
            tokio::spawn(async move {
                let mut stream = BufReader::new(stream);
                while let Some(command) = next_command(&mut stream).await {
                    let answer = database.lock().unwrap().handle(command);
                    let Some(answer) = answer else { return };
                    if stream.write_all(&answer).await.is_err() {
                        return;
                    }
                }
            });
        }
    });
    port
}

async fn connect(port: u16) -> Box<dyn Connection> {
    RedisDriver::default()
        .connect(ConnectionOptions::Nosql {
            engine: NosqlEngine::Redis,
            proxy: None,
            proxy_secret: None,
            host: "127.0.0.1".into(),
            port,
            database: "0".into(),
            user: String::new(),
            password: None,
            ssh_secret: None,
            ssh_jump_secrets: Default::default(),
            ssh_private_key: None,
            ssh_jump_private_keys: Default::default(),
            tls: TlsMode::Disable,
            root_certificate: None,
            tls_identity: None,
            ssh: None,
        })
        .await
        .unwrap_or_else(|error| panic!("{}", error.message))
}

struct Steps {
    add: Vec<String>,
    count: String,
    remove: String,
}

async fn steps(keys: &Keys) -> Steps {
    let source = Arc::new(Mutex::new(Database {
        keys: keys.clone(),
        ..Default::default()
    }));
    let mut connection = connect(serve(source).await).await;
    let script = connection.backup_script().await.unwrap();
    let [object] = &script.objects[..] else {
        panic!("one database is one object")
    };
    let rows = object.rows.as_ref().unwrap();
    let mut add = Vec::new();
    let mut after = None;
    loop {
        let chunk = connection.read_records(&rows.source, after).await.unwrap();
        add.push(chunk.step);
        after = chunk.next;
        if after.is_none() {
            break;
        }
    }
    connection.close().await.unwrap();
    Steps {
        add,
        count: rows.count.clone().unwrap(),
        remove: object.drop.clone().unwrap(),
    }
}

async fn restore(connection: &mut dyn Connection, steps: &Steps) -> Result<()> {
    for step in &steps.add {
        connection.backup_step(step).await?;
    }
    let count = connection.backup_step(&steps.count).await?;
    assert_eq!(count, Some(NEW_KEYS.to_string()));
    connection.keep_restored().await
}

fn is_lost(error: &DriverError) -> bool {
    matches!(
        error.kind,
        ErrorKind::Disconnected | ErrorKind::OutcomeUnknown
    )
}

fn keys(prefix: &str, count: usize) -> Keys {
    (0..count)
        .map(|id| (format!("{prefix}:{id}").into_bytes(), vec![b'v', id as u8]))
        .collect()
}

struct Trial {
    port: u16,
    database: Arc<Mutex<Database>>,
    before: Keys,
    steps: Steps,
}

impl Trial {
    async fn run(&self, faults: Vec<(usize, Fault)>) -> (usize, usize, bool) {
        {
            let mut database = self.database.lock().unwrap();
            *database = Database {
                keys: self.before.clone(),
                others: self.before.clone(),
                ..Default::default()
            };
        }
        let mut connection = connect(self.port).await;
        {
            let mut database = self.database.lock().unwrap();
            database.commands = 0;
            database.faults = faults.clone();
        }
        let restored = restore(&mut *connection, &self.steps).await;
        let written = self.database.lock().unwrap().commands;
        let undone = match &restored {
            Err(error) if !is_lost(error) => connection.backup_step(&self.steps.remove).await,
            _ => Ok(None),
        };
        let database = self.database.lock().unwrap();
        for (key, value) in &database.others {
            assert_eq!(database.keys.get(key), Some(value), "{faults:?}");
        }
        let unchanged = match (&restored, undone) {
            (Ok(()), _) => {
                assert_eq!(database.keys.len(), self.before.len() + NEW_KEYS);
                false
            }
            (Err(error), Ok(_)) if !is_lost(error) => {
                assert_eq!(database.keys, database.others, "{faults:?}: {error:?}");
                true
            }
            _ => false,
        };
        (written, database.commands, unchanged)
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn no_fault_leaves_a_new_key_without_a_report_or_harms_another_key() {
    let database = Arc::new(Mutex::new(Database::default()));
    let trial = Trial {
        port: serve(database.clone()).await,
        database,
        before: keys("theirs", 3),
        steps: steps(&keys("new", NEW_KEYS)).await,
    };
    let (commands, _, _) = trial.run(Vec::new()).await;
    assert!(commands >= NEW_KEYS * 3, "{commands}");
    let faults = [
        Fault::Refused,
        Fault::LostBefore,
        Fault::LostAfter,
        Fault::TakenByOthers,
    ];
    let mut unchanged = 0;
    for at in 0..commands {
        for fault in faults {
            let (written, all, undone) = trial.run(vec![(at, fault)]).await;
            unchanged += usize::from(undone);
            if fault == Fault::Refused && at % 7 == 0 {
                for second in (written..all).step_by(5) {
                    for fault_in_undo in [Fault::Refused, Fault::LostAfter] {
                        trial.run(vec![(at, fault), (second, fault_in_undo)]).await;
                    }
                }
            }
        }
    }
    assert!(unchanged > commands, "{unchanged}");
}

#[tokio::test]
async fn a_key_that_exists_stops_the_restore_and_keeps_its_value() {
    let mut before = keys("theirs", 1);
    before.insert(b"new:7".to_vec(), b"older".to_vec());
    let database = Arc::new(Mutex::new(Database {
        keys: before.clone(),
        ..Default::default()
    }));
    let mut connection = connect(serve(database.clone()).await).await;
    let steps = steps(&keys("new", NEW_KEYS)).await;
    let error = restore(&mut *connection, &steps).await.unwrap_err();
    assert_eq!(
        error.message,
        "The database already has the key new:7. Rename or delete it, or use an empty database."
    );
    connection.backup_step(&steps.remove).await.unwrap();
    assert_eq!(database.lock().unwrap().keys, before);
}
