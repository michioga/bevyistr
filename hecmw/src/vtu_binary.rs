//! Uncompressed VTK XML raw appended arrays, as written by FrontISTR BIN_VTK.
use super::{VtuError, attr_value};

#[derive(Clone, Copy)]
enum ByteOrder {
    Little,
    Big,
}

impl ByteOrder {
    fn word(self, bytes: &[u8]) -> u64 {
        let mut word = [0; 8];
        match self {
            Self::Little => {
                word[..bytes.len()].copy_from_slice(bytes);
                u64::from_le_bytes(word)
            }
            Self::Big => {
                word[8 - bytes.len()..].copy_from_slice(bytes);
                u64::from_be_bytes(word)
            }
        }
    }
}

pub(super) struct AppendedData<'a> {
    bytes: &'a [u8],
    order: ByteOrder,
    header_width: usize,
}

pub(super) enum Value {
    Signed(i64),
    Unsigned(u64),
    Float(f64),
}

impl Value {
    pub(super) fn as_float(self) -> f64 {
        match self {
            Self::Signed(value) => value as f64,
            Self::Unsigned(value) => value as f64,
            Self::Float(value) => value,
        }
    }

    pub(super) fn as_index(self) -> Option<usize> {
        match self {
            Self::Signed(value) => value.try_into().ok(),
            Self::Unsigned(value) => value.try_into().ok(),
            Self::Float(_) => None,
        }
    }
}

#[derive(Clone, Copy)]
enum Kind {
    Signed,
    Unsigned,
    Float32,
    Float64,
}

impl AppendedData<'_> {
    pub(super) fn values(
        &self,
        header: &str,
    ) -> Result<impl Iterator<Item = Value> + '_, VtuError> {
        let offset = attr_value(header, "offset")
            .and_then(|offset| offset.parse::<usize>().ok())
            .ok_or_else(|| parse_error("Invalid appended VTK array offset"))?;
        let data = self
            .bytes
            .get(offset..)
            .ok_or_else(|| parse_error("Appended VTK array offset is outside the payload"))?;
        let (size, data) = data
            .split_at_checked(self.header_width)
            .ok_or_else(|| parse_error("Truncated appended VTK array header"))?;
        let size = usize::try_from(self.order.word(size))
            .map_err(|_| parse_error("Appended VTK array size exceeds the platform limit"))?;
        let data = data
            .get(..size)
            .ok_or_else(|| parse_error("Truncated appended VTK array payload"))?;

        let (kind, width) = match attr_value(header, "type") {
            Some("Int8") => (Kind::Signed, 1),
            Some("Int16") => (Kind::Signed, 2),
            Some("Int32") => (Kind::Signed, 4),
            Some("Int64") => (Kind::Signed, 8),
            Some("UInt8") => (Kind::Unsigned, 1),
            Some("UInt16") => (Kind::Unsigned, 2),
            Some("UInt32") => (Kind::Unsigned, 4),
            Some("UInt64") => (Kind::Unsigned, 8),
            Some("Float32") => (Kind::Float32, 4),
            Some("Float64") => (Kind::Float64, 8),
            _ => return Err(unsupported("Unsupported appended VTK array type")),
        };
        if data.len() % width != 0 {
            return Err(parse_error(
                "Appended VTK array size disagrees with its data type",
            ));
        }
        let order = self.order;
        Ok(data.chunks_exact(width).map(move |word| {
            let bits = order.word(word);
            match kind {
                Kind::Signed => {
                    let shift = (8 - width) * 8;
                    Value::Signed(((bits << shift) as i64) >> shift)
                }
                Kind::Unsigned => Value::Unsigned(bits),
                Kind::Float32 => Value::Float(f32::from_bits(bits as u32) as f64),
                Kind::Float64 => Value::Float(f64::from_bits(bits)),
            }
        }))
    }
}

