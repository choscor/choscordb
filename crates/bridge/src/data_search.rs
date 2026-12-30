use crate::{BridgeEngine, code_label, ffi, pack, submit, unpack};
use choscordb_core::{
    DataSearchRequest, DataSearchUpdate, SEARCH_TIME_LIMITS, SearchMode,
    data_search_machine::SearchPhase, data_search_scopes as scopes,
};
use choscordb_driver_api::SearchScope;

pub fn data_search_modes() -> Vec<ffi::DataSearchModeDto> {
    SearchMode::ALL
        .into_iter()
        .map(|mode| ffi::DataSearchModeDto {
            code: mode.code().into(),
            label: mode.label().into(),
            uses_case: mode.uses_case(),
        })
        .collect()
}

pub fn data_search_time_limits() -> Vec<ffi::CodeLabelDto> {
    SEARCH_TIME_LIMITS
        .into_iter()
        .map(|(label, seconds)| code_label(&seconds.to_string(), label))
        .collect()
}

pub fn data_search_scopes(kinds: Vec<String>, names: Vec<String>) -> Vec<ffi::DataSearchScopeDto> {
    let path: Vec<_> = kinds.into_iter().zip(names).collect();
    scopes(&path)
        .into_iter()
        .map(|choice| ffi::DataSearchScopeDto {
            label: choice.label,
            schema: choice.scope.schema.unwrap_or_default(),
            table: choice.scope.table.unwrap_or_default(),
        })
        .collect()
}

fn request(dto: &ffi::DataSearchRequestDto) -> Result<DataSearchRequest, String> {
    let named = |name: &str| (!name.is_empty()).then(|| name.to_owned());
    let request = DataSearchRequest {
        text: dto.text.clone(),
        mode: SearchMode::from_code(&dto.mode).ok_or("Choose how to compare the text.")?,
        match_case: dto.match_case,
        scope: SearchScope {
            schema: named(&dto.scope.schema),
            table: named(&dto.scope.table),
        },
        include_views: dto.include_views,
        time_limit_seconds: dto
            .time_limit
            .parse()
            .map_err(|_| "Choose a time limit for each table.")?,
    };
    request.check().map_err(|error| error.message)?;
    Ok(request)
}

pub fn data_search_error(dto: &ffi::DataSearchRequestDto) -> String {
    request(dto).err().unwrap_or_default()
}

pub fn start_data_search(
    engine: &mut BridgeEngine,
    connection: u64,
    dto: &ffi::DataSearchRequestDto,
) -> ffi::Submit {
    let request = request(dto);
    submit(engine, |e| {
        e.start_data_search(unpack(connection), request?)
            .map(pack)
            .map_err(|error| error.to_string())
    })
}

pub(crate) fn update(update: DataSearchUpdate) -> ffi::DataSearchUpdateDto {
    let status = update.status;
    let (tone, title) = match status.phase {
        SearchPhase::Complete if status.searched_in_part == 0 => {
            (ffi::ToneDto::Success, "Search complete")
        }
        SearchPhase::Complete => (ffi::ToneDto::Neutral, "Search complete"),
        SearchPhase::Failed => (ffi::ToneDto::Error, "Search stopped"),
        SearchPhase::Cancelled => (ffi::ToneDto::Neutral, "Search cancelled"),
        _ => (ffi::ToneDto::Warning, "Search not complete"),
    };
    ffi::DataSearchUpdateDto {
        running: !status.phase.is_ended(),
        tone,
        title: title.into(),
        text: status.text,
        matches: update
            .matches
            .into_iter()
            .map(|found| ffi::DataSearchMatchDto {
                table: found.table,
                column: found.column,
                value: found.value,
                row: found.row,
                sql: found.sql,
            })
            .collect(),
        gaps: update
            .gaps
            .into_iter()
            .map(|gap| ffi::DataSearchGapDto {
                table: gap.table,
                reason: gap.reason,
            })
            .collect(),
    }
}
