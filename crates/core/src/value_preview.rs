use choscordb_driver_api::{counted, geometry_text};
use serde_json::Value as Json;

pub const VALUE_PREVIEW_MAX_BYTES: usize = 16 * 1024 * 1024;
pub const MAX_JSON_PREVIEW_NODES: usize = 10_000;
const MAX_JSON_PREVIEW_TEXT_CHARS: usize = 200;
const PDF_PREVIEW_SCALE: f32 = 2.0;
const PDF_PREVIEW_MAX_PIXELS: f32 = 1600.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ValuePreviewKind {
    Json,
    Image,
    Pdf,
    Geometry,
    None,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct JsonPreviewNode {
    pub parent: Option<usize>,
    pub key: String,
    pub value: String,
    pub kind: &'static str,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ValuePreview {
    pub kind: ValuePreviewKind,
    pub summary: String,
    pub pretty: String,
    pub minified: String,
    pub nodes: Vec<JsonPreviewNode>,
    pub nodes_truncated: bool,
    pub image_format: String,
    pub page_image: Vec<u8>,
    pub pdf_pages: usize,
}

impl ValuePreview {
    fn new(kind: ValuePreviewKind, summary: impl Into<String>) -> Self {
        Self {
            kind,
            summary: summary.into(),
            pretty: String::new(),
            minified: String::new(),
            nodes: Vec::new(),
            nodes_truncated: false,
            image_format: String::new(),
            page_image: Vec::new(),
            pdf_pages: 0,
        }
    }
}

pub fn value_preview_too_large(bytes: u64) -> Option<String> {
    (bytes > VALUE_PREVIEW_MAX_BYTES as u64).then(|| {
        format!(
            "A preview is limited to {} MiB. Use the byte window for this value.",
            VALUE_PREVIEW_MAX_BYTES >> 20
        )
    })
}

pub fn value_preview(bytes: &[u8], binary: bool, database_type: &str) -> ValuePreview {
    if let Some(reason) = value_preview_too_large(bytes.len() as u64) {
        return ValuePreview::new(ValuePreviewKind::None, reason);
    }
    let database_type = database_type.to_ascii_lowercase();
    let geometry = [
        "geometry",
        "geography",
        "point",
        "linestring",
        "polygon",
        "multi",
    ]
    .iter()
    .any(|name| database_type.contains(name));
    if geometry {
        return match geometry_text(bytes, binary, database_type.contains("geography")) {
            Ok(wkt) => {
                let mut preview = ValuePreview::new(ValuePreviewKind::Geometry, "Geometry as WKT");
                preview.pretty = wkt;
                preview
            }
            Err(reason) => ValuePreview::new(ValuePreviewKind::None, reason),
        };
    }
    if binary {
        if let Some(format) = image_format(bytes) {
            let mut preview = ValuePreview::new(ValuePreviewKind::Image, format!("{format} image"));
            preview.image_format = format.into();
            return preview;
        }
        if bytes.starts_with(b"%PDF-") {
            return pdf_preview(bytes);
        }
        return ValuePreview::new(
            ValuePreviewKind::None,
            "This binary value is not an image, a PDF document or a geometry.",
        );
    }
    let Ok(text) = std::str::from_utf8(bytes) else {
        return ValuePreview::new(ValuePreviewKind::None, "The value is not UTF-8 text.");
    };
    match serde_json::from_str::<Json>(text) {
        Ok(json) => json_preview(&json),
        Err(error) => ValuePreview::new(
            ValuePreviewKind::None,
            format!("The value is not JSON: {error}"),
        ),
    }
}

fn json_preview(json: &Json) -> ValuePreview {
    let mut preview = ValuePreview::new(ValuePreviewKind::Json, "JSON");
    preview.pretty = serde_json::to_string_pretty(json).unwrap_or_default();
    preview.minified = json.to_string();
    let mut pending: Vec<(Option<usize>, String, &Json)> = vec![(None, "$".into(), json)];
    while let Some((parent, key, value)) = pending.pop() {
        if preview.nodes.len() == MAX_JSON_PREVIEW_NODES {
            preview.nodes_truncated = true;
            preview.summary =
                format!("JSON. The tree shows the first {MAX_JSON_PREVIEW_NODES} items.");
            break;
        }
        let index = preview.nodes.len();
        let (kind, text) = match value {
            Json::Object(map) => ("object", format!("{{{} keys}}", map.len())),
            Json::Array(items) => ("array", format!("[{} items]", items.len())),
            Json::String(text) => ("string", shortened(&Json::String(text.clone()).to_string())),
            Json::Number(number) => ("number", number.to_string()),
            Json::Bool(flag) => ("boolean", flag.to_string()),
            Json::Null => ("null", "null".into()),
        };
        preview.nodes.push(JsonPreviewNode {
            parent,
            key,
            value: text,
            kind,
        });
        match value {
            Json::Object(map) => {
                for (child_key, child) in map.iter().rev() {
                    pending.push((Some(index), child_key.clone(), child));
                }
            }
            Json::Array(items) => {
                for (position, child) in items.iter().enumerate().rev() {
                    pending.push((Some(index), format!("[{position}]"), child));
                }
            }
            _ => {}
        }
    }
    preview
}

fn shortened(text: &str) -> String {
    if text.chars().count() <= MAX_JSON_PREVIEW_TEXT_CHARS {
        return text.into();
    }
    let mut short: String = text.chars().take(MAX_JSON_PREVIEW_TEXT_CHARS).collect();
    short.push('…');
    short
}

fn image_format(bytes: &[u8]) -> Option<&'static str> {
    if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        Some("PNG")
    } else if bytes.starts_with(&[0xff, 0xd8, 0xff]) {
        Some("JPEG")
    } else if bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a") {
        Some("GIF")
    } else if bytes.len() >= 12 && &bytes[..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        Some("WEBP")
    } else if bytes.starts_with(b"BM") && bytes.len() >= 26 {
        Some("BMP")
    } else {
        None
    }
}

