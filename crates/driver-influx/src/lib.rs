mod catalog;
mod connect;
mod reply;
mod store;
mod transfer;

pub type InfluxDriver = choscordb_nosql::NosqlDriver<connect::Influx>;
