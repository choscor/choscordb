use crate::library::VerifiedEngine;
use libloading::{Library, Symbol};
use std::ffi::{CStr, CString, c_char, c_void};
use std::ops::Range;
use std::ptr;
use std::sync::Arc;

type Handle = *mut c_void;
type State = u32;

#[derive(Clone, Copy)]
#[repr(C)]
struct RawResult {
    column_count: u64,
    row_count: u64,
    rows_changed: u64,
    columns: *mut c_void,
    error_message: *mut c_char,
    internal: *mut c_void,
}

impl RawResult {
    const EMPTY: Self = Self {
        column_count: 0,
        row_count: 0,
        rows_changed: 0,
        columns: ptr::null_mut(),
        error_message: ptr::null_mut(),
        internal: ptr::null_mut(),
    };
}

const INLINE_BYTES: usize = 12;

#[derive(Clone, Copy)]
#[repr(C)]
struct RawText {
    length: u32,
    prefix: [u8; 4],
    pointer: *const u8,
}

#[derive(Clone, Copy)]
#[repr(C)]
struct RawInterval {
    months: i32,
    days: i32,
    micros: i64,
}

const _: () = assert!(size_of::<RawText>() == 16 && size_of::<RawResult>() == 48);

macro_rules! api {
    ($($name:ident: fn($($argument:ty),*) $(-> $output:ty)?;)*) => {
        pub(crate) struct Api {
            $($name: unsafe extern "C" fn($($argument),*) $(-> $output)?,)*
            cache: Handle,
            _library: Library,
        }

        impl Api {
            fn bind(library: Library) -> Result<Self, String> {
                $(
                    // SAFETY: the signature matches the declaration of this function
                    // in the C header of the pinned DuckDB release.
                    let $name = unsafe {
                        let symbol: Symbol<'_, unsafe extern "C" fn($($argument),*) $(-> $output)?> =
                            library
                                .get(concat!("duckdb_", stringify!($name)).as_bytes())
                                .map_err(|error| error.to_string())?;
                        *symbol
                    };
                )*
                Ok(Self { $($name,)* cache: ptr::null_mut(), _library: library })
            }
        }
    };
}

api! {
    library_version: fn() -> *const c_char;
    create_instance_cache: fn() -> Handle;
    get_or_create_from_cache: fn(Handle, *const c_char, *mut Handle, Handle, *mut *mut c_char) -> State;
    close: fn(*mut Handle);
    connect: fn(Handle, *mut Handle) -> State;
    disconnect: fn(*mut Handle);
    interrupt: fn(Handle);
    create_config: fn(*mut Handle) -> State;
    set_config: fn(Handle, *const c_char, *const c_char) -> State;
    destroy_config: fn(*mut Handle);
    free: fn(*mut c_void);
    extract_statements: fn(Handle, *const c_char, *mut Handle) -> u64;
    extract_statements_error: fn(Handle) -> *const c_char;
    prepare_extracted_statement: fn(Handle, Handle, u64, *mut Handle) -> State;
    destroy_extracted: fn(*mut Handle);
    prepare_error: fn(Handle) -> *const c_char;
    destroy_prepare: fn(*mut Handle);
    nparams: fn(Handle) -> u64;
    bind_boolean: fn(Handle, u64, bool) -> State;
    bind_int64: fn(Handle, u64, i64) -> State;
    bind_varchar_length: fn(Handle, u64, *const c_char, u64) -> State;
    bind_blob: fn(Handle, u64, *const c_void, u64) -> State;
    bind_null: fn(Handle, u64) -> State;
    prepared_statement_type: fn(Handle) -> u32;
    prepared_statement_column_count: fn(Handle) -> u64;
    prepared_statement_column_name: fn(Handle, u64) -> *const c_char;
    prepared_statement_column_logical_type: fn(Handle, u64) -> Handle;
    execute_prepared: fn(Handle, *mut RawResult) -> State;
    execute_prepared_streaming: fn(Handle, *mut RawResult) -> State;
    destroy_result: fn(*mut RawResult);
    column_count: fn(*mut RawResult) -> u64;
    column_name: fn(*mut RawResult, u64) -> *const c_char;
    column_logical_type: fn(*mut RawResult, u64) -> Handle;
    rows_changed: fn(*mut RawResult) -> u64;
    result_error: fn(*mut RawResult) -> *const c_char;
    result_return_type: fn(RawResult) -> u32;
    fetch_chunk: fn(RawResult) -> Handle;
    destroy_data_chunk: fn(*mut Handle);
    data_chunk_get_size: fn(Handle) -> u64;
    data_chunk_get_column_count: fn(Handle) -> u64;
    data_chunk_get_vector: fn(Handle, u64) -> Handle;
    vector_get_data: fn(Handle) -> *mut c_void;
    vector_get_validity: fn(Handle) -> *mut u64;
    get_type_id: fn(Handle) -> u32;
    decimal_width: fn(Handle) -> u8;
    decimal_scale: fn(Handle) -> u8;
    logical_type_get_alias: fn(Handle) -> *mut c_char;
    destroy_logical_type: fn(*mut Handle);
    list_type_child_type: fn(Handle) -> Handle;
    array_type_child_type: fn(Handle) -> Handle;
    array_type_array_size: fn(Handle) -> u64;
    map_type_key_type: fn(Handle) -> Handle;
    map_type_value_type: fn(Handle) -> Handle;
    struct_type_child_count: fn(Handle) -> u64;
    struct_type_child_name: fn(Handle, u64) -> *mut c_char;
    struct_type_child_type: fn(Handle, u64) -> Handle;
    union_type_member_count: fn(Handle) -> u64;
    union_type_member_name: fn(Handle, u64) -> *mut c_char;
    union_type_member_type: fn(Handle, u64) -> Handle;
    enum_dictionary_size: fn(Handle) -> u32;
    enum_dictionary_value: fn(Handle, u64) -> *mut c_char;
    list_vector_get_child: fn(Handle) -> Handle;
    list_vector_get_size: fn(Handle) -> u64;
    struct_vector_get_child: fn(Handle, u64) -> Handle;
    array_vector_get_child: fn(Handle) -> Handle;
}

