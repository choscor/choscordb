use crate::{DriverError, ErrorKind, Result, TransactionCharacteristics, TransactionIsolation};
#[derive(Debug, PartialEq, Eq)]
pub enum Control {
    Sql,
    Begin(TransactionCharacteristics),
    Commit(bool),
    Rollback(bool),
}
fn unsupported() -> DriverError {
    DriverError::new(ErrorKind::InvalidInput, "Unsupported transaction control")
}
fn comment_length(comment: &[u8]) -> Result<usize> {
    let mut length = 0;
    let mut depth = 0;
    loop {
        match comment.get(length..) {
            Some([b'/', b'*', ..]) => {
                depth += 1;
                length += 2;
            }
            Some([b'*', b'/', ..]) => {
                depth -= 1;
                length += 2;
            }
            Some([_, ..]) => length += 1,
            _ => return Err(unsupported()),
        }
        if depth == 0 {
            return Ok(length);
        }
    }
}
fn tokens(sql: &str) -> Result<Vec<String>> {
    let mut rest = sql.as_bytes();
    let mut words: Vec<String> = Vec::new();
    while let Some(first) = rest.first() {
        let skipped = match rest {
            [space, ..] if space.is_ascii_whitespace() => 1,
            [b'-', b'-', ..] => rest.iter().take_while(|byte| **byte != b'\n').count(),
            [b'/', b'*', ..] => comment_length(rest)?,
            _ => 0,
        };
        if skipped > 0 {
            rest = rest.get(skipped..).unwrap_or_default();
            continue;
        }
        let length = if first.is_ascii_alphabetic() {
            rest.iter()
                .take_while(|byte| byte.is_ascii_alphanumeric() || **byte == b'_')
                .count()
        } else {
            1
        };
        let (word, tail) = rest.split_at_checked(length).unwrap_or((rest, &[]));
        rest = tail;
        words.push(String::from_utf8_lossy(word).to_ascii_uppercase());
        if let [only] = words.as_slice()
            && !matches!(
                only.as_str(),
                "BEGIN" | "START" | "COMMIT" | "END" | "ROLLBACK" | "ABORT" | "PREPARE"
            )
        {
            return Ok(words);
        }
        if let [first, second] = words.as_slice()
            && first == "PREPARE"
            && second != "TRANSACTION"
        {
            return Ok(words);
        }
        if words.first().is_some_and(|word| word == "ROLLBACK")
            && (words.get(1).is_some_and(|word| word == "TO")
                || words.get(2).is_some_and(|word| word == "TO"))
        {
            return Ok(words);
        }
    }
    if words.last().is_some_and(|word| word == ";") {
        words.pop();
    }
    Ok(words)
}
fn without_block_word<'a, 'b>(words: &'a [&'b str]) -> &'a [&'b str] {
    match words {
        ["WORK" | "TRANSACTION", rest @ ..] => rest,
        rest => rest,
    }
}
pub fn classify(sql: &str) -> Result<Control> {
    let words = tokens(sql)?;
    let text: Vec<&str> = words.iter().map(String::as_str).collect();
    let Some((&first, tail)) = text.split_first() else {
        return Ok(Control::Sql);
    };
    match first {
        "BEGIN" | "START" => {
            let rest = if first == "START" {
                tail.strip_prefix(&["TRANSACTION"])
                    .ok_or_else(unsupported)?
            } else {
                without_block_word(tail)
            };
            Ok(Control::Begin(characteristics(rest)?))
        }
        "ROLLBACK"
            if text.get(1) == Some(&"TO")
                || (matches!(text.get(1), Some(&"WORK" | &"TRANSACTION"))
                    && text.get(2) == Some(&"TO")) =>
        {
            Ok(Control::Sql)
        }
        "COMMIT" | "END" | "ROLLBACK" | "ABORT" => {
            let rest = without_block_word(tail);
            if !rest.is_empty() && rest != ["AND", "NO", "CHAIN"] && rest != ["AND", "CHAIN"] {
                return Err(unsupported());
            }
            Ok(if matches!(first, "COMMIT" | "END") {
                Control::Commit(rest == ["AND", "CHAIN"])
            } else {
                Control::Rollback(rest == ["AND", "CHAIN"])
            })
        }
        "PREPARE" if text.get(1) == Some(&"TRANSACTION") => Err(unsupported()),
        _ => Ok(Control::Sql),
    }
}
fn characteristics(mut words: &[&str]) -> Result<TransactionCharacteristics> {
    let mut value = TransactionCharacteristics::default();
    while !words.is_empty() {
        let rest = match words {
            ["ISOLATION", "LEVEL", "READ", "UNCOMMITTED", rest @ ..] => {
                value.isolation = Some(TransactionIsolation::ReadUncommitted);
                rest
            }
            ["ISOLATION", "LEVEL", "READ", "COMMITTED", rest @ ..] => {
                value.isolation = Some(TransactionIsolation::ReadCommitted);
                rest
            }
            ["ISOLATION", "LEVEL", "REPEATABLE", "READ", rest @ ..] => {
                value.isolation = Some(TransactionIsolation::RepeatableRead);
                rest
            }
            ["ISOLATION", "LEVEL", "SERIALIZABLE", rest @ ..] => {
                value.isolation = Some(TransactionIsolation::Serializable);
                rest
            }
            ["READ", "ONLY", rest @ ..] => {
                value.read_only = Some(true);
                rest
            }
            ["READ", "WRITE", rest @ ..] => {
                value.read_only = Some(false);
                rest
            }
            ["DEFERRABLE", rest @ ..] => {
                value.deferrable = Some(true);
                rest
            }
            ["NOT", "DEFERRABLE", rest @ ..] => {
                value.deferrable = Some(false);
                rest
            }
            _ => return Err(unsupported()),
        };
        words = match rest {
            [","] => return Err(unsupported()),
            [",", rest @ ..] => rest,
            rest => rest,
        };
    }
    Ok(value)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn complete_controls_ignore_comments_but_do_not_swallow_richer_forms() {
        for sql in [
            "BEGIN",
            "/* nested /* x */ x */ BEGIN WORK; --end",
            "START TRANSACTION",
        ] {
            assert_eq!(classify(sql).unwrap(), Control::Begin(Default::default()));
        }
        for sql in [
            "COMMIT",
            "END WORK AND NO CHAIN;",
            "COMMIT /*x*/ TRANSACTION",
        ] {
            assert_eq!(classify(sql).unwrap(), Control::Commit(false));
        }
        for sql in ["ROLLBACK", "ABORT TRANSACTION AND NO CHAIN"] {
            assert_eq!(classify(sql).unwrap(), Control::Rollback(false));
        }
        for sql in [
            "ROLLBACK TO SAVEPOINT safe",
            "ROLLBACK WORK TO safe",
            "SELECT 'COMMIT'",
            "SAVEPOINT safe",
        ] {
            assert_eq!(classify(sql).unwrap(), Control::Sql);
        }
        for sql in [
            "COMMIT PREPARED 'x'",
            "ROLLBACK PREPARED 'x'",
            "PREPARE TRANSACTION 'x'",
            "BEGIN; SELECT 1",
            "END /*unfinished",
        ] {
            assert!(classify(sql).is_err(), "{sql}");
        }
    }
}
