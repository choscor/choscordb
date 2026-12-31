use crate::ffi;
use choscordb_core::value_window::{
    ValueChunk, ValueChunkStep, ValueCollection, ValueRequest, ValueWindow,
};

#[derive(Default)]
pub struct RustValueWindow(ValueWindow);
#[derive(Default)]
pub struct RustValueCollection(ValueCollection);

fn request_dto(request: Option<ValueRequest>) -> ffi::ValueRequestDto {
    request.map_or_else(Default::default, |request| ffi::ValueRequestDto {
        valid: true,
        offset: request.offset,
        max_bytes: request.max_bytes,
    })
}

pub fn value_window_new(total: u64) -> Box<RustValueWindow> {
    Box::new(RustValueWindow(ValueWindow::new(total)))
}
pub fn value_window_view(window: &RustValueWindow) -> ffi::ValueWindowViewDto {
    let window = &window.0;
    ffi::ValueWindowViewDto {
        offset: window.offset(),
        total: window.total(),
        loading: window.loading(),
        has_previous: window.has_previous(),
        has_next: window.has_next(),
        range: window.range(),
    }
}
pub fn value_window_current(window: &mut RustValueWindow) -> ffi::ValueRequestDto {
    request_dto(window.0.current())
}
pub fn value_window_following(window: &mut RustValueWindow) -> ffi::ValueRequestDto {
    request_dto(window.0.following())
}
pub fn value_window_preceding(window: &mut RustValueWindow) -> ffi::ValueRequestDto {
    request_dto(window.0.preceding())
}
pub fn value_window_preceding_within(
    window: &mut RustValueWindow,
    value: &[u8],
    text: bool,
) -> ffi::ValueRequestDto {
    request_dto(window.0.preceding_within(value, text))
}
pub fn value_window_failed(window: &mut RustValueWindow) {
    window.0.failed();
}
pub fn value_window_received(
    window: &mut RustValueWindow,
    offset: u64,
    total: u64,
    bytes: &[u8],
    text: bool,
) -> ffi::ValueChunkStepDto {
    let chunk = ValueChunk {
        offset,
        total,
        bytes,
        text,
    };
    match window.0.received(chunk) {
        Ok(ValueChunkStep::Load(request)) => ffi::ValueChunkStepDto {
            next: request_dto(Some(request)),
            ..Default::default()
        },
        Ok(ValueChunkStep::Show) => ffi::ValueChunkStepDto::default(),
        Err(error) => ffi::ValueChunkStepDto {
            error: error.into(),
            ..Default::default()
        },
    }
}
pub fn value_window_show(window: &mut RustValueWindow, next: u64) {
    window.0.show(next);
}

pub fn value_collection_new() -> Box<RustValueCollection> {
    Box::default()
}
pub fn value_collection_received(
    collection: &mut RustValueCollection,
    offset: u64,
    length: u64,
    total: u64,
) -> ffi::ValueCollectionStepDto {
    let (complete, error) = match collection.0.received(offset, length, total) {
        Ok(complete) => (complete, String::new()),
        Err(error) => (false, error.into()),
    };
    ffi::ValueCollectionStepDto {
        complete,
        offset: collection.0.offset(),
        error,
    }
}
