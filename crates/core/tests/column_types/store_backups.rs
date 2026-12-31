use crate::catalog::{Catalog, Store, catalog};
use crate::copies::{rows, wait, wait_within};
use crate::servers::{self, Fixture};
use crate::{Check, shown};
use choscordb_core::{
    BackupDirection, BackupRequest, Engine, EngineConfig, Event, MigrationRequest,
    TableExportObject,
};
use choscordb_driver_api::{
    ConnectionId, ConnectionOptions, NosqlEngine, ObjectDataTime, ObjectId, QueryOptions,
};
use std::time::{Duration, Instant};

const JOB_LIMIT: Duration = Duration::from_secs(300);
const INDEX_LAG: Duration = Duration::from_secs(20);
const UNCHANGED: &str = "The database did not change.";
const TYPES_PLACE: &str = "choscordb_value_types";
const ALL_KEYS: &str = "*";
const MANY: usize = 3_000;

struct Shop {
    engine: NosqlEngine,
    variable: &'static str,
    place: &'static str,
    empty: &'static str,
    reads: &'static [&'static str],
    objects: &'static [&'static str],
    tables: &'static [&'static str],
}

struct Side {
    shop: Shop,
    connection: ConnectionId,
}

struct Trial {
    engine: Engine,
    catalog: Catalog,
    source: Side,
    target: Side,
    folder: tempfile::TempDir,
}

fn fixture(shop: &Shop) -> Fixture {
    let mut fixture = servers::store(shop.engine, shop.variable);
    if let ConnectionOptions::Nosql { database, .. } = &mut fixture.options {
        *database = shop.place.into();
    }
    fixture
}

fn make_place(shop: &Shop) {
    if shop.engine.format() != NosqlEngine::Cassandra {
        return;
    }
    let runtime = tokio::runtime::Runtime::new().unwrap();
    runtime.block_on(async {
        let mut connection = servers::nosql(shop.engine, shop.variable).await;
        let sql = format!(
            "CREATE KEYSPACE IF NOT EXISTS {} WITH replication = {{'class': 'NetworkTopologyStrategy', 'replication_factor': 1}}",
            shop.place
        );
        crate::query(&mut *connection, &sql).await.unwrap();
        connection.close().await.unwrap();
    });
}

fn statements(text: &str) -> impl Iterator<Item = &str> {
    text.split("\nGO\n")
        .map(str::trim)
        .filter(|text| !text.is_empty())
}

fn job(engine: &mut Engine, cancels: bool, started: impl Fn(&Event) -> bool) -> Check<Vec<String>> {
    let mut output = Vec::new();
    loop {
        let event = wait_within(engine, JOB_LIMIT, |event| {
            matches!(
                event,
                Event::BackupOutput { .. }
                    | Event::BackupFinished { .. }
                    | Event::BackupFailed { .. }
                    | Event::MigrationProgress { .. }
                    | Event::MigrationFinished { .. }
                    | Event::MigrationFailed { .. }
            )
        })?;
        let stops = cancels && started(&event);
        match event {
            Event::BackupOutput { run, line } => {
                output.push(line);
                if stops {
                    engine.cancel_export(run).unwrap();
                }
            }
            Event::MigrationProgress { run, .. } if stops => {
                engine.cancel_export(run).unwrap();
            }
            Event::BackupFailed { error, .. } | Event::MigrationFailed { error, .. } => {
                return Err(error.message);
            }
            Event::MigrationFinished { notes, .. } => {
                output.extend(notes);
                return Ok(output);
            }
            Event::BackupFinished { .. } => return Ok(output),
            _ => {}
        }
    }
}

impl Trial {
    fn new(source: Shop, target: Shop) -> Self {
        let mut drivers = vec![fixture(&source).driver];
        if source.engine != target.engine {
            drivers.push(fixture(&target).driver);
        }
        let mut engine = Engine::new(EngineConfig::default(), drivers).unwrap();
        let exchanged = source.engine != target.engine;
        let mut catalog = catalog(match source.engine.format() {
            NosqlEngine::Redis => "redis",
            NosqlEngine::Cassandra => "cassandra",
            other => other.traits().id,
        });
        if exchanged {
            catalog.types.retain(|column| column.declared != "stream");
        }
        let mut open = |shop: Shop| {
            make_place(&shop);
            let options = fixture(&shop).options;
            let connection = engine.connect(shop.engine.traits().id, options).unwrap();
            wait(&mut engine, |event| {
                matches!(event, Event::Connected { .. })
            })
            .unwrap();
            Side { shop, connection }
        };
        let (source, target) = (open(source), open(target));
        Self {
            engine,
            catalog,
            source,
            target,
            folder: tempfile::tempdir().unwrap(),
        }
    }

