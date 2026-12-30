CREATE TABLE people (id UInt64, name String DEFAULT 'it''s new', upper String ALIAS upper(name), made DateTime('Asia/Ho_Chi_Minh') MATERIALIZED now(), INDEX by_name name TYPE bloom_filter GRANULARITY 1, PROJECTION by_name (SELECT id ORDER BY name)) ENGINE = MergeTree PARTITION BY id % 3 ORDER BY id COMMENT 'Who buys'
GO
INSERT INTO people (id, name) VALUES (1, 'Ánh'), (2, 'back\\slash'), (3, unhex('FF00FE'))
GO
CREATE TABLE versions (id UInt64, version UInt64) ENGINE = ReplacingMergeTree(version) ORDER BY id
GO
SYSTEM STOP MERGES versions
GO
INSERT INTO versions VALUES (1, 1)
GO
INSERT INTO versions VALUES (1, 2)
GO
CREATE TABLE totals (id UInt64, total AggregateFunction(sum, UInt64)) ENGINE = AggregatingMergeTree ORDER BY id
GO
INSERT INTO totals SELECT number % 2, sumState(number) FROM numbers(10) GROUP BY number % 2
GO
CREATE TABLE signs (id UInt64, sign Int8) ENGINE = CollapsingMergeTree(sign) ORDER BY id
GO
INSERT INTO signs SETTINGS optimize_on_insert = 0 VALUES (1, 1), (1, -1), (2, 1)
GO
CREATE TABLE notes (id UInt64) ENGINE = Log
GO
INSERT INTO notes VALUES (7)
GO
CREATE VIEW totals_of_people AS SELECT id, length(name) AS total FROM people
GO
CREATE VIEW all_people AS SELECT id, total FROM totals_of_people
GO
CREATE TABLE target (id UInt64) ENGINE = MergeTree ORDER BY id
GO
INSERT INTO target VALUES (100)
GO
CREATE MATERIALIZED VIEW copied TO target AS SELECT id FROM people
GO
CREATE DICTIONARY names (id UInt64, name String) PRIMARY KEY id SOURCE(CLICKHOUSE(TABLE 'people' DB 'column_type_copies')) LIFETIME(0) LAYOUT(FLAT())
