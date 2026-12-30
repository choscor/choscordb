mod answer;
mod connect;
mod documents;
mod store;

pub type ElasticDriver = choscordb_nosql::NosqlDriver<connect::Elastic>;