fn pdf_version(bytes: &[u8]) -> String {
    let version: String = bytes[5..]
        .iter()
        .take_while(|byte| byte.is_ascii_digit() || **byte == b'.')
        .take(8)
        .map(|byte| *byte as char)
        .collect();
    if version.is_empty() {
        "unknown".into()
    } else {
        version
    }
}

fn pdf_preview(bytes: &[u8]) -> ValuePreview {
    let version = pdf_version(bytes);
    match render_pdf_page(bytes, 1) {
        Ok((pages, png)) => {
            let mut preview = ValuePreview::new(
                ValuePreviewKind::Pdf,
                format!(
                    "PDF document, version {version}, {}, {}.",
                    counted(pages, "page"),
                    counted(bytes.len(), "byte")
                ),
            );
            preview.page_image = png;
            preview.pdf_pages = pages;
            preview
        }
        Err(error) => {
            let reason = match error {
                PdfRenderError::MissingPage(_) => "the document has no pages",
                PdfRenderError::Failed(reason) => reason,
            };
            let pages = bytes
                .windows(12)
                .filter(|window| window.starts_with(b"/Type") && is_page_marker(window))
                .count();
            ValuePreview::new(
                ValuePreviewKind::Pdf,
                format!(
                    "PDF document, version {version}, about {}, {}. ChoscorDB cannot render it: {reason}.",
                    counted(pages, "page"),
                    counted(bytes.len(), "byte")
                ),
            )
        }
    }
}

enum PdfRenderError {
    MissingPage(usize),
    Failed(&'static str),
}

fn render_pdf_page(bytes: &[u8], number: usize) -> Result<(usize, Vec<u8>), PdfRenderError> {
    use hayro::hayro_interpret::InterpreterSettings;
    use hayro::hayro_syntax::{LoadPdfError, Pdf};
    use hayro::vello_cpu::color::palette::css::WHITE;
    use hayro::{PixmapSettings, RenderCache, RenderSettings, render};
    let data = bytes.to_vec();
    std::panic::catch_unwind(move || {
        let pdf = Pdf::new(data).map_err(|error| {
            PdfRenderError::Failed(match error {
                LoadPdfError::Decryption(_) => "the document is encrypted",
                LoadPdfError::Invalid => "the document is not valid",
            })
        })?;
        let pages = pdf.pages();
        let page = number
            .checked_sub(1)
            .and_then(|index| pages.get(index))
            .ok_or(PdfRenderError::MissingPage(pages.len()))?;
        let (width, height) = page.render_dimensions();
        let longest = width.max(height);
        if !(longest.is_finite() && longest >= 1.0) {
            return Err(PdfRenderError::Failed("the page has no size"));
        }
        let scale = PDF_PREVIEW_SCALE.min(PDF_PREVIEW_MAX_PIXELS / longest);
        let pixmap = render(
            page,
            &RenderCache::new(),
            &InterpreterSettings::default(),
            &RenderSettings::default(),
            &PixmapSettings {
                x_scale: scale,
                y_scale: scale,
                bg_color: WHITE,
            },
        );
        let png = pixmap
            .into_png()
            .map_err(|_| PdfRenderError::Failed("the page image cannot be encoded"))?;
        Ok((pages.len(), png))
    })
    .unwrap_or(Err(PdfRenderError::Failed("the renderer failed")))
}

fn is_page_marker(window: &[u8]) -> bool {
    let rest = &window[5..];
    let start = rest
        .iter()
        .position(|byte| *byte != b' ')
        .unwrap_or(rest.len());
    let rest = &rest[start..];
    rest.starts_with(b"/Page") && rest.get(5).is_none_or(|byte| !byte.is_ascii_alphabetic())
}

pub fn pdf_page_image(bytes: &[u8], number: usize) -> Result<Vec<u8>, String> {
    match render_pdf_page(bytes, number) {
        Ok((_, png)) => Ok(png),
        Err(PdfRenderError::MissingPage(pages)) => Err(format!(
            "Page {number} does not exist. The document has {}.",
            counted(pages, "page")
        )),
        Err(PdfRenderError::Failed(reason)) => Err(format!(
            "ChoscorDB cannot render the PDF document: {reason}."
        )),
    }
}
