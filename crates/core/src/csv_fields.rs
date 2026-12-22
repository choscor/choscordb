use std::io::{BufRead, Read};

const QUOTED: u8 = 0xFF;
const EMPTY_LINE: u8 = 0xFE;

enum State {
    RecordStart,
    AfterCarriageReturn,
    FieldStart,
    Unquoted,
    Quoted,
    QuoteInQuoted,
}

pub(crate) struct MarkedCsv<R> {
    source: R,
    delimiter: u8,
    quote: u8,
    state: State,
    pending: Option<u8>,
}

pub(crate) enum CsvRecord<'a> {
    EmptyLine,
    Fields(Vec<CsvField<'a>>),
}

pub(crate) struct CsvField<'a> {
    pub(crate) text: &'a str,
    pub(crate) quoted: bool,
}

impl<R: BufRead> MarkedCsv<R> {
    pub(crate) fn new(source: R, delimiter: u8, quote: u8) -> Self {
        Self {
            source,
            delimiter,
            quote,
            state: State::RecordStart,
            pending: None,
        }
    }

    fn mark(&mut self, byte: u8) -> Option<u8> {
        let line_end = matches!(byte, b'\r' | b'\n');
        let start = matches!(
            self.state,
            State::RecordStart | State::AfterCarriageReturn | State::FieldStart
        );
        let empty_line = line_end
            && match self.state {
                State::RecordStart => true,
                State::AfterCarriageReturn => byte == b'\r',
                _ => false,
            };
        let quoted = matches!(self.state, State::Quoted);
        let opens = byte == self.quote && start;
        self.state = if quoted {
            if byte == self.quote {
                State::QuoteInQuoted
            } else {
                State::Quoted
            }
        } else if opens || (byte == self.quote && matches!(self.state, State::QuoteInQuoted)) {
            State::Quoted
        } else if byte == b'\r' {
            State::AfterCarriageReturn
        } else if byte == b'\n' {
            State::RecordStart
        } else if byte == self.delimiter {
            State::FieldStart
        } else {
            State::Unquoted
        };
        if opens {
            Some(QUOTED)
        } else {
            empty_line.then_some(EMPTY_LINE)
        }
    }
}

impl<R: BufRead> Read for MarkedCsv<R> {
    fn read(&mut self, out: &mut [u8]) -> std::io::Result<usize> {
        let mut written = 0;
        for slot in out {
            if let Some(byte) = self.pending.take() {
                *slot = byte;
            } else {
                let Some(&byte) = self.source.fill_buf()?.first() else {
                    break;
                };
                self.source.consume(1);
                (*slot, self.pending) = match self.mark(byte) {
                    Some(QUOTED) => (byte, Some(QUOTED)),
                    Some(marker) => (marker, Some(byte)),
                    None => (byte, None),
                };
            }
            written += 1;
        }
        Ok(written)
    }
}

pub(crate) fn csv_record(record: &csv::ByteRecord) -> Result<CsvRecord<'_>, std::str::Utf8Error> {
    if record.iter().eq([&[EMPTY_LINE]]) {
        return Ok(CsvRecord::EmptyLine);
    }
    record
        .iter()
        .map(|field| {
            let (bytes, quoted) = match field.split_first() {
                Some((&QUOTED, rest)) => (rest, true),
                _ => (field, false),
            };
            std::str::from_utf8(bytes).map(|text| CsvField { text, quoted })
        })
        .collect::<Result<_, _>>()
        .map(CsvRecord::Fields)
}