    fn store(&self) -> &Store {
        self.catalog.store.as_ref().unwrap()
    }

    fn run(&mut self, target: bool, text: &str) -> Vec<String> {
        let side = if target { &self.target } else { &self.source };
        let place = side.shop.place;
        let text = text.replace("{place}", place).replace(TYPES_PLACE, place);
        let found = rows(&mut self.engine, side.connection, &text);
        let found = found.unwrap_or_else(|problem| panic!("{problem}"));
        found
            .iter()
            .map(|row| format!("{:?}", row.iter().map(shown).collect::<Vec<_>>()))
            .collect()
    }

    fn empty(&mut self, target: bool) {
        let side = if target { &self.target } else { &self.source };
        let shop = &side.shop;
        let (connection, place) = (side.connection, shop.place);
        for text in statements(shop.empty) {
            let names: Vec<String> = if text.contains("{name}") {
                self.names()
            } else {
                vec![String::new()]
            };
            for name in names {
                let text = text.replace("{place}", place).replace("{name}", &name);
                if let Err(absent) = rows(&mut self.engine, connection, &text) {
                    println!("nothing to remove: {absent}");
                }
            }
        }
    }

    fn type_names(&self) -> Vec<String> {
        (0..self.catalog.types.len())
            .map(|number| format!("types_{number}"))
            .collect()
    }

    fn names(&self) -> Vec<String> {
        let own = self.source.shop.tables.iter().map(|name| (*name).into());
        self.type_names().into_iter().chain(own).collect()
    }

    fn object(&self, target: bool, name: &str) -> ObjectId {
        let shop = if target {
            &self.target.shop
        } else {
            &self.source.shop
        };
        let (id, place) = (shop.engine.traits().id, shop.place);
        let mut path = self.store().table_id.split(':');
        let (kind, _, name_part) = (path.next(), path.next(), path.next());
        let place = match shop.engine.format() {
            NosqlEngine::Redis => format!("db{place}"),
            NosqlEngine::Elasticsearch => "docker-cluster".into(),
            _ => place.into(),
        };
        let name = match name {
            ALL_KEYS => ALL_KEYS.into(),
            name => name_part.unwrap().replace("{table}", name),
        };
        ObjectId(format!("{id}:{}:{place}:{name}", kind.unwrap()))
    }

    fn setup(&mut self) {
        for text in self.catalog.setup.clone() {
            self.run(false, &text);
        }
        for text in self
            .source
            .shop
            .objects
            .iter()
            .flat_map(|text| statements(text))
        {
            self.run(false, text);
        }
        for text in many(self.source.shop.engine) {
            self.run(false, &text);
        }
        for number in 0..self.catalog.types.len() {
            let column = &self.catalog.types[number];
            let store = self.store();
            let name = format!("types_{number}");
            let filled = |text: &str| {
                text.replace("{type}", &column.declared)
                    .replace("{table}", &name)
            };
            let create = store.create.iter().map(|create| filled(create));
            let inserts = (1..).zip(&column.values).map(|(id, sample)| {
                filled(
                    &store
                        .insert
                        .replace("{value}", &sample.0)
                        .replace("{id}", &id.to_string()),
                )
            });
            for text in create.chain(inserts).collect::<Vec<_>>() {
                self.run(false, &text);
            }
        }
    }

    fn browse(&mut self, target: bool, name: &str) -> Vec<String> {
        let object = self.object(target, name);
        let side = if target { &self.target } else { &self.source };
        let query = self
            .engine
            .open_object_data(
                side.connection,
                object.clone(),
                ObjectDataTime::Current,
                QueryOptions::default(),
            )
            .unwrap();
        self.engine.fetch_page(query).unwrap();
        let page = wait(
            &mut self.engine,
            |event| matches!(event, Event::Page { query: done, .. } if *done == query),
        );
        let Ok(Event::Page { page, .. }) = page else {
            panic!("{object:?}: {page:?}")
        };
        self.engine.release_query(query).unwrap();
        let mut found: Vec<_> = page
            .rows
            .iter()
            .map(|row| format!("{:?}", row.iter().map(shown).collect::<Vec<_>>()))
            .collect();
        found.sort();
        found
    }

