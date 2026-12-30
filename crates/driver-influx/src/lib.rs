mod catalog;
mod connect;
mod reply;
mod store;

pub type InfluxDriver = choscordb_nosql::NosqlDriver<connect::Influx>;
