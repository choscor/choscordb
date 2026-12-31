CREATE MATERIALIZED VIEW {place}.people_by_name AS SELECT name, shop, id FROM {place}.people WHERE name IS NOT NULL AND shop IS NOT NULL AND id IS NOT NULL PRIMARY KEY (name, shop, id)
