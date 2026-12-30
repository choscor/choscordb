use super::lexer::{Lexed, MongoSyntaxError, Token, TokenKind, lex};
use std::ops::Range;

const MAX_DEPTH: usize = 100;
const LONG_MAGNITUDE: u64 = 1 << 63;

#[derive(Clone, Debug, PartialEq)]
pub enum MongoValue {
    Null,
    Bool(bool),
    Integer(i64),
    Double(f64),
    Text(String),
    Array(Vec<MongoValue>),
    Document(Vec<(String, MongoValue)>),
    Regex {
        pattern: String,
        options: String,
    },
    Constructor {
        name: String,
        arguments: Vec<MongoValue>,
    },
}

#[derive(Clone, Debug, PartialEq)]
pub struct MongoArgument {
    pub value: MongoValue,
    pub range: Range<usize>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct MongoCall {
    pub name: String,
    pub arguments: Vec<MongoArgument>,
    pub range: Range<usize>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct MongoCommand {
    pub database: Option<String>,
    pub collection: Option<String>,
    pub calls: Vec<MongoCall>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum MongoStatement {
    Use(String),
    Show(String),
    Command(MongoCommand),
}

type Parsed<T> = Result<T, MongoSyntaxError>;

struct Parser<'a> {
    text: &'a str,
    tokens: std::iter::Peekable<std::vec::IntoIter<Token>>,
    end: usize,
    depth: usize,
}

impl Parser<'_> {
    fn offset(&mut self) -> usize {
        self.tokens
            .peek()
            .map_or(self.text.len(), |token| token.range.start)
    }
    fn fail<T>(&mut self, message: impl Into<String>) -> Parsed<T> {
        Err(MongoSyntaxError::new(self.offset(), message))
    }
    fn next(&mut self) -> Option<Token> {
        let token = self.tokens.next()?;
        self.end = token.range.end;
        Some(token)
    }
    fn take(&mut self, character: char) -> bool {
        if self.tokens.peek().is_some_and(|token| token.is(character)) {
            self.next();
            return true;
        }
        false
    }
    fn require(&mut self, character: char) -> Parsed<()> {
        if self.take(character) {
            return Ok(());
        }
        self.fail(format!("Write {character} here."))
    }
    fn word(&mut self) -> Option<String> {
        self.tokens
            .peek()
            .filter(|token| token.kind == TokenKind::Word)?;
        let range = self.next()?.range;
        self.text.get(range).map(str::to_owned)
    }
    fn text_token(&mut self) -> Option<String> {
        match self.tokens.peek().map(|token| &token.kind) {
            Some(TokenKind::Text(_)) => {}
            _ => return None,
        }
        match self.next()?.kind {
            TokenKind::Text(text) => Some(text),
            _ => None,
        }
    }

    fn items<T>(
        &mut self,
        close: char,
        mut item: impl FnMut(&mut Self) -> Parsed<T>,
    ) -> Parsed<Vec<T>> {
        self.depth += 1;
        if self.depth > MAX_DEPTH {
            return self.fail("The statement has too many levels.");
        }
        let mut items = Vec::new();
        while !self.take(close) {
            items.push(item(self)?);
            if !self.take(',') {
                self.require(close)?;
                break;
            }
        }
        self.depth -= 1;
        Ok(items)
    }

    fn field(&mut self) -> Parsed<(String, MongoValue)> {
        let number = match self.tokens.peek() {
            Some(token) if token.kind == TokenKind::Number => {
                self.text.get(token.range.clone()).map(str::to_owned)
            }
            _ => None,
        };
        if number.is_some() {
            self.next();
        }
        let Some(name) = number.or_else(|| self.word()).or_else(|| self.text_token()) else {
            return self.fail("Write a field name here.");
        };
        self.require(':')?;
        Ok((name, self.value()?))
    }

    fn number(&mut self, negative: bool) -> Parsed<MongoValue> {
        let offset = self.offset();
        let text = match self.tokens.peek() {
            Some(token) if token.kind == TokenKind::Number => {
                self.text.get(token.range.clone()).unwrap_or_default()
            }
            _ => return self.fail("Write a number here."),
        }
        .replace('_', "");
        self.next();
        let hex = text.strip_prefix("0x").or_else(|| text.strip_prefix("0X"));
        let whole = match hex {
            Some(digits) => u64::from_str_radix(digits, 16).ok(),
            None => text.parse::<u64>().ok(),
        };
        match whole {
            Some(whole) if negative && whole == LONG_MAGNITUDE => {
                return Ok(MongoValue::Integer(i64::MIN));
            }
            Some(whole) if whole < LONG_MAGNITUDE => {
                let whole = i64::try_from(whole).unwrap_or(i64::MAX);
                return Ok(MongoValue::Integer(if negative { -whole } else { whole }));
            }
            _ => {}
        }
        match text.parse::<f64>() {
            Ok(value) if hex.is_none() => {
                Ok(MongoValue::Double(if negative { -value } else { value }))
            }
            _ => Err(MongoSyntaxError::new(offset, "The number is not correct.")),
        }
    }

    fn named_value(&mut self, offset: usize, word: String) -> Parsed<MongoValue> {
        Ok(match word.as_str() {
            "null" | "undefined" => MongoValue::Null,
            "true" => MongoValue::Bool(true),
            "false" => MongoValue::Bool(false),
            "NaN" => MongoValue::Double(f64::NAN),
            "Infinity" => MongoValue::Double(f64::INFINITY),
            "new" => {
                let offset = self.offset();
                let Some(name) = self.word() else {
                    return self.fail("Write a type name after new.");
                };
                return self.named_value(offset, name);
            }
            _ if self.take('(') => MongoValue::Constructor {
                name: word,
                arguments: self.items(')', Self::value)?,
            },
            _ if matches!(word.as_str(), "MinKey" | "MaxKey") => MongoValue::Constructor {
                name: word,
                arguments: Vec::new(),
            },
            _ => {
                return Err(MongoSyntaxError::new(
                    offset,
                    format!("Put quotes around {word} to use it as text."),
                ));
            }
        })
    }

    fn value(&mut self) -> Parsed<MongoValue> {
        if self.take('{') {
            return self.items('}', Self::field).map(MongoValue::Document);
        }
        if self.take('[') {
            return self.items(']', Self::value).map(MongoValue::Array);
        }
        if self.take('-') {
            if self.take_word("Infinity") {
                return Ok(MongoValue::Double(f64::NEG_INFINITY));
            }
            return self.number(true);
        }
        if let Some(text) = self.text_token() {
            return Ok(MongoValue::Text(text));
        }
        let offset = self.offset();
        if let Some(word) = self.word() {
            return self.named_value(offset, word);
        }
        match self.tokens.peek().map(|token| token.kind.clone()) {
            Some(TokenKind::Number) => self.number(false),
            Some(TokenKind::Regex { pattern, options }) => {
                self.next();
                Ok(MongoValue::Regex { pattern, options })
            }
            _ => self.fail("Write a value here."),
        }
    }

    fn take_word(&mut self, word: &str) -> bool {
        let found = self
            .tokens
            .peek()
            .is_some_and(|token| self.text.get(token.range.clone()) == Some(word));
        if found {
            self.next();
        }
        found
    }

    fn argument(&mut self) -> Parsed<MongoArgument> {
        let start = self.offset();
        let value = self.value()?;
        Ok(MongoArgument {
            value,
            range: start..self.end,
        })
    }

    fn command(&mut self) -> Parsed<MongoCommand> {
        let mut command = MongoCommand::default();
        let mut path = Vec::<String>::new();
        loop {
            if self.take('[') {
                let Some(name) = self.text_token() else {
                    return self.fail("Write a collection name in quotes here.");
                };
                self.require(']')?;
                path.push(name);
            } else if self.take('.') {
                let start = self.offset();
                let Some(name) = self.word() else {
                    return self.fail("Write a collection or a method name here.");
                };
                if self.take('(') {
                    let call = MongoCall {
                        name,
                        arguments: self.items(')', Self::argument)?,
                        range: start..self.end,
                    };
                    if !command.scope(&mut path, &call)? {
                        command.calls.push(call);
                    }
                } else {
                    path.push(name);
                }
            } else {
                break;
            }
            if !command.calls.is_empty() && !path.is_empty() {
                return self.fail("Write ( after the method name.");
            }
        }
        if command.calls.is_empty() {
            return self.fail("Write a method here, for example .find({}).");
        }
        Ok(command)
    }
}

impl MongoCommand {
    fn scope(&mut self, path: &mut Vec<String>, call: &MongoCall) -> Parsed<bool> {
        let named = match call.arguments.as_slice() {
            [
                MongoArgument {
                    value: MongoValue::Text(name),
                    ..
                },
            ] => Some(name.clone()),
            _ => None,
        };
        let first = self.calls.is_empty() && self.collection.is_none();
        let target = match call.name.as_str() {
            "getSiblingDB" if first && path.is_empty() => &mut self.database,
            "getCollection" if first && path.is_empty() => &mut self.collection,
            _ => {
                if !path.is_empty() {
                    let name = std::mem::take(path).join(".");
                    self.collection = Some(match self.collection.take() {
                        Some(parent) => format!("{parent}.{name}"),
                        None => name,
                    });
                }
                return Ok(false);
            }
        };
        let Some(name) = named else {
            return Err(MongoSyntaxError::new(
                call.range.start,
                format!("Write one name in quotes in {}.", call.name),
            ));
        };
        *target = Some(name);
        Ok(true)
    }
}

pub fn parse_mongo(text: &str) -> Parsed<MongoStatement> {
    let Lexed { tokens, error } = lex(text);
    if let Some(error) = error {
        return Err(error);
    }
    let tokens: Vec<Token> = tokens
        .into_iter()
        .filter(|token| !token.comment())
        .collect();
    let mut parser = Parser {
        text,
        tokens: tokens.into_iter().peekable(),
        end: 0,
        depth: 0,
    };
    let start = parser.offset();
    let word = parser.word();
    let statement = match word.as_deref() {
        Some("use") => {
            let from = parser.end;
            while parser.tokens.peek().is_some_and(|token| !token.is(';')) {
                parser.next();
            }
            let name = text.get(from..parser.end).unwrap_or_default().trim();
            let name = name.trim_matches(['"', '\'']);
            if name.is_empty() {
                return parser.fail("Write a database name after use.");
            }
            MongoStatement::Use(name.into())
        }
        Some("show") => match parser.word() {
            Some(subject) => MongoStatement::Show(subject),
            None => return parser.fail("Write databases or collections after show."),
        },
        Some("db") => MongoStatement::Command(parser.command()?),
        _ => {
            return Err(MongoSyntaxError::new(
                start,
                "Start the statement with db, use or show.",
            ));
        }
    };
    while parser.take(';') {}
    if parser.tokens.peek().is_some() {
        return parser.fail("Write one statement at a time here.");
    }
    Ok(statement)
}
