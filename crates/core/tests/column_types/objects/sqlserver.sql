CREATE SCHEMA sales
GO
CREATE TYPE sales.code FROM varchar(10) NOT NULL
GO
CREATE SEQUENCE sales.numbers AS int START WITH 5 INCREMENT BY 5
GO
CREATE FUNCTION sales.tax (@price decimal(10, 2)) RETURNS decimal(10, 2) AS BEGIN RETURN @price * 0.1 END
GO
CREATE TABLE sales.customers (
  id int IDENTITY(10, 5) NOT NULL CONSTRAINT customers_key PRIMARY KEY,
  code sales.code CONSTRAINT customers_code UNIQUE,
  name nvarchar(50) NOT NULL CONSTRAINT customers_name DEFAULT N'it''s new',
  version rowversion
)
GO
CREATE TABLE sales.orders (
  id int NOT NULL CONSTRAINT orders_next DEFAULT (NEXT VALUE FOR sales.numbers) CONSTRAINT orders_key PRIMARY KEY NONCLUSTERED,
  customer int NOT NULL,
  price decimal(10, 2) NOT NULL,
  tax AS (sales.tax(price)),
  parent int NULL
)
GO
CREATE TABLE sales.moments (moment datetimeoffset(7) NOT NULL)
GO
INSERT INTO sales.moments VALUES ('2024-02-29 12:34:56.1234567 +05:30'), ('0001-01-01 00:00:00 -14:00')
GO
INSERT INTO sales.customers (code, name) VALUES ('a', N'Ánh'), ('b', N'Bình'), ('c', N'Quote ''q''')
GO
DELETE FROM sales.customers WHERE code = 'c'
GO
INSERT INTO sales.orders (customer, price) VALUES (10, 1.5), (10, 2.5), (15, 4)
GO
INSERT INTO sales.orders (customer, price) VALUES (15, -1)
GO
ALTER TABLE sales.orders WITH NOCHECK ADD CONSTRAINT orders_price CHECK (price >= 0)
GO
ALTER TABLE sales.orders ADD CONSTRAINT orders_customer FOREIGN KEY (customer) REFERENCES sales.customers (id) ON DELETE CASCADE
GO
ALTER TABLE sales.orders ADD CONSTRAINT orders_parent FOREIGN KEY (parent) REFERENCES sales.orders (id)
GO
ALTER TABLE sales.orders NOCHECK CONSTRAINT orders_parent
GO
CREATE CLUSTERED INDEX orders_by_customer ON sales.orders (customer, id DESC)
GO
CREATE INDEX orders_large ON sales.orders (price) INCLUDE (customer) WHERE price > 2
GO
CREATE VIEW sales.totals AS SELECT customer, SUM(price) AS total FROM sales.orders GROUP BY customer
GO
CREATE VIEW sales.all_totals AS SELECT customer, total FROM sales.totals
GO
CREATE VIEW sales.kept WITH SCHEMABINDING AS SELECT customer, COUNT_BIG(*) AS number FROM sales.orders GROUP BY customer
GO
CREATE UNIQUE CLUSTERED INDEX kept_key ON sales.kept (customer)
GO
CREATE PROCEDURE sales.show_orders @customer int AS SELECT id FROM sales.orders WHERE customer = @customer
GO
CREATE TRIGGER sales.orders_added ON sales.orders AFTER INSERT AS THROW 50000, 'A restore must not fire this trigger.', 1
GO
CREATE TRIGGER sales.customers_added ON sales.customers AFTER INSERT AS SET NOCOUNT ON
GO
DISABLE TRIGGER sales.customers_added ON sales.customers
GO
CREATE SYNONYM sales.buyers FOR sales.customers
GO
EXEC sys.sp_addextendedproperty N'MS_Description', N'Who buys', N'SCHEMA', N'sales', N'TABLE', N'customers'
GO
EXEC sys.sp_addextendedproperty N'MS_Description', N'The buyer''s name', N'SCHEMA', N'sales', N'TABLE', N'customers', N'COLUMN', N'name'
