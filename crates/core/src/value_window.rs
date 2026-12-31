use choscordb_driver_api::MAX_VALUE_CHUNK_BYTES;
use choscordb_result_store::{text_boundary_after, text_char_start};

const LONGEST_TEXT_SEQUENCE: u64 = 4;
const CHUNK_BYTES: u64 = MAX_VALUE_CHUNK_BYTES as u64;
pub const INVALID_VALUE_CHUNK: &str = "Invalid value chunk.";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ValueRequest {
    pub offset: u64,
    pub max_bytes: u32,
}

#[derive(Clone, Copy, Debug)]
pub struct ValueChunk<'a> {
    pub offset: u64,
    pub total: u64,
    pub bytes: &'a [u8],
    pub text: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ValueChunkStep {
    Load(ValueRequest),
    Show,
}

#[derive(Clone, Debug, Default)]
pub struct ValueWindow {
    offset: u64,
    next: u64,
    total: u64,
    step: u64,
    align: Option<u64>,
    loading: bool,
    shown: bool,
}

impl ValueWindow {
    pub fn new(total: u64) -> Self {
        Self {
            total,
            step: CHUNK_BYTES,
            ..Self::default()
        }
    }
    pub fn offset(&self) -> u64 {
        self.offset
    }
    pub fn total(&self) -> u64 {
        self.total
    }
    pub fn loading(&self) -> bool {
        self.loading
    }
    pub fn has_previous(&self) -> bool {
        !self.loading && self.offset > 0
    }
    pub fn has_next(&self) -> bool {
        !self.loading && self.shown && self.next > self.offset && self.next < self.total
    }
    pub fn range(&self) -> String {
        format!("Bytes {}–{} of {}", self.offset, self.next, self.total)
    }