    fn holds_the_source(&mut self) {
        let (from, into) = (self.source.shop.place, self.target.shop.place);
        let mut problems = Vec::new();
        for name in self.type_names() {
            let (wanted, stored) = (self.browse(false, &name), self.browse(true, &name));
            assert!(!wanted.is_empty(), "{name} has no value");
            if wanted != stored {
                problems.push(format!("{name}: {wanted:?} became {stored:?}"));
            }
        }
        for text in self.source.shop.reads {
            let wanted = self.run(false, text);
            assert!(!wanted.is_empty(), "{text} finds nothing");
            let mut stored = Vec::new();
            let ends = Instant::now() + INDEX_LAG;
            while wanted != stored && Instant::now() < ends {
                let found = self.run(true, text);
                stored = found.iter().map(|row| row.replace(into, from)).collect();
            }
            if wanted != stored {
                problems.push(format!("{text}: {wanted:?} became {stored:?}"));
            }
        }
        assert!(problems.is_empty(), "{}", problems.join("\n"));
    }

    fn file(&mut self, target: bool, name: &str, cancels: bool) -> Check<Vec<String>> {
        let direction = if target && name == "first" {
            BackupDirection::Restore
        } else {
            BackupDirection::Backup
        };
        let codes = match direction {
            BackupDirection::Backup => vec!["leave_out".to_owned()],
            BackupDirection::Restore => Vec::new(),
        };
        let file = self.folder.path().join(name);
        let request = BackupRequest::new(direction, file.to_str().unwrap(), "", &codes)?;
        let side = if target { &self.target } else { &self.source };
        self.engine
            .start_backup(side.connection, request)
            .map_err(|error| error.to_string())?;
        job(&mut self.engine, cancels, |_| true)
    }

    fn copy(&mut self, cancels: bool) -> Check<Vec<String>> {
        let tables = self
            .names()
            .into_iter()
            .map(|name| TableExportObject {
                object_id: self.object(false, &name).0,
                qualified_name: name,
                kind: "table".into(),
                relation_subtype: String::new(),
            })
            .collect();
        self.engine
            .start_migration(
                self.source.connection,
                self.target.connection,
                MigrationRequest { tables },
            )
            .map_err(|error| error.to_string())?;
        job(
            &mut self.engine,
            cancels,
            |event| matches!(event, Event::MigrationProgress { rows, .. } if *rows > 0),
        )
    }

    fn head(&self, name: &str, place: &str) -> Vec<String> {
        let file = std::fs::File::open(self.folder.path().join(name)).unwrap();
        let lines = std::io::BufReader::new(flate2::read::GzDecoder::new(file));
        let first = std::io::BufRead::lines(lines).next().unwrap().unwrap();
        let head: serde_json::Value = serde_json::from_str(&first).unwrap();
        let objects = head["objects"].as_array().unwrap().iter();
        let mut objects: Vec<_> = objects
            .map(|object| object.to_string().replace(place, "{place}"))
            .collect();
        objects.sort();
        objects
    }
}

fn unchanged(ended: Check<Vec<String>>) -> String {
    let error = ended.unwrap_err();
    assert!(
        error.ends_with(UNCHANGED) || error.ends_with("The target database did not change."),
        "{error}"
    );
    error
}

