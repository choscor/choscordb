use crate::SqlDialect;
use crate::format::{Kind, Token};

const MYSQL_ADMINISTRATION: &[&str] = &[
    "asynchronous_connection_failover_*",
    "audit_api_*",
    "audit_log_*",
    "firewall_group_*",
    "flush_rewrite_cache",
    "group_replication_*",
    "innodb_*",
    "keyring_*",
    "load_rewrite_rules",
    "masking_dictionar*",
    "mysql_firewall_*",
    "read_firewall_*",
    "rotate_system_key",
    "service_get_*",
    "service_release_locks",
    "set_firewall_*",
    "sys_eval",
    "sys_exec",
    "sys_set",
    "version_tokens_*",
];

const SEQUENCES: &[&str] = &["nextval", "setval"];

pub(crate) fn listed(name: &str, routines: &[&str]) -> bool {
    let name = name.to_ascii_lowercase();
    routines
        .iter()
        .any(|routine| match routine.strip_suffix('*') {
            Some(prefix) => name.starts_with(prefix),
            None => name == *routine,
        })
}

pub(crate) fn quoted_name<'a>(token: &Token<'a>) -> Option<&'a str> {
    let text = token.text;
    let inner = match text.as_bytes() {
        [b'"', .., b'"'] | [b'`', .., b'`'] | [b'[', .., b']'] => text.get(1..text.len() - 1),
        _ => None,
    };
    inner.filter(|_| token.kind == Kind::Literal)
}

fn name<'a>(token: &Token<'a>) -> Option<&'a str> {
    match token.kind {
        Kind::Word => Some(token.text),
        _ => quoted_name(token),
    }
}

pub(crate) fn kind_after(tokens: &[&Token<'_>], index: usize) -> Option<Kind> {
    tokens.get(index + 1).map(|token| token.kind)
}

pub(crate) fn before<'a, 'b>(tokens: &[&'a Token<'b>], index: usize) -> Option<&'a Token<'b>> {
    index
        .checked_sub(1)
        .and_then(|previous| tokens.get(previous))
        .copied()
}

fn spells(tokens: &[&Token<'_>], words: &[&str]) -> bool {
    tokens.windows(words.len()).any(|found| {
        found
            .iter()
            .zip(words)
            .all(|(token, word)| token.kind == Kind::Word && token.text.eq_ignore_ascii_case(word))
    })
}

fn declares_code(tokens: &[&Token<'_>]) -> bool {
    spells(tokens, &["WITH", "FUNCTION"]) || spells(tokens, &["WITH", "PROCEDURE"])
}

pub(crate) fn has_side_effect(tokens: &[&Token<'_>], dialect: SqlDialect) -> bool {
    if spells(tokens, &["NEXT", "VALUE", "FOR"])
        || (dialect == SqlDialect::Oracle && declares_code(tokens))
    {
        return true;
    }
    tokens.iter().enumerate().any(|(index, token)| {
        let Some(name) = name(token) else {
            return false;
        };
        let called = kind_after(tokens, index) == Some(Kind::Open);
        let member = before(tokens, index).is_some_and(|token| token.kind == Kind::Dot);
        match dialect {
            SqlDialect::Oracle => member && name.eq_ignore_ascii_case("nextval"),
            SqlDialect::Mysql(_) => {
                called && (listed(name, SEQUENCES) || listed(name, MYSQL_ADMINISTRATION))
            }
            SqlDialect::ClickHouse => {
                (called && name.eq_ignore_ascii_case("generateSerialID"))
                    || name.eq_ignore_ascii_case("stream_like_engine_allow_direct_select")
            }
            _ => called && listed(name, SEQUENCES),
        }
    })
}
