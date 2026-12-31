mod connect;
mod items;
mod signing;
mod store;
mod transfer;
mod value;

pub type DynamoDriver = choscordb_nosql::NosqlDriver<connect::Dynamo>;
