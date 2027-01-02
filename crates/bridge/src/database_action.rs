use crate::{BridgeEngine, ffi, submit, unpack};
use choscordb_core::{
    DatabaseActionError, DatabaseActionField, DatabaseActionKind, DatabaseActionRequest,
    database_action_outcome, database_action_warning, database_actions_unavailable,
    plan_database_action,
};

pub fn database_action_kinds(driver: &str) -> Vec<ffi::DatabaseActionKindDto> {
    DatabaseActionKind::ALL
        .into_iter()
        .map(|kind| {
            let fields = kind.fields(driver);
            ffi::DatabaseActionKindDto {
                code: kind.code().into(),
                label: kind.label().into(),
                existing: fields.existing,
                new_name: fields.new_name,
                encoding: fields.encoding,
                collation: fields.collation,
                confirmation: fields.confirmation,
            }
        })
        .collect()
}

fn request(dto: &ffi::DatabaseActionDto) -> Result<DatabaseActionRequest, DatabaseActionError> {
    let kind = DatabaseActionKind::for_request(&dto.kind)?;
    Ok(DatabaseActionRequest {
        driver: dto.driver.clone(),
        kind,
        current: dto.current.clone(),
        name: dto.name.clone(),
        new_name: dto.new_name.clone(),
        encoding: dto.encoding.clone(),
        collation: dto.collation.clone(),
        confirmation: dto.confirmation.clone(),
    })
}

fn planned(dto: &ffi::DatabaseActionDto) -> Result<String, DatabaseActionError> {
    plan_database_action(&request(dto)?)
}

fn plan(dto: &ffi::DatabaseActionDto) -> Result<ffi::DatabaseActionPlanDto, DatabaseActionError> {
    let request = request(dto)?;
    let sql = plan_database_action(&request)?;
    let outcome = database_action_outcome(&request);
    Ok(ffi::DatabaseActionPlanDto {
        sql,
        done_title: outcome.title.into(),
        done_message: outcome.message,
        ..Default::default()
    })
}

pub fn database_actions_unavailable_reason(driver: &str) -> String {
    database_actions_unavailable(driver).unwrap_or_default()
}

fn field(field: DatabaseActionField) -> ffi::DatabaseActionFieldDto {
    match field {
        DatabaseActionField::Action => ffi::DatabaseActionFieldDto::Action,
        DatabaseActionField::Name => ffi::DatabaseActionFieldDto::Name,
        DatabaseActionField::NewName => ffi::DatabaseActionFieldDto::NewName,
        DatabaseActionField::Encoding => ffi::DatabaseActionFieldDto::Encoding,
        DatabaseActionField::Collation => ffi::DatabaseActionFieldDto::Collation,
        DatabaseActionField::Confirmation => ffi::DatabaseActionFieldDto::Confirmation,
    }
}

fn warning(dto: &ffi::DatabaseActionDto, connection: &str) -> String {
    DatabaseActionKind::from_code(&dto.kind)
        .and_then(|kind| database_action_warning(kind, &dto.name, connection))
        .unwrap_or_default()
}

pub fn database_action_plan(
    dto: &ffi::DatabaseActionDto,
    connection: &str,
) -> ffi::DatabaseActionPlanDto {
    let warning = warning(dto, connection);
    let plan = plan(dto).unwrap_or_else(|error| ffi::DatabaseActionPlanDto {
        error: error.message,
        field: field(error.field),
        missing: error.missing,
        ..Default::default()
    });
    ffi::DatabaseActionPlanDto { warning, ..plan }
}

pub fn apply_database_action(
    engine: &mut BridgeEngine,
    connection: u64,
    dto: &ffi::DatabaseActionDto,
    request_token: u64,
) -> ffi::Submit {
    let sql = planned(dto).map_err(|error| error.message);
    submit(engine, |e| {
        e.apply_ddl(unpack(connection), vec![sql?], request_token)
            .map(|()| connection)
            .map_err(|error| error.to_string())
    })
}
