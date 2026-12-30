use super::lexer::{Token, TokenKind};

const MAX_GROUP_WIDTH: usize = 60;

fn source<'a>(text: &'a str, token: &Token) -> &'a str {
    text.get(token.range.clone()).unwrap_or_default().trim_end()
}

fn wordlike(token: &Token) -> bool {
    matches!(
        token.kind,
        TokenKind::Word | TokenKind::Number | TokenKind::Text(_) | TokenKind::Regex { .. }
    )
}

fn statement_break(previous: &Token, token: &Token, depth: usize) -> bool {
    depth == 0 && token.newline_before && !token.is('.') && !previous.is('.')
}

fn spaced(previous: &Token, token: &Token) -> bool {
    if token.is(',') || token.is(';') || token.is(':') || token.is('.') {
        return false;
    }
    if previous.is('{') || token.is('}') {
        return !(previous.is('{') && token.is('}'));
    }
    previous.is(',')
        || previous.is(':')
        || previous.is(';')
        || previous.comment()
        || token.comment()
        || (wordlike(previous) && wordlike(token))
}

struct Group {
    width: usize,
    comment: bool,
}

fn groups(text: &str, tokens: &[Token]) -> Vec<Option<Group>> {
    let mut groups: Vec<Option<Group>> = tokens.iter().map(|_| None).collect();
    let mut open = Vec::new();
    let mut width = 0;
    let mut comments = 0;
    for (index, token) in tokens.iter().enumerate() {
        width += source(text, token).chars().count();
        width += usize::from(token.is(',') || token.is(':'));
        comments += usize::from(token.kind == TokenKind::LineComment);
        match token.kind {
            TokenKind::Punctuation('{' | '[' | '(') => open.push((index, width, comments)),
            TokenKind::Punctuation('}' | ']' | ')') => {
                if let Some((start, before, commented)) = open.pop()
                    && let Some(group) = groups.get_mut(start)
                {
                    *group = Some(Group {
                        width: width - before,
                        comment: comments > commented,
                    });
                }
            }
            _ => {}
        }
    }
    groups
}

struct Layout {
    output: String,
    indent: usize,
    levels: Vec<bool>,
}

impl Layout {
    fn line(&mut self, extra: usize) {
        while self.output.ends_with(' ') {
            self.output.pop();
        }
        let level = self.levels.iter().filter(|broken| **broken).count() + extra;
        self.output.push('\n');
        self.output.push_str(&" ".repeat(level * self.indent));
    }
}

pub(super) fn layout(text: &str, tokens: &[Token], indent: u8) -> String {
    let groups = groups(text, tokens);
    let mut out = Layout {
        output: String::new(),
        indent: usize::from(indent),
        levels: Vec::new(),
    };
    let mut previous: Option<&Token> = None;
    for (token, group) in tokens.iter().zip(&groups) {
        let closes = matches!(token.kind, TokenKind::Punctuation('}' | ']' | ')'));
        let broken = out.levels.last().copied().unwrap_or(false);
        if closes {
            out.levels.pop();
        }
        if let Some(previous) = previous {
            let opened = matches!(previous.kind, TokenKind::Punctuation('{' | '[' | '('));
            let trailing = token.comment() && !token.newline_before;
            if previous.kind == TokenKind::LineComment
                || (broken && !trailing && (closes || opened || previous.is(',')))
                || statement_break(previous, token, out.levels.len())
            {
                out.line(0);
            } else if token.is('.') && token.newline_before && out.levels.is_empty() {
                out.line(1);
            } else if spaced(previous, token) {
                out.output.push(' ');
            }
        }
        out.output.push_str(source(text, token));
        if matches!(token.kind, TokenKind::Punctuation('{' | '[' | '(')) {
            let wide = group
                .as_ref()
                .is_some_and(|group| group.width > MAX_GROUP_WIDTH && !token.is('('));
            let comment = group.as_ref().is_some_and(|group| group.comment);
            out.levels.push(wide || comment);
        }
        previous = Some(token);
    }
    out.output
}

pub(super) fn minify(text: &str, tokens: &[Token]) -> String {
    let mut output = String::new();
    let mut previous: Option<&Token> = None;
    let mut depth = 0usize;
    for token in tokens {
        if let Some(previous) = previous {
            if previous.kind == TokenKind::LineComment || statement_break(previous, token, depth) {
                output.push('\n');
            } else if wordlike(previous) && wordlike(token) {
                output.push(' ');
            }
        }
        match token.kind {
            TokenKind::Punctuation('{' | '[' | '(') => depth += 1,
            TokenKind::Punctuation('}' | ']' | ')') => depth = depth.saturating_sub(1),
            _ => {}
        }
        output.push_str(source(text, token));
        previous = Some(token);
    }
    output
}