// SAFETY: the function pointers are immutable and the instance cache locks itself.
unsafe impl Send for Api {}
// SAFETY: the function pointers are immutable and the instance cache locks itself.
unsafe impl Sync for Api {}

fn copied(text: *const c_char) -> Option<String> {
    if text.is_null() {
        return None;
    }
    // SAFETY: DuckDB returns NUL-terminated text that stays valid for this call.
    let text = unsafe { CStr::from_ptr(text) };
    Some(text.to_string_lossy().into_owned())
}

fn c_text(text: &str) -> Result<CString, String> {
    CString::new(text).map_err(|_| "Invalid Input Error: The text contains a NUL character".into())
}

impl Api {
    pub(crate) fn load(engine: &VerifiedEngine) -> Result<Self, String> {
        // SAFETY: the content of a verified engine matches the pinned DuckDB release,
        // whose initializers have no precondition.
        let library = unsafe { Library::new(engine.path()) }.map_err(|error| error.to_string())?;
        let mut api = Self::bind(library)?;
        // SAFETY: the function takes no argument and returns an owned handle.
        api.cache = unsafe { (api.create_instance_cache)() };
        if api.cache.is_null() {
            return Err("The engine did not create its instance cache".into());
        }
        Ok(api)
    }

    pub(crate) fn version(&self) -> Option<String> {
        // SAFETY: the function takes no argument and returns static text.
        copied(unsafe { (self.library_version)() })
    }

    fn taken(&self, text: *mut c_char) -> Option<String> {
        let value = copied(text);
        // SAFETY: DuckDB allocated this text for the caller, and free accepts NULL.
        unsafe { (self.free)(text.cast()) };
        value
    }

    fn column_type(&self, mut logical: Handle) -> ColumnType {
        if logical.is_null() {
            return ColumnType::default();
        }
        // SAFETY: the logical type is a live handle that this function owns.
        let (id, alias) = unsafe {
            (
                (self.get_type_id)(logical),
                self.taken((self.logical_type_get_alias)(logical)),
            )
        };
        let native = self.native(id, logical);
        // SAFETY: the handle is owned, live and not used after this call.
        unsafe { (self.destroy_logical_type)(&raw mut logical) };
        ColumnType { native, alias }
    }

