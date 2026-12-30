CREATE SEQUENCE numbers START WITH 5 INCREMENT BY 5 NOCACHE
GO
CREATE FUNCTION louder (word VARCHAR2) RETURN VARCHAR2 DETERMINISTIC AS BEGIN RETURN UPPER(word) || '!'; END;
GO
CREATE TABLE customers (
  id NUMBER GENERATED ALWAYS AS IDENTITY,
  name VARCHAR2(50 CHAR) DEFAULT 'it''s new' NOT NULL,
  loud AS (SUBSTR(louder(name), 1, 60)),
  CONSTRAINT customers_key PRIMARY KEY (id)
)
GO
CREATE TABLE orders (
  id NUMBER(10) DEFAULT numbers.NEXTVAL CONSTRAINT orders_key PRIMARY KEY,
  customer NUMBER NOT NULL,
  price NUMBER(10, 2) NOT NULL,
  tax AS (price / 10),
  CONSTRAINT orders_customer FOREIGN KEY (customer) REFERENCES customers (id) ON DELETE CASCADE
)
GO
CREATE TABLE moments (id NUMBER, moment TIMESTAMP(9) WITH TIME ZONE)
GO
INSERT INTO moments VALUES (1, TIMESTAMP '2024-02-29 12:34:56.123456789 +05:30')
GO
INSERT INTO moments VALUES (2, TO_TIMESTAMP_TZ('2024-11-03 01:30:00 US/Eastern EDT', 'YYYY-MM-DD HH24:MI:SS TZR TZD'))
GO
INSERT INTO moments VALUES (3, TO_TIMESTAMP_TZ('2024-11-03 01:30:00 US/Eastern EST', 'YYYY-MM-DD HH24:MI:SS TZR TZD'))
GO
CREATE TABLE pages (id NUMBER, page XMLTYPE)
GO
INSERT INTO pages VALUES (1, XMLTYPE('<a href="x">it''s</a>'))
GO
CREATE GLOBAL TEMPORARY TABLE working (id NUMBER) ON COMMIT PRESERVE ROWS
GO
INSERT INTO customers (name) VALUES ('An')
GO
INSERT INTO customers (name) VALUES ('Bình')
GO
INSERT INTO orders (customer, price) VALUES (1, 1.5)
GO
INSERT INTO orders (customer, price) VALUES (1, -2.5)
GO
ALTER TABLE orders ADD CONSTRAINT orders_price CHECK (price >= 0) ENABLE NOVALIDATE
GO
CREATE INDEX orders_by_customer ON orders (customer, price DESC)
GO
CREATE INDEX customers_low ON customers (LOWER(name))
GO
CREATE VIEW totals AS SELECT customer, SUM(price) AS total FROM orders GROUP BY customer
GO
CREATE VIEW all_totals AS SELECT customer, total FROM totals
GO
CREATE MATERIALIZED VIEW kept AS SELECT customer, SUM(price) AS total FROM orders GROUP BY customer
GO
CREATE PACKAGE shop AS FUNCTION price_of(customer_id NUMBER) RETURN NUMBER; END;
GO
CREATE PACKAGE BODY shop AS FUNCTION price_of(customer_id NUMBER) RETURN NUMBER AS answer NUMBER; BEGIN SELECT SUM(price) INTO answer FROM orders WHERE customer = customer_id; RETURN answer; END; END;
GO
CREATE PROCEDURE forget (customer_id NUMBER) AS BEGIN DELETE FROM orders WHERE customer = customer_id; END;
GO
CREATE TRIGGER orders_added BEFORE INSERT ON orders FOR EACH ROW BEGIN IF :NEW.price > 0 THEN RAISE_APPLICATION_ERROR(-20001, 'A restore must not fire this trigger.'); END IF; END;
GO
CREATE TRIGGER customers_added BEFORE INSERT ON customers BEGIN NULL; END;
GO
ALTER TRIGGER customers_added DISABLE
GO
CREATE SYNONYM buyers FOR customers
GO
COMMENT ON COLUMN customers.name IS 'The buyer''s name'
