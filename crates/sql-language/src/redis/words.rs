use std::ops::Range;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RedisSyntaxError {
    pub offset: usize,
    pub message: &'static str,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Word {
    pub(crate) range: Range<usize>,
    pub(crate) bytes: Vec<u8>,
    pub(crate) quoted: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Line {
    pub(crate) words: Vec<Word>,
    pub(crate) comment: Option<Range<usize>>,
}

const UNCLOSED: &str = "This text has no closing quote.";
const GLUED: &str = "Put a space after the closing quote.";

fn hexadecimal(text: &str) -> Option<u8> {
    let digits = text.get(..2)?;
    digits
        .bytes()
        .all(|byte| byte.is_ascii_hexdigit())
        .then(|| u8::from_str_radix(digits, 16).ok())
        .flatten()
}

fn escaped(rest: &str) -> Option<(u8, usize)> {
    if let Some(byte) = rest.strip_prefix('x').and_then(hexadecimal) {
        return Some((byte, 3));
    }
    let byte = match rest.bytes().next()? {
        b'n' => b'\n',
        b'r' => b'\r',
        b't' => b'\t',
        b'b' => 8,
        b'a' => 7,
        other if other.is_ascii() => other,
        _ => b'\\',
    };
    Some((byte, usize::from(byte != b'\\' || rest.starts_with('\\'))))
}

fn quoted(text: &str, start: usize, quote: char) -> Result<(Vec<u8>, usize), RedisSyntaxError> {
    let unclosed = RedisSyntaxError {
        offset: start,
        message: UNCLOSED,
    };
    let mut bytes = Vec::new();
    let mut at = start + 1;
    loop {
        let rest = text.get(at..).unwrap_or_default();
        let Some(character) = rest.chars().next() else {
            return Err(unclosed);
        };
        let length = character.len_utf8();
        at += length;
        let after = rest.get(length..).unwrap_or_default();
        if character == quote {
            return if after.is_empty() || after.starts_with(char::is_whitespace) {
                Ok((bytes, at))
            } else {
                Err(RedisSyntaxError {
                    offset: at,
                    message: GLUED,
                })
            };
        }
        if character == '\\' && quote == '"' {
            let (byte, used) = escaped(after).ok_or_else(|| unclosed.clone())?;
            bytes.push(byte);
            at += used;
        } else if character == '\\' && after.starts_with('\'') {
            bytes.push(b'\'');
            at += 1;
        } else {
            bytes.extend_from_slice(rest.get(..length).unwrap_or_default().as_bytes());
        }
    }
}

pub(crate) struct Script {
    pub(crate) lines: Vec<Line>,
    pub(crate) error: Option<RedisSyntaxError>,
}

pub(crate) fn read(text: &str) -> Script {
    let mut lines = vec![Line::default()];
    let mut at = 0;
    while let Some(character) = text.get(at..).and_then(|rest| rest.chars().next()) {
        let Some(line) = lines.last_mut() else { break };
        if character == '\n' {
            lines.push(Line::default());
            at += 1;
        } else if character.is_whitespace() {
            at += character.len_utf8();
        } else if character == '#' && line.words.is_empty() {
            let rest = text.get(at..).unwrap_or_default();
            let end = at + rest.find('\n').unwrap_or(rest.len());
            line.comment = Some(at..end);
            at = end;
        } else if matches!(character, '"' | '\'') {
            match quoted(text, at, character) {
                Ok((bytes, end)) => {
                    line.words.push(Word {
                        range: at..end,
                        bytes,
                        quoted: true,
                    });
                    at = end;
                }
                Err(error) => {
                    return Script {
                        lines,
                        error: Some(error),
                    };
                }
            }
        } else {
            let rest = text.get(at..).unwrap_or_default();
            let end = at + rest.find(char::is_whitespace).unwrap_or(rest.len());
            line.words.push(Word {
                range: at..end,
                bytes: text.get(at..end).unwrap_or_default().into(),
                quoted: false,
            });
            at = end;
        }
    }
    Script { lines, error: None }
}

pub fn parse_redis(text: &str) -> Result<Vec<Vec<u8>>, RedisSyntaxError> {
    let Script { lines, error } = read(text);
    if let Some(error) = error {
        return Err(error);
    }
    let mut commands = lines.into_iter().filter(|line| !line.words.is_empty());
    let Some(command) = commands.next() else {
        return Err(RedisSyntaxError {
            offset: 0,
            message: "Enter a command.",
        });
    };
    if let Some(word) = commands
        .next()
        .and_then(|line| line.words.into_iter().next())
    {
        return Err(RedisSyntaxError {
            offset: word.range.start,
            message: "Run one command at a time.",
        });
    }
    Ok(command.words.into_iter().map(|word| word.bytes).collect())
}

pub fn redis_word(bytes: &[u8]) -> String {
    let plain = |byte: &u8| byte.is_ascii_graphic() && !matches!(byte, b'"' | b'\'' | b'\\' | b'#');
    if let Some(text) = std::str::from_utf8(bytes)
        .ok()
        .filter(|text| !text.is_empty() && text.bytes().all(|byte| plain(&byte)))
    {
        return text.to_owned();
    }
    let mut text = String::from("\"");
    for chunk in bytes.utf8_chunks() {
        for character in chunk.valid().chars() {
            match character {
                '"' => text.push_str("\\\""),
                '\\' => text.push_str("\\\\"),
                '\n' => text.push_str("\\n"),
                '\r' => text.push_str("\\r"),
                '\t' => text.push_str("\\t"),
                control if control.is_ascii_control() => {
                    text.push_str(&format!("\\x{:02x}", u32::from(control)));
                }
                other => text.push(other),
            }
        }
        for byte in chunk.invalid() {
            text.push_str(&format!("\\x{byte:02x}"));
        }
    }
    text.push('"');
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_command_has_the_words_that_redis_cli_reads() {
        for (text, words) in [
            ("GET a", vec!["GET", "a"]),
            ("  SET 'it''s' ", vec![]),
            (
                "SET 'it\\'s' \"a \\\"b\\\"\\n\\x41\"",
                vec!["SET", "it's", "a \"b\"\nA"],
            ),
            ("# note\nGET \"\"\n", vec!["GET", ""]),
            ("GET a#b", vec!["GET", "a#b"]),
            ("SET k \"two\nlines\"", vec!["SET", "k", "two\nlines"]),
        ] {
            let read = parse_redis(text);
            if words.is_empty() {
                assert!(read.is_err(), "{text}");
                continue;
            }
            let expected: Vec<Vec<u8>> = words.into_iter().map(Into::into).collect();
            assert_eq!(read.unwrap(), expected, "{text}");
        }
        for text in ["", "# only a note", "GET \"a", "GET \"a\\", "GET a\nGET b"] {
            assert!(parse_redis(text).is_err(), "{text}");
        }
    }

    #[test]
    fn each_written_word_is_read_back_as_the_same_bytes() {
        let mut samples: Vec<Vec<u8>> = (0..=255u8).map(|byte| vec![b'a', byte, b'b']).collect();
        samples.extend([
            Vec::new(),
            "日本 \\x41 '\" # ;".into(),
            vec![0xff, 0xfe, 0],
            b"\\".to_vec(),
        ]);
        for sample in samples {
            let word = redis_word(&sample);
            assert_eq!(parse_redis(&word).unwrap(), [sample], "{word}");
        }
    }
}