fn many(engine: NosqlEngine) -> Vec<String> {
    let numbers = 0..MANY;
    match engine.format() {
        NosqlEngine::MongoDb => vec![format!(
            "db.people.aggregate([{{ $limit: 1 }}, {{ $project: {{ n: {{ $range: [0, {MANY}] }} }} }}, {{ $unwind: '$n' }}, {{ $project: {{ _id: '$n', body: {{ $concat: ['row ', {{ $toString: '$n' }}] }} }} }}, {{ $out: 'many' }}])"
        )],
        NosqlEngine::Redis => vec![format!(
            "EVAL \"for i=1,{MANY} do redis.call('SET','many:'..i,'row '..i) end return 1\" 0"
        )],
        NosqlEngine::Cassandra => numbers
            .collect::<Vec<_>>()
            .chunks(60)
            .map(|ids| {
                ids.iter()
                    .map(|id| format!("INSERT INTO many (id, body) VALUES ({id}, 'row {id}');\n"))
                    .collect()
            })
            .collect(),
        NosqlEngine::InfluxDb => {
            let lines: Vec<_> = numbers
                .map(|id| {
                    let time = 1_700_000_000_000_000_000_u64 + id as u64 / 7;
                    format!("many,id={id} body=\"row {id}\",n={id}i {time}")
                })
                .collect();
            vec![format!("INSERT {}", lines.join("\n"))]
        }
        NosqlEngine::Elasticsearch => {
            let lines: String = numbers
                .map(|id| {
                    format!("{{\"index\":{{\"_id\":\"{id}\"}}}}\n{{\"body\":\"row {id}\"}}\n")
                })
                .collect();
            vec![format!("POST /many/_bulk?refresh=true\n{lines}")]
        }
        _ => (0..200)
            .map(|id| {
                let body = "x".repeat(7_500);
                format!("INSERT INTO \"many\" VALUE {{'id': '{id}', 'body': '{body}'}}")
            })
            .collect(),
    }
}

fn keeps_everything(source: Shop, target: Shop) {
    let label = format!(
        "{} to {}",
        source.engine.traits().label,
        target.engine.traits().label
    );
    let same_product = source.engine == target.engine;
    let mut trial = Trial::new(source, target);
    trial.empty(false);
    trial.empty(true);
    trial.setup();
    let output = trial.file(false, "first", false).unwrap();
    println!("{label}: {output:#?}");
    match trial.file(true, "first", true) {
        Err(error) => println!("{label}: {}", unchanged(Err(error))),
        Ok(_) => {
            println!("{label}: the restore ended before the cancel");
            trial.empty(true);
        }
    }
    trial.file(true, "first", false).unwrap();
    trial.holds_the_source();
    trial.file(true, "second", false).unwrap();
    if same_product {
        let source = trial.head("first", trial.source.shop.place);
        assert_eq!(source, trial.head("second", trial.target.shop.place));
    }
    println!("{label}: {}", unchanged(trial.file(true, "first", false)));
    trial.holds_the_source();
    trial.empty(true);
    match trial.copy(true) {
        Err(error) => println!("{label}: {}", unchanged(Err(error))),
        Ok(_) => {
            println!("{label}: the copy ended before the cancel");
            trial.empty(true);
        }
    }
    println!("{label}: {:#?}", trial.copy(false).unwrap());
    trial.holds_the_source();
    println!("{label}: {}", unchanged(trial.copy(false)));
    trial.holds_the_source();
    trial.empty(false);
    trial.empty(true);
}

fn redis(engine: NosqlEngine, variable: &'static str, place: &'static str) -> Shop {
    Shop {
        engine,
        variable,
        place,
        empty: "FLUSHDB",
        reads: &[
            "DBSIZE",
            "GET note:long",
            "GET \"odd name\\x00\\xff:1\"",
            "EVAL \"local life = redis.call('TTL', 'note:short') return life > 2000 and life <= 3000\" 0",
            "TTL note:long",
            "ZRANGE shop:scores 0 -1 WITHSCORES",
            "PFCOUNT shop:visits",
            "STRLEN shop:bits",
            "GET many:3000",
        ],
        objects: &[include_str!("objects/redis.redis")],
        tables: &["note", "shop", "many", ALL_KEYS],
    }
}

fn with_streams(shop: Shop) -> Shop {
    Shop {
        objects: &[
            include_str!("objects/redis.redis"),
            include_str!("objects/streams.redis"),
        ],
        reads: &[
            "XRANGE shop:events - +",
            "XPENDING shop:events readers",
            "DBSIZE",
        ],
        ..shop
    }
}

fn cassandra(engine: NosqlEngine, variable: &'static str, place: &'static str) -> Shop {
    Shop {
        engine,
        variable,
        place,
        empty: "DROP KEYSPACE IF EXISTS {place}\nGO\nCREATE KEYSPACE {place} WITH replication = {'class': 'NetworkTopologyStrategy', 'replication_factor': 1}",
        reads: &[
            "SELECT * FROM {place}.people",
            "SELECT * FROM {place}.people WHERE name = 'An'",
            "SELECT * FROM {place}.\"OddName\"",
            "SELECT * FROM {place}.hits",
            "SELECT COUNT(*) FROM {place}.empty",
            "SELECT COUNT(*) FROM {place}.many",
            "SELECT body FROM {place}.many WHERE id = 2999",
        ],
        objects: &[include_str!("objects/cassandra.cql")],
        tables: &["people", "OddName", "hits", "empty", "many"],
    }
}

