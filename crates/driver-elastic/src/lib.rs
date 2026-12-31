mod answer;
mod connect;
mod documents;
mod store;
mod transfer;

pub type ElasticDriver = choscordb_nosql::NosqlDriver<connect::Elastic>;