    fn load(&mut self, offset: u64, max_bytes: u64) -> ValueRequest {
        self.offset = offset;
        self.shown = false;
        self.loading = true;
        ValueRequest {
            offset,
            max_bytes: u32::try_from(max_bytes.min(CHUNK_BYTES)).unwrap_or(u32::MAX),
        }
    }
    pub fn current(&mut self) -> Option<ValueRequest> {
        (!self.loading).then(|| self.load(self.offset, CHUNK_BYTES))
    }
    pub fn following(&mut self) -> Option<ValueRequest> {
        self.has_next().then(|| self.load(self.next, CHUNK_BYTES))
    }
    pub fn preceding(&mut self) -> Option<ValueRequest> {
        if !self.has_previous() {
            return None;
        }
        let target = self.offset.saturating_sub(self.step);
        if target == 0 {
            return Some(self.load(0, CHUNK_BYTES));
        }
        self.align = Some(target);
        let reach = LONGEST_TEXT_SEQUENCE - 1;
        Some(self.load(target.saturating_sub(reach), 2 * reach + 1))
    }
    pub fn preceding_within(&mut self, value: &[u8], text: bool) -> Option<ValueRequest> {
        if !self.has_previous() {
            return None;
        }
        let target = self.offset.saturating_sub(self.step);
        let start = match usize::try_from(target) {
            Ok(target) if text => text_char_start(value, target) as u64,
            _ => target,
        };
        Some(self.load(start, CHUNK_BYTES))
    }
    pub fn failed(&mut self) {
        self.loading = false;
        self.align = None;
    }
    pub fn received(&mut self, chunk: ValueChunk<'_>) -> Result<ValueChunkStep, &'static str> {
        let length = chunk.bytes.len() as u64;
        let end = chunk.offset.checked_add(length);
        if !self.loading
            || chunk.offset != self.offset
            || length > CHUNK_BYTES
            || end.is_none_or(|end| end > chunk.total)
        {
            self.failed();
            return Err(INVALID_VALUE_CHUNK);
        }
        self.loading = false;
        if let Some(target) = self.align.take() {
            let target = if chunk.text {
                text_boundary_after(chunk.bytes, chunk.offset, target)
            } else {
                target
            };
            return Ok(ValueChunkStep::Load(self.load(target, CHUNK_BYTES)));
        }
        self.total = chunk.total;
        if length > 0 && self.offset + length < chunk.total {
            self.step = length;
        }
        Ok(ValueChunkStep::Show)
    }
    pub fn show(&mut self, next: u64) {
        self.next = next;
        self.shown = true;
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ValueCollection {
    offset: u64,
}

impl ValueCollection {
    pub fn offset(&self) -> u64 {
        self.offset
    }
    pub fn received(&mut self, offset: u64, length: u64, total: u64) -> Result<bool, &'static str> {
        let end = offset
            .checked_add(length)
            .filter(|&end| offset == self.offset && end <= total)
            .ok_or(INVALID_VALUE_CHUNK)?;
        if length == 0 && end < total {
            return Err(INVALID_VALUE_CHUNK);
        }
        self.offset = end;
        Ok(end == total)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(value: &[u8], request: ValueRequest) -> ValueChunk<'_> {
        let start = request.offset as usize;
        let end = value.len().min(start + request.max_bytes as usize);
        ValueChunk {
            offset: request.offset,
            total: value.len() as u64,
            bytes: &value[start..end],
            text: true,
        }
    }

    fn settle(window: &mut ValueWindow, value: &[u8], mut request: ValueRequest) {
        loop {
            let chunk = read(value, request);
            match window.received(chunk).unwrap() {
                ValueChunkStep::Load(next) => request = next,
                ValueChunkStep::Show => {
                    let valid = match std::str::from_utf8(chunk.bytes) {
                        Ok(text) => text.len(),
                        Err(error) => error.valid_up_to(),
                    };
                    window.show(chunk.offset + valid as u64);
                    return;
                }
            }
        }
    }

    #[test]
    fn paging_a_long_text_forward_and_back_always_starts_at_a_character() {
        let text = "aé漢😀".repeat(30_000);
        let value = text.as_bytes();
        let mut window = ValueWindow::new(value.len() as u64);
        let request = window.current().unwrap();
        settle(&mut window, value, request);
        while let Some(request) = window.following() {
            settle(&mut window, value, request);
            assert!(text.is_char_boundary(window.offset() as usize));
        }
        assert_eq!(window.next, value.len() as u64);
        let mut steps = 0;
        while let Some(request) = window.preceding() {
            settle(&mut window, value, request);
            assert!(text.is_char_boundary(window.offset() as usize));
            steps += 1;
            assert!(steps < 20);
        }
        assert_eq!(window.offset(), 0);
    }

    #[test]
    fn an_inline_text_pages_back_to_the_start_of_a_character() {
        let text = "漢".repeat(50_000);
        let mut window = ValueWindow::new(text.len() as u64);
        let request = window.current().unwrap();
        settle(&mut window, text.as_bytes(), request);
        let request = window.following().unwrap();
        settle(&mut window, text.as_bytes(), request);
        let request = window.preceding_within(text.as_bytes(), true).unwrap();
        assert!(text.is_char_boundary(request.offset as usize));
    }

    #[test]
    fn a_chunk_that_was_not_requested_or_passes_the_end_is_refused() {
        let chunk = |offset, total, bytes| ValueChunk {
            offset,
            total,
            bytes,
            text: true,
        };
        let mut idle = ValueWindow::new(4);
        assert_eq!(idle.received(chunk(0, 4, b"ab")), Err(INVALID_VALUE_CHUNK));
        for (offset, total) in [(1, 4), (0, 1), (u64::MAX, u64::MAX)] {
            let mut window = ValueWindow::new(4);
            window.current().unwrap();
            assert_eq!(
                window.received(chunk(offset, total, b"ab")),
                Err(INVALID_VALUE_CHUNK)
            );
            assert!(!window.loading());
            assert!(window.current().is_some());
        }
    }

    #[test]
    fn a_collected_value_ends_only_when_every_byte_arrived() {
        let mut collection = ValueCollection::default();
        assert_eq!(collection.received(0, 3, 5), Ok(false));
        assert_eq!(collection.received(0, 2, 5), Err(INVALID_VALUE_CHUNK));
        assert_eq!(collection.received(3, 0, 5), Err(INVALID_VALUE_CHUNK));
        assert_eq!(collection.received(3, 2, 5), Ok(true));
        assert_eq!(ValueCollection::default().received(0, 0, 0), Ok(true));
    }
}
