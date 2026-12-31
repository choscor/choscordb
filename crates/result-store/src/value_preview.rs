#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PreviewRows {
    pub end: usize,
    pub boundaries: Vec<u32>,
}

pub const fn preview_row_bytes(binary: bool) -> usize {
    if binary { 16 } else { 256 }
}

pub fn preview_rows(
    bytes: &[u8],
    binary: bool,
    more_follows: bool,
    row_bytes: usize,
) -> PreviewRows {
    let mut end = bytes.len();
    if !binary && more_follows && end > 0 {
        let mut lead = end - 1;
        while lead > 0 && continuation(bytes[lead]) {
            lead -= 1;
        }
        if sequence_size(bytes[lead]) > end - lead {
            end = lead;
        }
    }
    if end == 0 {
        return PreviewRows::default();
    }
    let row_bytes = row_bytes.max(1);
    let mut boundaries = vec![0];
    let mut begin = 0;
    while begin < end {
        let mut next = (begin + row_bytes).min(end);
        if !binary && next < end {
            let mut lead = next;
            for _ in 0..3 {
                if lead <= begin || !continuation(bytes[lead]) {
                    break;
                }
                lead -= 1;
            }
            if lead > begin && lead < next && sequence_size(bytes[lead]) > next - lead {
                next = lead;
            }
        }
        boundaries.push(next as u32);
        begin = next;
    }
    PreviewRows { end, boundaries }
}

fn continuation(byte: u8) -> bool {
    byte & 0xc0 == 0x80
}

fn sequence_size(byte: u8) -> usize {
    match byte {
        0xc2..=0xdf => 2,
        0xe0..=0xef => 3,
        0xf0..=0xf4 => 4,
        _ => 1,
    }
}

pub fn text_boundary_after(window: &[u8], window_offset: u64, target: u64) -> u64 {
    let Some(relative) = target
        .checked_sub(window_offset)
        .and_then(|relative| usize::try_from(relative).ok())
    else {
        return target;
    };
    for i in 0..relative.min(window.len()) {
        let end = i + sequence_size(window[i]);
        if end > relative && end <= window.len() {
            return if std::str::from_utf8(&window[i..end]).is_ok() {
                window_offset + end as u64
            } else {
                target
            };
        }
    }
    target
}

pub fn text_char_start(text: &[u8], target: usize) -> usize {
    let mut start = target.min(text.len());
    while start > 0 && text.get(start).is_some_and(|&byte| continuation(byte)) {
        start -= 1;
    }
    start
}

pub fn preview_row_text(bytes: &[u8], binary: bool) -> String {
    let text = (!binary).then(|| std::str::from_utf8(bytes));
    match text {
        None => spaced_hex(bytes),
        Some(Err(_)) => format!("[Invalid UTF-8; hex] {}", spaced_hex(bytes)),
        Some(Ok(text)) => escaped(text),
    }
}

fn spaced_hex(bytes: &[u8]) -> String {
    let mut hex = String::with_capacity(bytes.len() * 3);
    for (index, byte) in bytes.iter().enumerate() {
        if index > 0 {
            hex.push(' ');
        }
        for digit in [byte >> 4, byte & 0x0f] {
            hex.extend(char::from_digit(digit.into(), 16));
        }
    }
    hex
}

fn escaped(text: &str) -> String {
    let mut shown = String::with_capacity(text.len());
    for character in text.chars() {
        match character {
            '\\' => shown.push_str("\\\\"),
            '\n' => shown.push_str("\\n"),
            '\r' => shown.push_str("\\r"),
            '\t' => shown.push_str("\\t"),
            '\0' => shown.push_str("\\0"),
            '\u{1}'..='\u{1f}' | '\u{7f}' | '\u{2028}' | '\u{2029}' => {
                shown.push_str(&format!("\\u{:04x}", u32::from(character)));
            }
            _ => shown.push(character),
        }
    }
    shown
}