    fn native(&self, id: u32, logical: Handle) -> Native {
        // SAFETY: the logical type is live, each accessor matches its type id, and
        // DuckDB returns owned handles and texts.
        unsafe {
            match id {
                19 => Native::Decimal {
                    width: (self.decimal_width)(logical),
                    scale: (self.decimal_scale)(logical),
                },
                23 => Native::Enum(
                    (0..u64::from((self.enum_dictionary_size)(logical)))
                        .map(|index| {
                            self.taken((self.enum_dictionary_value)(logical, index))
                                .unwrap_or_default()
                        })
                        .collect(),
                ),
                24 => Native::List(self.boxed((self.list_type_child_type)(logical))),
                25 => Native::Struct(
                    (0..(self.struct_type_child_count)(logical))
                        .map(|index| {
                            self.field(
                                (self.struct_type_child_name)(logical, index),
                                (self.struct_type_child_type)(logical, index),
                            )
                        })
                        .collect(),
                ),
                26 => Native::Map(
                    self.boxed((self.map_type_key_type)(logical)),
                    self.boxed((self.map_type_value_type)(logical)),
                ),
                28 => Native::Union(
                    (0..(self.union_type_member_count)(logical))
                        .map(|index| {
                            self.field(
                                (self.union_type_member_name)(logical, index),
                                (self.union_type_member_type)(logical, index),
                            )
                        })
                        .collect(),
                ),
                33 => Native::Array(
                    self.boxed((self.array_type_child_type)(logical)),
                    (self.array_type_array_size)(logical),
                ),
                id => Native::plain(id),
            }
        }
    }

    fn boxed(&self, logical: Handle) -> Box<ColumnType> {
        Box::new(self.column_type(logical))
    }

