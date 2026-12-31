mod catalog;
mod connect;
mod frame;
mod kind;
mod store;
mod transfer;

pub type CassandraDriver = choscordb_nosql::NosqlDriver<connect::CqlServer<connect::Cassandra>>;
pub type ScyllaDriver = choscordb_nosql::NosqlDriver<connect::CqlServer<connect::Scylla>>;
