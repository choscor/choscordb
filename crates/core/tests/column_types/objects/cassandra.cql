CREATE TYPE {place}.address (street text, zip int)
GO
CREATE TYPE {place}.contact (home frozen<address>, phones frozen<list<text>>)
GO
CREATE TABLE {place}.people (shop text, id int, note text static, name text, tags set<text>, visits list<int>, prices map<text, decimal>, contact frozen<contact>, spot tuple<int, text>, PRIMARY KEY ((shop), id)) WITH CLUSTERING ORDER BY (id DESC) AND comment = 'the people' AND default_time_to_live = 900000
GO
INSERT INTO {place}.people (shop, id, note, name, tags, visits, prices, contact, spot) VALUES ('hue', 1, 'main', 'An', {'a', 'b'}, [3, 1, 3], {'tea': 1.50}, {home: {street: 'Le Loi', zip: 7}, phones: ['1', '2']}, (1, 'x'))
GO
INSERT INTO {place}.people (shop, id, name) VALUES ('hue', 2, '')
GO
INSERT INTO {place}.people (shop, id, name) VALUES ('hue', 3, 'short') USING TTL 5000
GO
INSERT INTO {place}.people (shop, note) VALUES ('da nang', 'only a note')
GO
CREATE INDEX people_name ON {place}.people (name)
GO
CREATE TABLE {place}."Odd Name" ("Id" int, "a ""b""" text, PRIMARY KEY ("Id"))
GO
INSERT INTO {place}."Odd Name" ("Id", "a ""b""") VALUES (1, 'it''s')
GO
CREATE TABLE {place}.hits (id int, day date, seen counter, sold counter, PRIMARY KEY (id, day))
GO
UPDATE {place}.hits SET seen = seen + 5, sold = sold - 2 WHERE id = 1 AND day = '2024-01-31'
GO
UPDATE {place}.hits SET seen = seen + 1 WHERE id = 2 AND day = '2024-01-31'
GO
CREATE TABLE {place}.empty (id int PRIMARY KEY)
GO
CREATE TABLE {place}.many (id int PRIMARY KEY, body text)
