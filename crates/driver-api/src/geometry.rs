const MAX_GEOMETRY_DEPTH: usize = 32;
const MAX_GEOMETRY_POINTS: u64 = 1_000_000;

pub fn geometry_text(bytes: &[u8], binary: bool, geography: bool) -> Result<String, String> {
    let raw;
    let wkb: &[u8] = if binary {
        bytes
    } else {
        let text = std::str::from_utf8(bytes)
            .map_err(|_| "The geometry value is not UTF-8 text.".to_string())?
            .trim();
        raw = hexadecimal(text)
            .ok_or_else(|| "The geometry value is not hexadecimal WKB.".to_string())?;
        &raw
    };
    let parse = |wkb: &[u8]| {
        let mut reader = Wkb {
            bytes: wkb,
            position: 0,
            points: 0,
        };
        let parsed = reader.geometry(0)?;
        if reader.position != wkb.len() {
            return Err("The geometry value has extra bytes after the WKB.".to_string());
        }
        Ok(parsed)
    };
    let (srid, text) = match parse(wkb) {
        Ok(parsed) => parsed,
        Err(error) => {
            let Some((prefix, rest)) = wkb.split_first_chunk().filter(|_| binary) else {
                return Err(error);
            };
            let prefix = Some(u32::from_le_bytes(*prefix));
            match parse(rest) {
                Ok((embedded, text)) => (embedded.or(prefix), text),
                Err(_) => (
                    prefix,
                    crate::clr_geometry::clr_geometry_text(rest, geography).ok_or(error)?,
                ),
            }
        }
    };
    Ok(match srid.filter(|srid| *srid != 0) {
        Some(srid) => format!("SRID={srid};{text}"),
        None => text,
    })
}

pub(crate) fn shape_name(code: u32) -> Option<&'static str> {
    Some(match code {
        1 => "POINT",
        2 => "LINESTRING",
        3 => "POLYGON",
        4 => "MULTIPOINT",
        5 => "MULTILINESTRING",
        6 => "MULTIPOLYGON",
        7 => "GEOMETRYCOLLECTION",
        _ => return None,
    })
}

fn hexadecimal(text: &str) -> Option<Vec<u8>> {
    if text.is_empty() {
        return None;
    }
    text.as_bytes()
        .chunks(2)
        .map(|pair| {
            let [high, low] = *<&[u8; 2]>::try_from(pair).ok()?;
            let digit = |byte: u8| char::from(byte).to_digit(16);
            u8::try_from(digit(high)? << 4 | digit(low)?).ok()
        })
        .collect()
}

struct Wkb<'a> {
    bytes: &'a [u8],
    position: usize,
    points: u64,
}

impl Wkb<'_> {
    fn take<const N: usize>(&mut self) -> Result<[u8; N], String> {
        let end = self.position + N;
        let slice = self
            .bytes
            .get(self.position..end)
            .ok_or_else(|| "The geometry WKB ends too early.".to_string())?;
        self.position = end;
        Ok(slice.try_into().unwrap_or([0; N]))
    }
    fn u32(&mut self, little: bool) -> Result<u32, String> {
        let bytes = self.take::<4>()?;
        Ok(if little {
            u32::from_le_bytes(bytes)
        } else {
            u32::from_be_bytes(bytes)
        })
    }
    fn f64(&mut self, little: bool) -> Result<f64, String> {
        let bytes = self.take::<8>()?;
        Ok(if little {
            f64::from_le_bytes(bytes)
        } else {
            f64::from_be_bytes(bytes)
        })
    }
    fn count(&mut self, little: bool) -> Result<u32, String> {
        let count = self.u32(little)?;
        if count as usize > self.bytes.len().saturating_sub(self.position) {
            return Err("The geometry WKB has an invalid count.".into());
        }
        Ok(count)
    }
    fn point(&mut self, little: bool, dimensions: usize) -> Result<String, String> {
        self.points += 1;
        if self.points > MAX_GEOMETRY_POINTS {
            return Err("The geometry has more than 1,000,000 points.".into());
        }
        let mut values = Vec::with_capacity(dimensions);
        for _ in 0..dimensions {
            values.push(self.f64(little)?.to_string());
        }
        Ok(values.join(" "))
    }
    fn points(&mut self, little: bool, dimensions: usize) -> Result<String, String> {
        let count = self.count(little)?;
        let points = (0..count)
            .map(|_| self.point(little, dimensions))
            .collect::<Result<Vec<_>, _>>()?;
        Ok(format!("({})", points.join(", ")))
    }
    fn geometry(&mut self, depth: usize) -> Result<(Option<u32>, String), String> {
        if depth > MAX_GEOMETRY_DEPTH {
            return Err("The geometry is nested too deeply.".into());
        }
        let little = match self.take::<1>()? {
            [1] => true,
            [0] => false,
            _ => return Err("The geometry WKB has an invalid byte order.".into()),
        };
        let code = self.u32(little)?;
        let srid = if code & 0x2000_0000 != 0 {
            Some(self.u32(little)?)
        } else {
            None
        };
        let has_z = code & 0x8000_0000 != 0 || (code & 0xffff) / 1000 % 2 == 1;
        let has_m = code & 0x4000_0000 != 0 || (code & 0xffff) / 1000 >= 2;
        let base = (code & 0xffff) % 1000;
        let dimensions = 2 + usize::from(has_z) + usize::from(has_m);
        let suffix = match (has_z, has_m) {
            (true, true) => " ZM",
            (true, false) => " Z",
            (false, true) => " M",
            (false, false) => "",
        };
        let name = shape_name(base)
            .ok_or_else(|| format!("The geometry type {base} is not supported."))?;
        let body = self.body(base, little, dimensions, depth)?;
        let text = if body == "()" || body == "EMPTY" {
            format!("{name}{suffix} EMPTY")
        } else {
            format!("{name}{suffix} {body}")
        };
        Ok((srid, text))
    }
    fn body(
        &mut self,
        base: u32,
        little: bool,
        dimensions: usize,
        depth: usize,
    ) -> Result<String, String> {
        Ok(match base {
            1 => {
                let point = self.point(little, dimensions)?;
                if point.split(' ').all(|value| value == "NaN") {
                    "EMPTY".into()
                } else {
                    format!("({point})")
                }
            }
            2 => self.points(little, dimensions)?,
            3 => {
                let rings = self.count(little)?;
                let rings = (0..rings)
                    .map(|_| self.points(little, dimensions))
                    .collect::<Result<Vec<_>, _>>()?;
                format!("({})", rings.join(", "))
            }
            _ => {
                let count = self.count(little)?;
                let mut parts = Vec::with_capacity(count as usize);
                for _ in 0..count {
                    let (_, part) = self.geometry(depth + 1)?;
                    parts.push(if base == 7 {
                        part
                    } else {
                        part.split_once(' ')
                            .map(|(_, rest)| rest.trim_start_matches(['Z', 'M', ' ']))
                            .unwrap_or_default()
                            .to_string()
                    });
                }
                format!("({})", parts.join(", "))
            }
        })
    }
}