fn mongodb(place: &'static str) -> Shop {
    Shop {
        engine: NosqlEngine::MongoDb,
        variable: "CHOSCORDB_TEST_MONGODB",
        place,
        empty: "db.dropDatabase()",
        reads: &[
            "db.people.find({}).sort({ _id: 1 })",
            "db.log.find({})",
            "db.points.find({}).sort({ t: 1 })",
            "db.getCollection('odd name é').find({})",
            "db.many.countDocuments({})",
            "db.many.find({ _id: 2999 })",
        ],
        objects: &[include_str!("objects/mongodb.mongodb")],
        tables: &["people", "log", "empty", "odd name é", "points", "many"],
    }
}

fn influxdb(variable: &'static str, place: &'static str) -> Shop {
    Shop {
        engine: NosqlEngine::InfluxDb,
        variable,
        place,
        empty: "DROP MEASUREMENT \"{name}\"",
        reads: &[
            "SELECT * FROM \"weather, daily\"",
            "SELECT COUNT(n) FROM many",
            "SELECT body FROM many WHERE id = '2999'",
        ],
        objects: &[include_str!("objects/influxdb.influxql")],
        tables: &["weather, daily", "many"],
    }
}

fn elasticsearch(variable: &'static str) -> Shop {
    Shop {
        engine: NosqlEngine::Elasticsearch,
        variable,
        place: "",
        empty: "DELETE /{name}?ignore_unavailable=true",
        reads: &[
            "GET /people/_doc/1?routing=hue&_source_exclude_vectors=false",
            "GET /people/_doc/odd%20id%2F2?routing=da",
            "GET /people/_alias",
            "GET /kept/_doc/1",
            "GET /kept/_settings/index.blocks.*",
            "GET /empty/_mapping",
            "GET /many/_count",
        ],
        objects: &[include_str!("objects/elasticsearch.http")],
        tables: &["people", "empty", "kept", "many"],
    }
}

fn dynamodb(place: &'static str) -> Shop {
    Shop {
        engine: NosqlEngine::DynamoDb,
        variable: "CHOSCORDB_TEST_DYNAMODB",
        place,
        empty: "DROP TABLE \"{name}\";",
        reads: &[
            "SELECT * FROM \"orders\" WHERE shop = 'hue'",
            "SELECT id FROM \"many\" WHERE id = '59'",
        ],
        objects: &[include_str!("objects/dynamodb.partiql")],
        tables: &["orders", "empty", "many"],
    }
}

const REDIS: (NosqlEngine, &str) = (NosqlEngine::Redis, "CHOSCORDB_TEST_REDIS");
const VALKEY: (NosqlEngine, &str) = (NosqlEngine::Valkey, "CHOSCORDB_TEST_VALKEY");
const CASSANDRA: (NosqlEngine, &str) = (NosqlEngine::Cassandra, "CHOSCORDB_TEST_CASSANDRA");
const SCYLLADB: (NosqlEngine, &str) = (NosqlEngine::ScyllaDb, "CHOSCORDB_TEST_SCYLLADB");

#[test]
#[ignore = "requires disposable Redis server"]
fn redis_backs_up_and_copies_everything() {
    let source = with_streams(redis(REDIS.0, REDIS.1, "3"));
    keeps_everything(source, redis(REDIS.0, REDIS.1, "4"));
}

#[test]
#[ignore = "requires disposable Valkey server"]
fn valkey_backs_up_and_copies_everything() {
    let source = with_streams(redis(VALKEY.0, VALKEY.1, "3"));
    keeps_everything(source, redis(VALKEY.0, VALKEY.1, "4"));
}

#[test]
#[ignore = "requires disposable Redis and Valkey servers"]
fn redis_and_valkey_exchange_each_form_that_both_know() {
    for (from, to) in [(REDIS, VALKEY), (VALKEY, REDIS)] {
        keeps_everything(redis(from.0, from.1, "5"), redis(to.0, to.1, "5"));
    }
}

