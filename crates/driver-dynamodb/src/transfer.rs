use crate::{connect::MISSING, items::defined, store::DynamoStore};
use async_trait::async_trait;
use choscordb_driver_api::{CatalogWindow, DriverError, ErrorKind, MAX_CATALOG_OBJECTS, Result};
use choscordb_nosql::{
    DatasetGroup, DatasetRef, DocumentStore, PartName, Patience, Records, Stored, StoredPart,
    Transfer, damaged,
};
use serde_json::{Value as Json, json};

const TABLE: &str = "table";
const ACTIVE: &str = "ACTIVE";
const ITEMS_IN_A_WRITE: usize = 25;
const SLOW_TABLE: &str = "DynamoDB did not make the table ready in time.";
const SLOW_WRITES: &str =
    "DynamoDB did not accept all items in time. The write capacity of the table can be too low.";

fn text<'a>(found: &'a Json, name: &str) -> Option<&'a str> {
    found.get(name).and_then(Json::as_str)
}

fn is_ready(described: &Json) -> bool {
    let indexes = described
        .get("GlobalSecondaryIndexes")
        .and_then(Json::as_array)
        .into_iter()
        .flatten();
    text(described, "TableStatus") == Some(ACTIVE)
        && indexes
            .into_iter()
            .all(|index| text(index, "IndexStatus") == Some(ACTIVE))
}

fn is_missing(error: &DriverError) -> bool {
    error.vendor_code.as_deref() == Some(MISSING)
}

fn json_text(value: &Json) -> String {
    value.to_string()
}

fn read(text: &str) -> Result<Json> {
    serde_json::from_str(text).map_err(|_| damaged())
}

impl DynamoStore {
    async fn state(&mut self, table: &str) -> Result<Option<Json>> {
        match self
            .call("DescribeTable", &json!({ "TableName": table }))
            .await
        {
            Ok(mut found) => found
                .get_mut("Table")
                .map(Json::take)
                .map(Some)
                .ok_or_else(|| self.unreadable()),
            Err(error) if is_missing(&error) => Ok(None),
            Err(error) => Err(error),
        }
    }

    async fn all_tables(&mut self) -> Result<Vec<DatasetRef>> {
        let region = self.region.clone();
        let window = CatalogWindow::new(0, MAX_CATALOG_OBJECTS as u32)?;
        let group = DatasetGroup {
            tag: TABLE,
            label: "",
            view: false,
        };
        let (found, more) = self.collections(&region, &group, window).await?;
        if more.is_some() {
            return Err(choscordb_driver_api::catalog_limit());
        }
        Ok(found
            .into_iter()
            .map(|table| DatasetRef::new(&region, table.name))
            .collect())
    }

    async fn expiry(&mut self, table: &str) -> Result<Option<String>> {
        let found = self
            .call("DescribeTimeToLive", &json!({ "TableName": table }))
            .await?;
        let life = found.get("TimeToLiveDescription");
        let enabled = life
            .and_then(|life| text(life, "TimeToLiveStatus"))
            .is_some_and(|status| status.starts_with("ENABL"));
        Ok(life
            .filter(|_| enabled)
            .and_then(|life| text(life, "AttributeName"))
            .map(str::to_owned))
    }

    async fn call_patiently(&mut self, operation: &str, body: &Json) -> Result<Json> {
        let mut patience = Patience::default();
        loop {
            match self.call(operation, body).await {
                Err(error) if error.kind == ErrorKind::ResourceLimit => {
                    patience.wait(&error.message).await?;
                }
                answer => return answer,
            }
        }
    }

    async fn write_items(&mut self, table: &str, items: &[Json]) -> Result<()> {
        let requests: Vec<_> = items
            .iter()
            .map(|item| json!({ "PutRequest": { "Item": item } }))
            .collect();
        let mut waiting = json!({ table: requests });
        let mut patience = Patience::default();
        loop {
            let sent = json!({ "RequestItems": waiting });
            let mut answer = self.call_patiently("BatchWriteItem", &sent).await?;
            waiting = answer
                .get_mut("UnprocessedItems")
                .map(Json::take)
                .unwrap_or_default();
            if waiting.as_object().is_none_or(|left| left.is_empty()) {
                return Ok(());
            }
            patience.wait(SLOW_WRITES).await?;
        }
    }
}

