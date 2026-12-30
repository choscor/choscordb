use crate::{
    object::{DatasetRef, StoreObject, quote},
    store::{DatasetGroup, Family, Field, Index, Server, Store},
};
use choscordb_driver_api::{
    CatalogWindow, MAX_CATALOG_OBJECTS, MetadataPage, MetadataProperty, ObjectId, ObjectKind,
    PRIMARY_KEY_POSITION, Result, SchemaObject, catalog_limit, catalog_page,
};

fn id<S: Server>(object: &StoreObject) -> ObjectId {
    object.id(S::ENGINE.traits().id)
}

fn namespaces<S: Server>(names: Vec<String>) -> Vec<SchemaObject> {
    names
        .into_iter()
        .map(|name| {
            let quoted = quote(&name);
            SchemaObject::node(
                id::<S>(&StoreObject::Namespace(name.clone())),
                None,
                name,
                quoted,
                ObjectKind::Schema,
                true,
            )
        })
        .collect()
}

fn groups<S: Server>(parent: &ObjectId, namespace: &str) -> Vec<SchemaObject> {
    S::Family::GROUPS
        .iter()
        .map(|group| {
            SchemaObject::node(
                id::<S>(&StoreObject::Group(namespace.into(), *group)),
                Some(parent),
                group.label,
                "",
                ObjectKind::Group,
                true,
            )
        })
        .collect()
}

async fn datasets<S: Server>(
    store: &mut S::Store,
    parent: &ObjectId,
    namespace: &str,
    group: DatasetGroup,
    window: CatalogWindow,
) -> Result<(Vec<SchemaObject>, Option<u64>)> {
    let (datasets, next) = S::Family::datasets(store, namespace, &group, window).await?;
    let objects = datasets
        .into_iter()
        .map(|dataset| {
            let target = DatasetRef::new(namespace, &dataset.name);
            SchemaObject::node(
                id::<S>(&StoreObject::Dataset(target.clone(), group)),
                Some(parent),
                dataset.name,
                target.qualified(),
                group.kind(),
                true,
            )
            .with_properties(dataset.properties)
        })
        .collect();
    Ok((objects, next))
}

fn field<S: Server>(
    parent: &ObjectId,
    dataset: &DatasetRef,
    field: Field,
    keys: &mut u32,
) -> SchemaObject {
    let name = field.column.name.clone();
    let position = if field.key {
        *keys += 1;
        *keys
    } else {
        0
    };
    let mut properties = vec![MetadataProperty::available(PRIMARY_KEY_POSITION, position)];
    properties.extend(field.properties);
    SchemaObject::node(
        id::<S>(&StoreObject::Field(dataset.clone(), name.clone())),
        Some(parent),
        &name,
        format!("{}.{}", dataset.qualified(), quote(&name)),
        ObjectKind::Column,
        false,
    )
    .with_column(field.column)
    .with_properties(properties)
}

fn index<S: Server>(parent: &ObjectId, dataset: &DatasetRef, index: Index) -> SchemaObject {
    let quoted = quote(&index.name);
    SchemaObject::node(
        id::<S>(&StoreObject::Index(dataset.clone(), index.name.clone())),
        Some(parent),
        index.name,
        quoted,
        ObjectKind::Index,
        false,
    )
    .with_properties(index.properties)
}

async fn children<S: Server>(
    store: &mut S::Store,
    parent: &ObjectId,
    dataset: &DatasetRef,
) -> Result<Vec<SchemaObject>> {
    let structure = S::Family::structure(store, dataset).await?;
    let mut keys = 0;
    let mut children: Vec<_> = structure
        .fields
        .into_iter()
        .map(|item| field::<S>(parent, dataset, item, &mut keys))
        .collect();
    children.extend(
        structure
            .indexes
            .into_iter()
            .map(|item| index::<S>(parent, dataset, item)),
    );
    if children.len() > MAX_CATALOG_OBJECTS {
        return Err(catalog_limit());
    }
    Ok(children)
}

pub(crate) async fn load_page<S: Server>(
    store: &mut S::Store,
    parent: Option<ObjectId>,
    window: CatalogWindow,
) -> Result<MetadataPage> {
    let Some(parent) = parent else {
        let names = store
            .databases()
            .await?
            .choices
            .into_iter()
            .map(|choice| choice.target)
            .collect();
        let (names, next) = window.slice(names);
        return catalog_page(namespaces::<S>(names), next);
    };
    let object = StoreObject::parse(&parent, S::ENGINE.traits().id, S::Family::GROUPS)?;
    let (objects, next) = match object {
        StoreObject::Namespace(name) => window.slice(groups::<S>(&parent, &name)),
        StoreObject::Group(name, group) => {
            datasets::<S>(store, &parent, &name, group, window).await?
        }
        StoreObject::Dataset(dataset, _) => {
            window.slice(children::<S>(store, &parent, &dataset).await?)
        }
        StoreObject::Field(..) | StoreObject::Index(..) => (Vec::new(), None),
    };
    catalog_page(objects, next)
}