#[test]
#[ignore = "requires disposable Redis and Valkey servers"]
fn a_new_form_of_redis_does_not_go_to_valkey_in_part() {
    let source = with_streams(redis(REDIS.0, REDIS.1, "6"));
    let mut trial = Trial::new(source, redis(VALKEY.0, VALKEY.1, "6"));
    trial.empty(false);
    trial.empty(true);
    trial.setup();
    let error = unchanged(trial.copy(false));
    assert!(error.contains("the key shop:events"), "{error}");
    assert_eq!(trial.run(true, "DBSIZE"), ["[(\"integer\", \"0\")]"]);
    trial.empty(false);
}

#[test]
#[ignore = "requires disposable Cassandra server"]
fn cassandra_backs_up_and_copies_everything() {
    let source = Shop {
        objects: &[
            include_str!("objects/cassandra.cql"),
            include_str!("objects/vectors.cql"),
        ],
        tables: &["people", "OddName", "hits", "empty", "many", "meanings"],
        ..cassandra(CASSANDRA.0, CASSANDRA.1, "backup_source")
    };
    keeps_everything(source, cassandra(CASSANDRA.0, CASSANDRA.1, "backup_target"));
}

#[test]
#[ignore = "requires disposable ScyllaDB server"]
fn scylladb_backs_up_and_copies_everything() {
    let source = Shop {
        objects: &[
            include_str!("objects/cassandra.cql"),
            include_str!("objects/views.cql"),
        ],
        ..cassandra(SCYLLADB.0, SCYLLADB.1, "backup_source")
    };
    keeps_everything(source, cassandra(SCYLLADB.0, SCYLLADB.1, "backup_target"));
}

#[test]
#[ignore = "requires disposable Cassandra and ScyllaDB servers"]
fn cassandra_and_scylladb_exchange_everything() {
    for (from, to) in [(CASSANDRA, SCYLLADB), (SCYLLADB, CASSANDRA)] {
        keeps_everything(
            cassandra(from.0, from.1, "backup_source"),
            cassandra(to.0, to.1, "backup_target"),
        );
    }
}

#[test]
#[ignore = "requires disposable Cassandra and ScyllaDB servers"]
fn a_copy_uses_the_types_that_the_target_has_and_keeps_them() {
    for (engine, variable) in [CASSANDRA, SCYLLADB] {
        let mut trial = Trial::new(
            cassandra(engine, variable, "backup_source"),
            cassandra(engine, variable, "backup_target"),
        );
        trial.empty(false);
        trial.empty(true);
        trial.setup();
        let types = "SELECT type_name FROM system_schema.types WHERE keyspace_name = '{place}'";
        trial.run(true, "CREATE TYPE {place}.address (street text, zip int)");
        trial.run(true, "CREATE TYPE {place}.contact (home text)");
        let error = unchanged(trial.copy(false));
        assert!(
            error.contains("the type contact with other fields"),
            "{error}"
        );
        trial.run(true, "DROP TYPE {place}.contact");
        assert_eq!(trial.run(true, types), ["[(\"text\", \"address\")]"]);
        trial.copy(false).unwrap();
        trial.holds_the_source();
        trial.empty(false);
        trial.empty(true);
    }
}

#[test]
#[ignore = "requires disposable MongoDB server"]
fn mongodb_backs_up_and_copies_everything() {
    keeps_everything(mongodb("backup_source"), mongodb("backup_target"));
}

#[test]
#[ignore = "requires disposable InfluxDB servers"]
fn influxdb_backs_up_and_copies_everything() {
    for variable in [
        "CHOSCORDB_TEST_INFLUXDB1",
        "CHOSCORDB_TEST_INFLUXDB2",
        "CHOSCORDB_TEST_INFLUXDB3",
    ] {
        println!("{variable}");
        keeps_everything(
            influxdb(variable, "backup_source"),
            influxdb(variable, "backup_target"),
        );
    }
}

#[test]
#[ignore = "requires two disposable Elasticsearch servers"]
fn elasticsearch_backs_up_and_copies_everything() {
    keeps_everything(
        elasticsearch("CHOSCORDB_TEST_ELASTICSEARCH"),
        elasticsearch("CHOSCORDB_TEST_ELASTICSEARCH_COPIES"),
    );
}

#[test]
#[ignore = "requires disposable DynamoDB server"]
fn dynamodb_backs_up_and_copies_everything() {
    keeps_everything(dynamodb("us-east-1"), dynamodb("eu-west-1"));
}