#[async_trait]
impl Transfer for DynamoStore {
    async fn contents(&mut self, chosen: Option<&[DatasetRef]>) -> Result<Stored> {
        let tables = match chosen {
            Some(chosen) => chosen.to_vec(),
            None => self.all_tables().await?,
        };
        let mut stored = Stored {
            scope: self.region.clone(),
            ..Default::default()
        };
        for table in tables {
            let described = self.describe(&table).await?;
            let mut part = StoredPart::new(TABLE, &table.name, json_text(&defined(&described)));
            let protected = described.get("DeletionProtectionEnabled") == Some(&Json::Bool(true));
            let expiry = self.expiry(&table.name).await?;
            if protected || expiry.is_some() {
                let finish = json!({ "expiry": expiry, "protected": protected });
                let label = format!("the expiry and protection of {}", table.name);
                part.finish = Some((label, json_text(&finish)));
            }
            stored.parts.push(part.with_records(table));
        }
        Ok(stored)
    }

    async fn taken(&mut self, part: &PartName) -> Result<bool> {
        Ok(self.state(&part.name).await?.is_some())
    }

    async fn create(&mut self, part: &PartName, definition: &str) -> Result<()> {
        let mut definition = read(definition)?;
        let fields = definition.as_object_mut().ok_or_else(damaged)?;
        fields.insert("TableName".into(), part.name.clone().into());
        self.call("CreateTable", &definition).await.map(drop)
    }

    async fn settle(&mut self, part: &PartName) -> Result<()> {
        let mut patience = Patience::default();
        while !self.state(&part.name).await?.as_ref().is_some_and(is_ready) {
            patience.wait(SLOW_TABLE).await?;
        }
        Ok(())
    }

    async fn records(&mut self, table: &DatasetRef, after: Option<String>) -> Result<Records> {
        let mut body = json!({ "TableName": table.name, "ConsistentRead": true });
        if let (Some(after), Some(body)) = (after, body.as_object_mut()) {
            body.insert("ExclusiveStartKey".into(), read(&after)?);
        }
        let found = self.call_patiently("Scan", &body).await?;
        let items = found.get("Items").ok_or_else(|| self.unreadable())?;
        let count = items.as_array().ok_or_else(|| self.unreadable())?.len();
        Ok(Records {
            part: PartName {
                kind: TABLE.into(),
                name: table.name.clone(),
            },
            content: json_text(items),
            count: count as u64,
            next: found.get("LastEvaluatedKey").map(json_text),
        })
    }

    async fn add(&mut self, part: &PartName, content: &str) -> Result<()> {
        let items = read(content)?;
        let items = items.as_array().ok_or_else(damaged)?;
        for items in items.chunks(ITEMS_IN_A_WRITE) {
            self.write_items(&part.name, items).await?;
        }
        Ok(())
    }

    async fn count(&mut self, part: &PartName) -> Result<Option<u64>> {
        let mut count = 0;
        let mut body = json!({ "TableName": part.name, "ConsistentRead": true, "Select": "COUNT" });
        loop {
            let found = self.call_patiently("Scan", &body).await?;
            count += found
                .get("Count")
                .and_then(Json::as_u64)
                .ok_or_else(|| self.unreadable())?;
            match (found.get("LastEvaluatedKey"), body.as_object_mut()) {
                (Some(last), Some(body)) => {
                    body.insert("ExclusiveStartKey".into(), last.clone());
                }
                _ => return Ok(Some(count)),
            }
        }
    }

    async fn finish(&mut self, part: &PartName, definition: &str) -> Result<()> {
        let definition = read(definition)?;
        if let Some(attribute) = text(&definition, "expiry") {
            let expiry = json!({
                "TableName": part.name,
                "TimeToLiveSpecification": { "Enabled": true, "AttributeName": attribute },
            });
            self.call("UpdateTimeToLive", &expiry).await?;
        }
        if definition.get("protected") == Some(&Json::Bool(true)) {
            let protection = json!({ "TableName": part.name, "DeletionProtectionEnabled": true });
            self.call("UpdateTable", &protection).await?;
        }
        Ok(())
    }

    async fn remove(&mut self, part: &PartName) -> Result<()> {
        let mut patience = Patience::default();
        while let Some(state) = self.state(&part.name).await? {
            if is_ready(&state) {
                if state.get("DeletionProtectionEnabled") == Some(&Json::Bool(true)) {
                    let open =
                        json!({ "TableName": part.name, "DeletionProtectionEnabled": false });
                    self.call("UpdateTable", &open).await?;
                }
                let delete = json!({ "TableName": part.name });
                match self.call("DeleteTable", &delete).await {
                    Err(error)
                        if !is_missing(&error)
                            && error.vendor_code.as_deref() != Some("ResourceInUseException") =>
                    {
                        return Err(error);
                    }
                    _ => {}
                }
            }
            patience
                .wait("DynamoDB did not delete the new table in time.")
                .await?;
        }
        Ok(())
    }
}
