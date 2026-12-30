use std::ops::Range;

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum TokenKind {
    Word,
    Number,
    Text(String),
    Regex { pattern: String, options: String },
    Punctuation(char),
    LineComment,
    BlockComment,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Token {
    pub(crate) kind: TokenKind,
    pub(crate) range: Range<usize>,
    pub(crate) newline_before: bool,
}

impl Token {
    pub(crate) fn is(&self, character: char) -> bool {
        self.kind == TokenKind::Punctuation(character)
    }
    pub(crate) fn comment(&self) -> bool {
        matches!(self.kind, TokenKind::LineComment | TokenKind::BlockComment)
    }
    fn ends_value(&self) -> bool {
        match self.kind {
            TokenKind::Punctuation(character) => matches!(character, ')' | ']' | '}'),
            _ => !self.comment(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MongoSyntaxError {
    pub offset: usize,
    pub message: String,
}

impl MongoSyntaxError {
    pub(crate) fn new(offset: usize, message: impl Into<String>) -> Self {
        Self {
            offset,
            message: message.into(),
        }
    }
}

pub(crate) struct Lexed {
    pub(crate) tokens: Vec<Token>,
    pub(crate) error: Option<MongoSyntaxError>,
}

pub(crate) fn word_character(character: char) -> bool {
    character.is_alphanumeric() || matches!(character, '_' | '$')
}

struct Lexer<'a> {
    text: &'a str,
    at: usize,
}

impl Lexer<'_> {
    fn rest(&self) -> &str {
        self.text.get(self.at..).unwrap_or_default()
    }
    fn next(&mut self) -> Option<char> {
        let character = self.rest().chars().next()?;
        self.at += character.len_utf8();
        Some(character)
    }
    fn take_while(&mut self, accepts: impl Fn(char) -> bool) {
        let rest = self.rest();
        self.at += rest.find(|c| !accepts(c)).unwrap_or(rest.len());
    }

    fn escape(&mut self) -> Option<String> {
        let hex = |lexer: &mut Self, digits: usize| {
            let code = lexer.rest().get(..digits)?;
            let code = u32::from_str_radix(code, 16).ok()?;
            lexer.at += digits;
            Some(code)
        };
        let character = match self.next()? {
            'n' => '\n',
            'r' => '\r',
            't' => '\t',
            'b' => '\u{8}',
            'f' => '\u{c}',
            'v' => '\u{b}',
            '0' => '\0',
            '\n' => return Some(String::new()),
            'x' => char::from_u32(hex(self, 2)?)?,
            'u' if self.rest().starts_with('{') => {
                let end = self.rest().find('}')?;
                let code = u32::from_str_radix(self.rest().get(1..end)?, 16).ok()?;
                self.at += end + 1;
                char::from_u32(code)?
            }
            'u' => {
                let first = hex(self, 4)?;
                if !(0xd800..0xdc00).contains(&first) {
                    return char::from_u32(first).map(String::from);
                }
                if !self.rest().starts_with("\\u") {
                    return None;
                }
                self.at += 2;
                let second = u16::try_from(hex(self, 4)?).ok()?;
                let units = [u16::try_from(first).ok()?, second];
                return String::from_utf16(&units).ok();
            }
            other => other,
        };
        Some(character.into())
    }

    fn quoted(&mut self, quote: char) -> Result<TokenKind, &'static str> {
        let mut value = String::new();
        loop {
            match self.next() {
                None => return Err("The text has no closing quote."),
                Some('\n') if quote != '`' => return Err("The text has no closing quote."),
                Some('\\') => {
                    value.push_str(&self.escape().ok_or("The escape sequence is not correct.")?);
                }
                Some(character) if character == quote => return Ok(TokenKind::Text(value)),
                Some(character) => value.push(character),
            }
        }
    }

    fn regex(&mut self) -> Result<TokenKind, &'static str> {
        const OPEN: &str = "The regular expression has no closing slash.";
        let mut pattern = String::new();
        let mut class = false;
        loop {
            match self.next() {
                None | Some('\n') => return Err(OPEN),
                Some('\\') => match self.next().ok_or(OPEN)? {
                    '/' => pattern.push('/'),
                    escaped => pattern.extend(['\\', escaped]),
                },
                Some('/') if !class => break,
                Some(character) => {
                    class = match character {
                        '[' => true,
                        ']' => false,
                        _ => class,
                    };
                    pattern.push(character);
                }
            }
        }
        let start = self.at;
        self.take_while(|c| c.is_ascii_alphabetic());
        let options = self.text.get(start..self.at).unwrap_or_default().to_owned();
        Ok(TokenKind::Regex { pattern, options })
    }

    fn number(&mut self) {
        self.take_while(|c| c.is_alphanumeric() || matches!(c, '.' | '_'));
        let exponent = self
            .text
            .get(..self.at)
            .is_some_and(|text| text.ends_with(['e', 'E']));
        if exponent && self.rest().starts_with(['+', '-']) {
            self.at += 1;
            self.take_while(|c| c.is_ascii_digit());
        }
    }

    fn token(&mut self, after_value: bool) -> Result<TokenKind, &'static str> {
        let rest = self.rest();
        let digit_next = rest.chars().nth(1).is_some_and(|c| c.is_ascii_digit());
        if rest.starts_with("//") {
            self.take_while(|c| c != '\n');
            return Ok(TokenKind::LineComment);
        }
        if rest.starts_with("/*") {
            let end = rest
                .get(2..)
                .and_then(|body| body.find("*/"))
                .ok_or("The comment has no end.")?;
            self.at += end + 4;
            return Ok(TokenKind::BlockComment);
        }
        match self.next().unwrap_or_default() {
            quote @ ('"' | '\'' | '`') => self.quoted(quote),
            '/' if !after_value => self.regex(),
            character
                if character.is_ascii_digit()
                    || (character == '.' && digit_next && !after_value) =>
            {
                self.number();
                Ok(TokenKind::Number)
            }
            character if word_character(character) => {
                self.take_while(word_character);
                Ok(TokenKind::Word)
            }
            character => Ok(TokenKind::Punctuation(character)),
        }
    }
}

pub(crate) fn lex(text: &str) -> Lexed {
    let mut lexer = Lexer { text, at: 0 };
    let mut tokens: Vec<Token> = Vec::new();
    let mut after_value = false;
    loop {
        let space = lexer.at;
        lexer.take_while(char::is_whitespace);
        let newline_before = text
            .get(space..lexer.at)
            .is_some_and(|space| space.contains('\n'));
        let start = lexer.at;
        if start >= text.len() {
            return Lexed {
                tokens,
                error: None,
            };
        }
        match lexer.token(after_value) {
            Ok(kind) => {
                let token = Token {
                    kind,
                    range: start..lexer.at,
                    newline_before,
                };
                if !token.comment() {
                    after_value = token.ends_value();
                }
                tokens.push(token);
            }
            Err(message) => {
                return Lexed {
                    tokens,
                    error: Some(MongoSyntaxError::new(start, message)),
                };
            }
        }
    }
}