pub(super) fn split_piece(bytes: &[u8]) -> Result<(&str, Option<AppendedData<'_>>), VtuError> {
    let tag = b"<AppendedData";
    let Some(start) = bytes.windows(tag.len()).position(|window| window == tag) else {
        return Ok((xml(bytes)?, None));
    };
    let source = xml(&bytes[..start])?;
    let root = source
        .split("<VTKFile")
        .nth(1)
        .and_then(|tag| tag.split('>').next())
        .ok_or_else(|| parse_error("Missing VTKFile header"))?;
    if attr_value(root, "compressor").is_some() {
        return Err(unsupported("Compressed VTK arrays are unsupported"));
    }
    let order = match attr_value(root, "byte_order") {
        Some("LittleEndian") => ByteOrder::Little,
        Some("BigEndian") => ByteOrder::Big,
        _ => {
            return Err(unsupported(
                "Raw appended VTK requires a supported byte_order",
            ));
        }
    };
    let header_width = match attr_value(root, "header_type") {
        None | Some("UInt32") => 4,
        Some("UInt64") => 8,
        _ => {
            return Err(unsupported(
                "Raw appended VTK requires a UInt32 or UInt64 header",
            ));
        }
    };

    let tail = &bytes[start..];
    let end = tail
        .iter()
        .position(|&byte| byte == b'>')
        .ok_or_else(|| parse_error("Unclosed AppendedData header"))?;
    if attr_value(xml(&tail[..end])?, "encoding") != Some("raw") {
        return Err(unsupported("Only raw AppendedData encoding is supported"));
    }
    let tail = tail[end + 1..].trim_ascii_start();
    let tail = tail
        .strip_prefix(b"_")
        .ok_or_else(|| parse_error("Missing AppendedData underscore"))?;
    let closing = b"</AppendedData>";
    let end = tail
        .windows(closing.len())
        .rposition(|window| window == closing)
        .ok_or_else(|| parse_error("Missing AppendedData closing tag"))?;
    let footer = xml(&tail[end + closing.len()..])?;
    if footer.trim() != "</VTKFile>" {
        return Err(parse_error("Invalid VTKFile footer after AppendedData"));
    }
    Ok((
        source,
        Some(AppendedData {
            bytes: &tail[..end],
            order,
            header_width,
        }),
    ))
}

fn xml(bytes: &[u8]) -> Result<&str, VtuError> {
    std::str::from_utf8(bytes).map_err(|_| parse_error("VTK XML header is not valid UTF-8"))
}

fn parse_error(message: &str) -> VtuError {
    VtuError::Parse(message.into())
}

fn unsupported(message: &str) -> VtuError {
    VtuError::UnsupportedFormat(message.into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_big_endian_float_and_keeps_integer_indices_exact() {
        let mut input = b"<VTKFile byte_order=\"BigEndian\" header_type=\"UInt64\"><AppendedData encoding=\"raw\">\n _".to_vec();
        input.extend(8_u64.to_be_bytes());
        input.extend((-1.25_f64).to_be_bytes());
        input.extend(8_u64.to_be_bytes());
        input.extend(9_007_199_254_740_993_u64.to_be_bytes());
        input.extend(b"</AppendedData>\n</VTKFile>");
        let data = split_piece(&input).unwrap().1.unwrap();
        let float = data
            .values("type=\"Float64\" offset=\"0\"")
            .unwrap()
            .next()
            .unwrap();
        assert_eq!(float.as_float(), -1.25);
        let index = data
            .values("type=\"UInt64\" offset=\"16\"")
            .unwrap()
            .next()
            .unwrap();
        assert!(matches!(index, Value::Unsigned(9_007_199_254_740_993)));
        assert_eq!(index.as_index(), 9_007_199_254_740_993_u64.try_into().ok());
    }

    #[test]
    fn rejects_invalid_offsets_lengths_and_negative_indices() {
        let mut input =
            b"<VTKFile byte_order=\"LittleEndian\"><AppendedData encoding=\"raw\">_".to_vec();
        input.extend(4_u32.to_le_bytes());
        input.extend((-1_i32).to_le_bytes());
        input.extend(5_u32.to_le_bytes());
        input.extend([0; 5]);
        input.extend(8_u32.to_le_bytes());
        input.extend([0; 4]);
        input.extend(b"</AppendedData></VTKFile>");
        let data = split_piece(&input).unwrap().1.unwrap();
        let negative = data
            .values("type=\"Int32\" offset=\"0\"")
            .unwrap()
            .next()
            .unwrap();
        assert_eq!(negative.as_index(), None);
        for offset in [8, 17, 24, usize::MAX] {
            assert!(
                data.values(&format!("type=\"Int32\" offset=\"{offset}\""))
                    .is_err()
            );
        }
    }
}