    fn field(&self, name: *mut c_char, logical: Handle) -> ColumnShape {
        ColumnShape {
            name: self.taken(name).unwrap_or_default(),
            column_type: self.column_type(logical),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Native {
    Boolean,
    TinyInt,
    SmallInt,
    Integer,
    BigInt,
    UTinyInt,
    USmallInt,
    UInteger,
    UBigInt,
    HugeInt,
    UHugeInt,
    Float,
    Double,
    Decimal { width: u8, scale: u8 },
    Varchar,
    Blob,
    Bit,
    Date,
    Time,
    TimeNs,
    TimeTz,
    Timestamp,
    TimestampS,
    TimestampMs,
    TimestampNs,
    TimestampTz,
    TimestampTzNs,
    Bignum,
    Geometry,
    Interval,
    Uuid,
    Null,
    Enum(Arc<[String]>),
    List(Box<ColumnType>),
    Array(Box<ColumnType>, u64),
    Map(Box<ColumnType>, Box<ColumnType>),
    Struct(Vec<ColumnShape>),
    Union(Vec<ColumnShape>),
    Other(u32),
}

impl Native {
    fn plain(id: u32) -> Self {
        match id {
            1 => Self::Boolean,
            2 => Self::TinyInt,
            3 => Self::SmallInt,
            4 => Self::Integer,
            5 => Self::BigInt,
            6 => Self::UTinyInt,
            7 => Self::USmallInt,
            8 => Self::UInteger,
            9 => Self::UBigInt,
            10 => Self::Float,
            11 => Self::Double,
            12 => Self::Timestamp,
            13 => Self::Date,
            14 => Self::Time,
            15 => Self::Interval,
            16 => Self::HugeInt,
            17 => Self::Varchar,
            18 => Self::Blob,
            20 => Self::TimestampS,
            21 => Self::TimestampMs,
            22 => Self::TimestampNs,
            27 => Self::Uuid,
            29 => Self::Bit,
            30 => Self::TimeTz,
            31 => Self::TimestampTz,
            32 => Self::UHugeInt,
            35 => Self::Bignum,
            36 => Self::Null,
            39 => Self::TimeNs,
            40 => Self::Geometry,
            42 => Self::TimestampTzNs,
            id => Self::Other(id),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct ColumnType {
    pub(crate) native: Native,
    pub(crate) alias: Option<String>,
}

impl Default for ColumnType {
    fn default() -> Self {
        Self {
            native: Native::Other(0),
            alias: None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct ColumnShape {
    pub(crate) name: String,
    pub(crate) column_type: ColumnType,
}

pub(crate) struct Database {
    handle: Handle,
    api: &'static Api,
}

// SAFETY: DuckDB synchronizes access to a database instance.
unsafe impl Send for Database {}
// SAFETY: DuckDB synchronizes access to a database instance.
unsafe impl Sync for Database {}

struct Config {
    handle: Handle,
    api: &'static Api,
}

impl Drop for Config {
    fn drop(&mut self) {
        // SAFETY: the handle is owned, and destroy accepts NULL.
        unsafe { (self.api.destroy_config)(&raw mut self.handle) };
    }
}

impl Database {
    pub(crate) fn open(
        api: &'static Api,
        path: &str,
        settings: &[(&str, &str)],
    ) -> Result<Self, String> {
        let mut config = Config {
            handle: ptr::null_mut(),
            api,
        };
        // SAFETY: the pointer refers to a live handle slot.
        if unsafe { (api.create_config)(&raw mut config.handle) } != 0 {
            return Err("The engine did not create a configuration".into());
        }
        for (name, value) in settings {
            let (key, text) = (c_text(name)?, c_text(value)?);
            // SAFETY: the configuration is live and both texts are NUL-terminated.
            if unsafe { (api.set_config)(config.handle, key.as_ptr(), text.as_ptr()) } != 0 {
                return Err(format!("The engine refused the setting {name}"));
            }
        }
        let path = c_text(path)?;
        let (mut handle, mut error) = (ptr::null_mut(), ptr::null_mut());
        // SAFETY: the cache and configuration are live, the path is NUL-terminated,
        // and both output pointers refer to live slots.
        let state = unsafe {
            (api.get_or_create_from_cache)(
                api.cache,
                path.as_ptr(),
                &raw mut handle,
                config.handle,
                &raw mut error,
            )
        };
        let error = api.taken(error);
        if state != 0 || handle.is_null() {
            return Err(error.unwrap_or_else(|| "The engine did not open the database".into()));
        }
        Ok(Self { handle, api })
    }
}

impl Drop for Database {
    fn drop(&mut self) {
        // SAFETY: the handle is owned, and every link holds this value alive.
        unsafe { (self.api.close)(&raw mut self.handle) };
    }
}

pub(crate) struct Link {
    handle: Handle,
    database: Arc<Database>,
}

// SAFETY: DuckDB locks the client context for each call on a connection.
unsafe impl Send for Link {}
// SAFETY: DuckDB locks the client context for each call on a connection.
unsafe impl Sync for Link {}

struct Extracted {
    handle: Handle,
    api: &'static Api,
}

impl Drop for Extracted {
    fn drop(&mut self) {
        // SAFETY: the handle is owned, and destroy accepts NULL.
        unsafe { (self.api.destroy_extracted)(&raw mut self.handle) };
    }
}

pub(crate) struct Script {
    statements: Extracted,
    link: Arc<Link>,
    count: u64,
}

impl Link {
    pub(crate) fn open(database: &Arc<Database>) -> Result<Arc<Self>, String> {
        let mut handle = ptr::null_mut();
        // SAFETY: the database is live and the pointer refers to a live slot.
        if unsafe { (database.api.connect)(database.handle, &raw mut handle) } != 0 {
            return Err("The engine did not open a connection".into());
        }
        Ok(Arc::new(Self {
            handle,
            database: database.clone(),
        }))
    }

    pub(crate) fn database(&self) -> &Arc<Database> {
        &self.database
    }

    fn api(&self) -> &'static Api {
        self.database.api
    }

    pub(crate) fn interrupt(&self) {
        // SAFETY: the connection is live, and DuckDB allows an interrupt from any thread.
        unsafe { (self.api().interrupt)(self.handle) };
    }

    pub(crate) fn script(self: &Arc<Self>, sql: &str) -> Result<Script, String> {
        let api = self.api();
        let sql = c_text(sql)?;
        let mut statements = Extracted {
            handle: ptr::null_mut(),
            api,
        };
        // SAFETY: the connection is live, the text is NUL-terminated, and the output
        // pointer refers to a live slot.
        let count = unsafe {
            (api.extract_statements)(self.handle, sql.as_ptr(), &raw mut statements.handle)
        };
        if count == 0 {
            // SAFETY: the handle comes from extract_statements and is live.
            let error = copied(unsafe { (api.extract_statements_error)(statements.handle) })
                .filter(|error| !error.is_empty());
            if let Some(error) = error {
                return Err(error);
            }
        }
        Ok(Script {
            statements,
            link: self.clone(),
            count,
        })
    }
}

impl Drop for Link {
    fn drop(&mut self) {
        // SAFETY: the handle is owned, and every dependent object holds this value alive.
        unsafe { (self.api().disconnect)(&raw mut self.handle) };
    }
}

impl Script {
    pub(crate) fn len(&self) -> u64 {
        self.count
    }

    pub(crate) fn prepare(&self, index: u64) -> Result<Prepared, String> {
        let api = self.link.api();
        if index >= self.count {
            return Err("The statement does not exist".into());
        }
        let mut prepared = Prepared {
            handle: ptr::null_mut(),
            link: self.link.clone(),
        };
        // SAFETY: both handles are live, the index is in range, and the output pointer
        // refers to a live slot.
        let state = unsafe {
            (api.prepare_extracted_statement)(
                self.link.handle,
                self.statements.handle,
                index,
                &raw mut prepared.handle,
            )
        };
        if state != 0 {
            // SAFETY: prepare_error accepts NULL and a handle that failed to prepare.
            let error = copied(unsafe { (api.prepare_error)(prepared.handle) });
            return Err(error.unwrap_or_else(|| "The engine refused the statement".into()));
        }
        Ok(prepared)
    }
}

pub(crate) enum Parameter<'a> {
    Null,
    Boolean(bool),
    Integer(i64),
    Text(&'a str),
    Owned(String),
    Bytes(&'a [u8]),
}

pub(crate) struct Prepared {
    handle: Handle,
    link: Arc<Link>,
}

// SAFETY: one owner uses the statement, and its connection synchronizes itself.
unsafe impl Send for Prepared {}

impl Drop for Prepared {
    fn drop(&mut self) {
        // SAFETY: the handle is owned, and destroy accepts NULL.
        unsafe { (self.link.api().destroy_prepare)(&raw mut self.handle) };
    }
}

impl Prepared {
    pub(crate) fn statement_type(&self) -> u32 {
        // SAFETY: the statement is live.
        unsafe { (self.link.api().prepared_statement_type)(self.handle) }
    }

    pub(crate) fn parameters(&self) -> u64 {
        // SAFETY: the statement is live.
        unsafe { (self.link.api().nparams)(self.handle) }
    }

    pub(crate) fn columns(&self) -> Vec<ColumnShape> {
        let api = self.link.api();
        // SAFETY: the statement is live.
        let count = unsafe { (api.prepared_statement_column_count)(self.handle) };
        (0..count)
            .map(|index| {
                // SAFETY: the statement is live and the index is in range. DuckDB
                // allocates the name for the caller.
                let name = api.taken(unsafe {
                    (api.prepared_statement_column_name)(self.handle, index).cast_mut()
                });
                // SAFETY: the statement is live and the index is in range.
                let logical =
                    unsafe { (api.prepared_statement_column_logical_type)(self.handle, index) };
                ColumnShape {
                    name: name.unwrap_or_default(),
                    column_type: api.column_type(logical),
                }
            })
            .collect()
    }

    pub(crate) fn bind(&mut self, position: u64, value: &Parameter<'_>) -> Result<(), String> {
        let api = self.link.api();
        let handle = self.handle;
        let text = match value {
            Parameter::Text(text) => *text,
            Parameter::Owned(text) => text,
            _ => "",
        };
        // SAFETY: the statement is live, and DuckDB copies each value during the call.
        let state = unsafe {
            match value {
                Parameter::Null => (api.bind_null)(handle, position),
                Parameter::Boolean(value) => (api.bind_boolean)(handle, position, *value),
                Parameter::Integer(value) => (api.bind_int64)(handle, position, *value),
                Parameter::Text(_) | Parameter::Owned(_) => (api.bind_varchar_length)(
                    handle,
                    position,
                    text.as_ptr().cast(),
                    text.len() as u64,
                ),
                Parameter::Bytes(bytes) => {
                    (api.bind_blob)(handle, position, bytes.as_ptr().cast(), bytes.len() as u64)
                }
            }
        };
        if state == 0 {
            return Ok(());
        }
        // SAFETY: the statement is live.
        let error = copied(unsafe { (api.prepare_error)(handle) });
        Err(error.unwrap_or_else(|| format!("The engine refused parameter {position}")))
    }

    pub(crate) fn execute(self, streaming: bool) -> Result<Answer, String> {
        let api = self.link.api();
        let mut raw = RawResult::EMPTY;
        // SAFETY: the statement is live and the output pointer refers to a live slot.
        let state = unsafe {
            if streaming {
                (api.execute_prepared_streaming)(self.handle, &raw mut raw)
            } else {
                (api.execute_prepared)(self.handle, &raw mut raw)
            }
        };
        let mut answer = Answer {
            raw,
            columns: Arc::from([]),
            _statement: self,
        };
        if state != 0 {
            return Err(answer
                .error()
                .unwrap_or_else(|| "The engine did not run the statement".into()));
        }
        answer.columns = answer.read_columns().into();
        Ok(answer)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Outcome {
    ChangedRows(u64),
    Nothing,
    Rows,
}

pub(crate) struct Answer {
    raw: RawResult,
    columns: Arc<[ColumnShape]>,
    _statement: Prepared,
}

// SAFETY: one owner uses the result, and its connection synchronizes itself.
unsafe impl Send for Answer {}

impl Drop for Answer {
    fn drop(&mut self) {
        // SAFETY: the result is owned and not used after this call.
        unsafe { (self.api().destroy_result)(&raw mut self.raw) };
    }
}

impl Answer {
    fn api(&self) -> &'static Api {
        self._statement.link.api()
    }

    fn error(&mut self) -> Option<String> {
        // SAFETY: the result is live, and DuckDB keeps its error text alive with it.
        copied(unsafe { (self.api().result_error)(&raw mut self.raw) })
            .filter(|error| !error.is_empty())
    }

    fn read_columns(&mut self) -> Vec<ColumnShape> {
        let api = self.api();
        // SAFETY: the result is live.
        let count = unsafe { (api.column_count)(&raw mut self.raw) };
        (0..count)
            .map(|index| {
                // SAFETY: the result is live and the index is in range.
                let (name, logical) = unsafe {
                    (
                        (api.column_name)(&raw mut self.raw, index),
                        (api.column_logical_type)(&raw mut self.raw, index),
                    )
                };
                ColumnShape {
                    name: copied(name).unwrap_or_default(),
                    column_type: api.column_type(logical),
                }
            })
            .collect()
    }

    pub(crate) fn columns(&self) -> &Arc<[ColumnShape]> {
        &self.columns
    }

    pub(crate) fn outcome(&mut self) -> Outcome {
        let api = self.api();
        // SAFETY: the result is live, and the function only reads the copy.
        match unsafe { (api.result_return_type)(self.raw) } {
            // SAFETY: the result is live.
            1 => Outcome::ChangedRows(unsafe { (api.rows_changed)(&raw mut self.raw) }),
            3 => Outcome::Rows,
            _ => Outcome::Nothing,
        }
    }

    pub(crate) fn next_chunk(&mut self) -> Result<Option<Chunk>, String> {
        let api = self.api();
        // SAFETY: the result is live, and DuckDB returns an owned chunk or NULL.
        let handle = unsafe { (api.fetch_chunk)(self.raw) };
        if handle.is_null() {
            return match self.error() {
                Some(error) => Err(error),
                None => Ok(None),
            };
        }
        let mut chunk = Chunk {
            handle,
            rows: 0,
            vectors: Vec::new(),
            columns: self.columns.clone(),
            link: self._statement.link.clone(),
        };
        // SAFETY: the chunk is live.
        let (rows, width) = unsafe {
            (
                (api.data_chunk_get_size)(handle),
                (api.data_chunk_get_column_count)(handle),
            )
        };
        if width != self.columns.len() as u64 {
            return Err("The engine returned an unexpected number of columns".into());
        }
        chunk.rows = usize::try_from(rows).map_err(|error| error.to_string())?;
        chunk.vectors = (0..width)
            .zip(self.columns.iter())
            .map(|(index, shape)| {
                // SAFETY: the chunk is live, the index is in range, and the vector
                // memory stays valid until the chunk is destroyed.
                unsafe {
                    let vector = (api.data_chunk_get_vector)(handle, index);
                    api.vector(vector, &shape.column_type.native, chunk.rows)
                }
            })
            .collect();
        Ok(Some(chunk))
    }
}

enum Layout {
    Boolean,
    TinyInt,
    SmallInt,
    Integer,
    BigInt,
    UTinyInt,
    USmallInt,
    UInteger,
    UBigInt,
    HugeInt,
    UHugeInt,
    Float,
    Double,
    Bytes,
    Interval,
    Enum(Arc<[String]>),
    Entries,
    Array(usize),
    Struct,
    Union,
    Unreadable,
}

impl Layout {
    fn of(native: &Native) -> Self {
        match native {
            Native::Boolean => Self::Boolean,
            Native::TinyInt => Self::TinyInt,
            Native::SmallInt => Self::SmallInt,
            Native::Integer | Native::Date => Self::Integer,
            Native::BigInt
            | Native::Time
            | Native::TimeNs
            | Native::Timestamp
            | Native::TimestampS
            | Native::TimestampMs
            | Native::TimestampNs
            | Native::TimestampTz
            | Native::TimestampTzNs => Self::BigInt,
            Native::UTinyInt => Self::UTinyInt,
            Native::USmallInt => Self::USmallInt,
            Native::UInteger => Self::UInteger,
            Native::UBigInt | Native::TimeTz => Self::UBigInt,
            Native::HugeInt | Native::Uuid => Self::HugeInt,
            Native::UHugeInt => Self::UHugeInt,
            Native::Float => Self::Float,
            Native::Double => Self::Double,
            Native::Decimal { width, .. } => match width {
                0..=4 => Self::SmallInt,
                5..=9 => Self::Integer,
                10..=18 => Self::BigInt,
                _ => Self::HugeInt,
            },
            Native::Varchar | Native::Blob | Native::Bit | Native::Bignum | Native::Geometry => {
                Self::Bytes
            }
            Native::Interval => Self::Interval,
            Native::Enum(labels) => Self::Enum(labels.clone()),
            Native::List(_) | Native::Map(..) => Self::Entries,
            Native::Array(_, size) => Self::Array(*size as usize),
            Native::Struct(_) => Self::Struct,
            Native::Union(_) => Self::Union,
            Native::Null | Native::Other(_) => Self::Unreadable,
        }
    }
}

pub(crate) struct Vector {
    layout: Layout,
    data: *const c_void,
    validity: *const u64,
    rows: usize,
    children: Vec<Vector>,
}

impl Api {
    // SAFETY: the caller guarantees that `vector` is a live vector of type `native`
    // with at least `rows` elements.
    unsafe fn vector(&self, vector: Handle, native: &Native, rows: usize) -> Vector {
        // SAFETY: the caller guarantees a live vector, each child accessor matches the
        // type of its parent, and DuckDB keeps the children alive with the parent.
        unsafe {
            let field = |shape: (u64, &ColumnShape)| {
                let child = (self.struct_vector_get_child)(vector, shape.0);
                self.vector(child, &shape.1.column_type.native, rows)
            };
            let children = match native {
                Native::List(element) => {
                    let child = (self.list_vector_get_child)(vector);
                    let count = (self.list_vector_get_size)(vector) as usize;
                    vec![self.vector(child, &element.native, count)]
                }
                Native::Array(element, size) => {
                    let child = (self.array_vector_get_child)(vector);
                    let count = rows.saturating_mul(*size as usize);
                    vec![self.vector(child, &element.native, count)]
                }
                Native::Map(key, value) => {
                    let entries = (self.list_vector_get_child)(vector);
                    let count = (self.list_vector_get_size)(vector) as usize;
                    [(0, key), (1, value)]
                        .into_iter()
                        .map(|(index, part)| {
                            let child = (self.struct_vector_get_child)(entries, index);
                            self.vector(child, &part.native, count)
                        })
                        .collect()
                }
                Native::Struct(fields) => (0..).zip(fields).map(field).collect(),
                Native::Union(members) => {
                    let tag = (self.struct_vector_get_child)(vector, 0);
                    std::iter::once(self.vector(tag, &Native::UTinyInt, rows))
                        .chain((1..).zip(members).map(field))
                        .collect()
                }
                _ => Vec::new(),
            };
            Vector {
                layout: Layout::of(native),
                data: (self.vector_get_data)(vector).cast_const(),
                validity: (self.vector_get_validity)(vector).cast_const(),
                rows,
                children,
            }
        }
    }
}

pub(crate) struct Chunk {
    handle: Handle,
    rows: usize,
    vectors: Vec<Vector>,
    columns: Arc<[ColumnShape]>,
    link: Arc<Link>,
}

// SAFETY: the chunk owns its memory and has one owner.
unsafe impl Send for Chunk {}

impl Drop for Chunk {
    fn drop(&mut self) {
        // SAFETY: the handle is owned and not used after this call.
        unsafe { (self.link.api().destroy_data_chunk)(&raw mut self.handle) };
    }
}

pub(crate) enum Cell<'a> {
    Null,
    Boolean(bool),
    Integer(i128),
    Unsigned(u128),
    Float(f32),
    Double(f64),
    Bytes(&'a [u8]),
    Interval {
        months: i32,
        days: i32,
        micros: i64,
    },
    Items {
        elements: &'a Vector,
        range: Range<usize>,
    },
    Entries {
        keys: &'a Vector,
        values: &'a Vector,
        range: Range<usize>,
    },
    Fields(&'a [Vector]),
    Member {
        index: usize,
        value: &'a Vector,
    },
    Unreadable,
}

impl Chunk {
    pub(crate) fn rows(&self) -> usize {
        self.rows
    }

    pub(crate) fn columns(&self) -> impl Iterator<Item = (&Vector, &ColumnType)> {
        self.vectors
            .iter()
            .zip(self.columns.iter().map(|shape| &shape.column_type))
    }
}

impl RawInterval {
    fn cell<'a>(self) -> Cell<'a> {
        Cell::Interval {
            months: self.months,
            days: self.days,
            micros: self.micros,
        }
    }
}

impl Vector {
    pub(crate) fn cell(&self, row: usize) -> Cell<'_> {
        if row >= self.rows {
            return Cell::Unreadable;
        }
        // SAFETY: the validity mask is NULL or has one bit for each row.
        let valid = self.validity.is_null()
            || unsafe { self.validity.add(row / 64).read() } >> (row % 64) & 1 == 1;
        if !valid {
            return Cell::Null;
        }
        match &self.layout {
            Layout::Struct => return Cell::Fields(&self.children),
            Layout::Union => return self.member(row),
            Layout::Array(size) => {
                return self
                    .children
                    .first()
                    .map_or(Cell::Unreadable, |elements| Cell::Items {
                        elements,
                        range: row * size..(row + 1) * size,
                    });
            }
            _ => {}
        }
        if self.data.is_null() {
            return Cell::Unreadable;
        }
        // SAFETY: the row is in range, and the layout comes from the logical type of
        // this vector, whose element type the C header fixes.
        unsafe {
            match &self.layout {
                Layout::Boolean => Cell::Boolean(self.at::<u8>(row) != 0),
                Layout::TinyInt => Cell::Integer(self.at::<i8>(row).into()),
                Layout::SmallInt => Cell::Integer(self.at::<i16>(row).into()),
                Layout::Integer => Cell::Integer(self.at::<i32>(row).into()),
                Layout::BigInt => Cell::Integer(self.at::<i64>(row).into()),
                Layout::UTinyInt => Cell::Integer(self.at::<u8>(row).into()),
                Layout::USmallInt => Cell::Integer(self.at::<u16>(row).into()),
                Layout::UInteger => Cell::Integer(self.at::<u32>(row).into()),
                Layout::UBigInt => Cell::Integer(self.at::<u64>(row).into()),
                Layout::HugeInt => Cell::Integer(self.huge(row)),
                Layout::UHugeInt => Cell::Unsigned(self.huge(row).cast_unsigned()),
                Layout::Float => Cell::Float(self.at::<f32>(row)),
                Layout::Double => Cell::Double(self.at::<f64>(row)),
                Layout::Bytes => Cell::Bytes(self.bytes(row)),
                Layout::Interval => self.at::<RawInterval>(row).cell(),
                Layout::Enum(labels) => {
                    let position = match labels.len() {
                        0..=0xFF => self.at::<u8>(row).into(),
                        0x100..=0xFFFF => self.at::<u16>(row).into(),
                        _ => self.at::<u32>(row) as usize,
                    };
                    labels
                        .get(position)
                        .map_or(Cell::Unreadable, |label| Cell::Bytes(label.as_bytes()))
                }
                Layout::Entries => self.entries(self.at(row)),
                Layout::Array(_) | Layout::Struct | Layout::Union | Layout::Unreadable => {
                    Cell::Unreadable
                }
            }
        }
    }

    fn entries(&self, [start, length]: [u64; 2]) -> Cell<'_> {
        let range = start as usize..start.saturating_add(length) as usize;
        match self.children.as_slice() {
            [elements] => Cell::Items { elements, range },
            [keys, values] => Cell::Entries {
                keys,
                values,
                range,
            },
            _ => Cell::Unreadable,
        }
    }

    fn member(&self, row: usize) -> Cell<'_> {
        let Some((tag, members)) = self.children.split_first() else {
            return Cell::Unreadable;
        };
        let Cell::Integer(tag) = tag.cell(row) else {
            return Cell::Unreadable;
        };
        usize::try_from(tag)
            .ok()
            .and_then(|index| Some((index, members.get(index)?)))
            .map_or(Cell::Unreadable, |(index, value)| Cell::Member {
                index,
                value,
            })
    }

    // SAFETY: the caller guarantees that `row` is in range and that the vector stores `T`.
    unsafe fn at<T: Copy>(&self, row: usize) -> T {
        // SAFETY: the caller guarantees the range and the element type.
        unsafe { self.data.cast::<T>().add(row).read() }
    }

    // SAFETY: the caller guarantees that `row` is in range and that the vector stores
    // 128-bit integers.
    unsafe fn huge(&self, row: usize) -> i128 {
        // SAFETY: the C layout is the low 64 bits and then the high 64 bits.
        let [low, high] = unsafe { self.at::<[u64; 2]>(row) };
        (u128::from(high) << 64 | u128::from(low)).cast_signed()
    }

    // SAFETY: the caller guarantees that `row` is in range and that the vector stores
    // strings. The bytes live as long as the vector.
    unsafe fn bytes(&self, row: usize) -> &[u8] {
        // SAFETY: the pointer refers to a live string element. Short strings are inline
        // after the length, and long strings are in memory that the chunk owns.
        unsafe {
            let element = self.data.cast::<RawText>().add(row);
            let length = (&raw const (*element).length).read() as usize;
            let start = if length <= INLINE_BYTES {
                (&raw const (*element).prefix).cast::<u8>()
            } else {
                (&raw const (*element).pointer).read()
            };
            std::slice::from_raw_parts(start, length)
        }
    }
}
