const HAS_Z: u8 = 0x01;
const HAS_M: u8 = 0x02;
const SINGLE_POINT: u8 = 0x08;
const SINGLE_LINE: u8 = 0x10;
const COORDINATE_BYTES: usize = 8;
const FIGURE_BYTES: usize = 5;
const SHAPE_BYTES: usize = 9;
const MAX_DEPTH: usize = 32;

struct Reader<'a>(&'a [u8]);

impl Reader<'_> {
    fn take<const N: usize>(&mut self) -> Option<[u8; N]> {
        let (head, tail) = self.0.split_first_chunk::<N>()?;
        self.0 = tail;
        Some(*head)
    }
    fn byte(&mut self) -> Option<u8> {
        self.take::<1>().map(|[byte]| byte)
    }
    fn index(&mut self) -> Option<i32> {
        self.take().map(i32::from_le_bytes)
    }
    fn number(&mut self) -> Option<f64> {
        self.take().map(f64::from_le_bytes)
    }
    fn count(&mut self, item_bytes: usize) -> Option<usize> {
        let count = usize::try_from(self.index()?).ok()?;
        (count.checked_mul(item_bytes)? <= self.0.len()).then_some(count)
    }
    fn numbers(&mut self, count: usize) -> Option<Vec<f64>> {
        (0..count).map(|_| self.number()).collect()
    }
}

struct Figure {
    kind: u8,
    first_point: usize,
}

struct Shape {
    parent: i32,
    first_figure: i32,
    kind: u8,
}

struct Clr {
    version: u8,
    points: Vec<String>,
    figures: Vec<Figure>,
    shapes: Vec<Shape>,
}

fn coordinates(values: &[f64]) -> String {
    values
        .iter()
        .map(|value| {
            if value.is_nan() {
                "NULL".to_owned()
            } else {
                value.to_string()
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

pub(crate) fn clr_geometry_text(bytes: &[u8], geography: bool) -> Option<String> {
    let mut reader = Reader(bytes);
    let version = reader.byte()?;
    let flags = reader.byte()?;
    if !(1..=2).contains(&version) {
        return None;
    }
    let single = flags & (SINGLE_POINT | SINGLE_LINE) != 0;
    let count = match flags {
        _ if flags & SINGLE_POINT != 0 => 1,
        _ if flags & SINGLE_LINE != 0 => 2,
        _ => reader.count(2 * COORDINATE_BYTES)?,
    };
    let pairs = reader.numbers(count * 2)?;
    let mut extra = Vec::new();
    for flag in [HAS_Z, HAS_M] {
        if flags & flag != 0 {
            extra.push(reader.numbers(count)?);
        }
    }
    let points = pairs
        .chunks_exact(2)
        .enumerate()
        .map(|(index, pair)| {
            let mut values = pair.to_vec();
            if geography {
                values.reverse();
            }
            values.extend(extra.iter().filter_map(|numbers| numbers.get(index)));
            coordinates(&values)
        })
        .collect();
    let mut clr = Clr {
        version,
        points,
        figures: Vec::new(),
        shapes: Vec::new(),
    };
    if single {
        return reader.0.is_empty().then(|| {
            let name = if count == 1 { "POINT" } else { "LINESTRING" };
            format!("{name} ({})", clr.points.join(", "))
        });
    }
    for _ in 0..reader.count(FIGURE_BYTES)? {
        clr.figures.push(Figure {
            kind: reader.byte()?,
            first_point: usize::try_from(reader.index()?).ok()?,
        });
    }
    for _ in 0..reader.count(SHAPE_BYTES)? {
        clr.shapes.push(Shape {
            parent: reader.index()?,
            first_figure: reader.index()?,
            kind: reader.byte()?,
        });
    }
    clr.shape(0, 0)
}

impl Clr {
    fn figure_range(&self, shape: usize) -> Option<std::ops::Range<usize>> {
        let first = self.shapes.get(shape)?.first_figure;
        let Ok(start) = usize::try_from(first) else {
            return Some(0..0);
        };
        let end = self
            .shapes
            .iter()
            .skip(shape + 1)
            .find_map(|shape| usize::try_from(shape.first_figure).ok())
            .unwrap_or(self.figures.len());
        (start <= end && end <= self.figures.len()).then_some(start..end)
    }

    fn figure(&self, figure: usize) -> Option<String> {
        let start = self.figures.get(figure)?.first_point;
        let end = self
            .figures
            .get(figure + 1)
            .map_or(self.points.len(), |next| next.first_point);
        Some(format!("({})", self.points.get(start..end)?.join(", ")))
    }

    fn straight(&self, figures: &std::ops::Range<usize>) -> bool {
        self.version == 1
            || self
                .figures
                .get(figures.clone())
                .is_some_and(|figures| figures.iter().all(|figure| figure.kind <= 1))
    }

    fn rings(&self, figures: std::ops::Range<usize>) -> Option<String> {
        let rings = figures
            .map(|figure| self.figure(figure))
            .collect::<Option<Vec<_>>>()?;
        Some(format!("({})", rings.join(", ")))
    }

    fn body(&self, shape: usize, depth: usize) -> Option<String> {
        if depth > MAX_DEPTH {
            return None;
        }
        let figures = self.figure_range(shape)?;
        let kind = self.shapes.get(shape)?.kind;
        if (1..=3).contains(&kind) {
            return match (figures.is_empty(), kind) {
                (true, _) => Some("EMPTY".into()),
                (_, 1) => self.figure(figures.start),
                (_, 2) if self.straight(&figures) => self.figure(figures.start),
                (_, 3) if self.straight(&figures) => self.rings(figures),
                _ => None,
            };
        }
        let parent = i32::try_from(shape).ok()?;
        let children = self
            .shapes
            .iter()
            .enumerate()
            .skip(shape + 1)
            .filter(|(_, child)| child.parent == parent)
            .map(|(child, _)| match kind {
                4..=6 => self.body(child, depth + 1),
                7 => self.shape(child, depth + 1),
                _ => None,
            })
            .collect::<Option<Vec<_>>>()?;
        Some(if children.is_empty() {
            "EMPTY".into()
        } else {
            format!("({})", children.join(", "))
        })
    }

    fn shape(&self, shape: usize, depth: usize) -> Option<String> {
        let name = crate::geometry::shape_name(self.shapes.get(shape)?.kind.into())?;
        Some(format!("{name} {}", self.body(shape, depth)?))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bytes(hex: &str) -> Vec<u8> {
        (0..hex.len())
            .step_by(2)
            .map(|index| u8::from_str_radix(&hex[index..index + 2], 16).unwrap())
            .collect()
    }

    #[test]
    fn a_single_point_keeps_the_axis_order_of_its_type() {
        let point = bytes("010c000000000000f03f0000000000000040");
        assert_eq!(
            clr_geometry_text(&point, false).as_deref(),
            Some("POINT (1 2)")
        );
        assert_eq!(
            clr_geometry_text(&point, true).as_deref(),
            Some("POINT (2 1)")
        );
    }

    #[test]
    fn a_damaged_value_gives_no_text() {
        let point = bytes("010c000000000000f03f0000000000000040");
        for value in [
            &point[..0],
            &point[..5],
            &point[..17],
            b"\x03\x0c",
            &[1; 40],
        ] {
            assert_eq!(clr_geometry_text(value, false), None);
        }
        let mut endless = vec![1, 4];
        endless.extend(i32::MAX.to_le_bytes());
        assert_eq!(clr_geometry_text(&endless, false), None);
    }
}
