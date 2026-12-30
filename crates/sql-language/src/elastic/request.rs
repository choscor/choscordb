use std::ops::Range;

const METHODS: [&str; 6] = ["GET", "POST", "PUT", "DELETE", "HEAD", "PATCH"];

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ElasticRequest {
    pub method: &'static str,
    pub path: String,
    pub body: String,
}

impl ElasticRequest {
    pub fn segments(&self) -> impl Iterator<Item = &str> {
        self.route().split('/').filter(|part| !part.is_empty())
    }
    pub fn route(&self) -> &str {
        self.path.split('?').next().unwrap_or_default()
    }
    pub fn parameter(&self, name: &str) -> Option<&str> {
        self.path.split_once('?')?.1.split('&').find_map(|pair| {
            let (found, value) = pair.split_once('=').unwrap_or((pair, ""));
            (found == name).then_some(value)
        })
    }
    pub fn endpoint(&self) -> &str {
        self.segments()
            .find(|part| part.starts_with('_') && *part != "_all")
            .unwrap_or_default()
    }
}

#[derive(Clone, Debug)]
pub(super) struct Block {
    pub(super) method: Range<usize>,
    pub(super) path: Range<usize>,
    pub(super) body: Range<usize>,
    pub(super) range: Range<usize>,
}

pub(super) enum Line {
    Request(Block),
    Comment(Range<usize>),
}

fn comment(line: &str) -> bool {
    let line = line.trim_start();
    line.starts_with('#') || line.starts_with("//")
}

fn method(word: &str) -> Option<&'static str> {
    METHODS
        .into_iter()
        .find(|known| known.eq_ignore_ascii_case(word))
}

fn head(line: &str, start: usize) -> Option<Block> {
    let word = line.split_whitespace().next()?;
    method(word)?;
    let at = line.find(word)?;
    let after = at + word.len();
    let rest = line.get(after..)?;
    let path = rest.trim();
    if path.starts_with(['{', '"', ':', '}']) || path.contains(char::is_whitespace) {
        return None;
    }
    let from = after + (rest.len() - rest.trim_start().len());
    let end = start + from + path.len();
    Some(Block {
        method: start + at..start + after,
        path: start + from..end,
        body: end..end,
        range: start + at..end,
    })
}

pub(super) fn read(text: &str) -> Vec<Line> {
    let mut lines: Vec<Line> = Vec::new();
    let mut start = 0;
    for line in text.split_inclusive('\n') {
        let written = line.trim_end();
        let end = start + written.len();
        if let Some(block) = head(written, start) {
            lines.push(Line::Request(block));
        } else if comment(written) {
            lines.push(Line::Comment(start..end));
        } else if !written.is_empty() {
            let open = lines.iter_mut().rev().find_map(|line| match line {
                Line::Request(block) => Some(block),
                Line::Comment(_) => None,
            });
            match open {
                Some(block) => {
                    if block.body.is_empty() {
                        block.body.start = start;
                    }
                    block.body.end = end;
                    block.range.end = end;
                }
                None => lines.push(Line::Request(Block {
                    method: start..start,
                    path: start..start,
                    body: start..end,
                    range: start..end,
                })),
            }
        }
        start += line.len();
    }
    lines
}

pub(super) fn blocks(text: &str) -> Vec<Block> {
    read(text)
        .into_iter()
        .filter_map(|line| match line {
            Line::Request(block) => Some(block),
            Line::Comment(_) => None,
        })
        .collect()
}

pub(super) fn body(text: &str, block: &Block) -> String {
    text.get(block.body.clone())
        .unwrap_or_default()
        .lines()
        .filter(|line| !comment(line))
        .collect::<Vec<_>>()
        .join("\n")
}

pub fn parse_elastic(text: &str) -> Result<ElasticRequest, &'static str> {
    let blocks = blocks(text);
    let [block] = blocks.as_slice() else {
        return Err("Enter one request, for example GET /my-index/_search");
    };
    let written = |range: &Range<usize>| text.get(range.clone()).unwrap_or_default();
    let method = method(written(&block.method))
        .ok_or("Start the request with GET, POST, PUT, DELETE or HEAD and a path.")?;
    let path = written(&block.path);
    Ok(ElasticRequest {
        method,
        path: if path.starts_with('/') {
            path.to_owned()
        } else {
            format!("/{path}")
        },
        body: body(text, block),
    })
}

pub fn elastic_path(name: &str) -> String {
    let mut path = String::with_capacity(name.len());
    for byte in name.bytes() {
        if byte.is_ascii_alphanumeric() || b"-_.~".contains(&byte) {
            path.push(char::from(byte));
        } else {
            path.push_str(&format!("%{byte:02X}"));
        }
    }
    path
}
