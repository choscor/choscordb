use super::{ANSWER_LIMIT, NOT_SHARED, Opened, RUN_LIMIT, Service};
use crate::ConnectionProfile;
use choscordb_assistant::{ObjectsCall, ToolFailure};
use choscordb_driver_api::{CancelSignal, MetadataPage, ObjectId, SchemaObject, lowercase_hex};
use serde_json::{Map, Value, json};
use sha2::{Digest, Sha256};
use tokio::time::Instant;

const PAGE: u32 = 200;
const SIGNATURE: usize = 32;

impl Service {
    fn signature(&self, profile: &ConnectionProfile, object: &str) -> String {
        let text = format!("{}|{}|{object}", self.object_key, profile.id);
        let mut signature = lowercase_hex(&Sha256::digest(text));
        signature.truncate(SIGNATURE);
        signature
    }

    fn object_id(
        &self,
        profile: &ConnectionProfile,
        signed: &str,
    ) -> Result<ObjectId, ToolFailure> {
        signed
            .split_at_checked(SIGNATURE)
            .filter(|(signature, object)| *signature == self.signature(profile, object))
            .map(|(_, object)| ObjectId(object.to_owned()))
            .ok_or_else(|| {
                ToolFailure(
                    "This parent is not an id from list_objects. List the top level again.".into(),
                )
            })
    }

    fn object(&self, profile: &ConnectionProfile, object: &SchemaObject) -> Value {
        let mut shown = Map::new();
        let mut show = |key: &str, value: Value| shown.insert(key.into(), value);
        show("name", json!(object.name));
        show("kind", json!(format!("{:?}", object.kind).to_lowercase()));
        if object.qualified_name != object.name && !object.qualified_name.is_empty() {
            show("qualified_name", json!(object.qualified_name));
        }
        if let Some(column) = object.column_metadata() {
            show("type", json!(column.database_type));
            show("nullable", json!(column.nullable));
        }
        if object.has_children {
            let id = &object.id.0;
            show("id", json!(format!("{}{id}", self.signature(profile, id))));
        }
        Value::Object(shown)
    }

    async fn load(
        &self,
        profile: &ConnectionProfile,
        parent: Option<ObjectId>,
        offset: u64,
    ) -> Result<MetadataPage, ToolFailure> {
        let mut connection = match self.open(profile, true).await? {
            Opened::Ready(connection, _) => connection,
            Opened::CannotLock => match self.open(profile, false).await? {
                Opened::Ready(connection, _) => connection,
                Opened::CannotLock => return Err(ToolFailure(NOT_SHARED.into())),
            },
        };
        let page = tokio::time::timeout(
            RUN_LIMIT,
            connection.load_metadata_page(parent, offset, PAGE),
        )
        .await
        .map_err(|_| ToolFailure("The database did not list its objects in time.".into()))?
        .map_err(|error| ToolFailure(error.message))?;
        connection
            .close()
            .await
            .map_err(|error| ToolFailure(error.message))?;
        Ok(page)
    }

    pub(super) async fn objects(
        &self,
        call: ObjectsCall,
        stop: &CancelSignal,
    ) -> Result<Value, ToolFailure> {
        let profile = self
            .refresh()
            .await?
            .profile(&call.connection)
            .ok_or_else(|| ToolFailure(NOT_SHARED.into()))?;
        let parent = call
            .parent
            .map(|signed| self.object_id(&profile, &signed))
            .transpose()?;
        let deadline = Instant::now() + ANSWER_LIMIT;
        let mut policy = self.policy.clone();
        let withdrawn = policy.wait_for(|policy| policy.grant(&profile).is_none());
        let page = tokio::select! { biased;
            _ = withdrawn => return Err(ToolFailure(NOT_SHARED.into())),
            () = stop.wait() => return Err(ToolFailure("The call was cancelled.".into())),
            () = tokio::time::sleep_until(deadline) => {
                return Err(ToolFailure("ChoscorDB is busy with other calls. Try again.".into()));
            }
            page = async {
                let permit = self.sessions.acquire().await;
                let page = self.load(&profile, parent, call.cursor.unwrap_or(0)).await;
                drop(permit);
                page
            } => page?,
        };
        Ok(json!({
            "objects": page.objects.iter().map(|object| self.object(&profile, object)).collect::<Vec<_>>(),
            "next_cursor": page.next_offset,
        }))
    }
}
