mod command;
mod documents;
mod error;
mod scram;
mod statement;
mod store;
mod value;
mod wire;

pub type MongoDbDriver = choscordb_nosql::NosqlDriver<store::MongoServer>;
