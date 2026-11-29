//! Encoding of user-owned marker files. Keep the BOM outside the parsed text so
//! it also survives removal of a marker at the very start of a profile.

use std::io::{self, ErrorKind};

pub(crate) enum HostEncoding {
    Utf8,
    Utf8Bom,
    Utf16Le,
    Utf16Be,
}

impl HostEncoding {
    pub(crate) fn decode(bytes: &[u8]) -> io::Result<(Self, String)> {
        let (encoding, bytes) = if let Some(rest) = bytes.strip_prefix(b"\xff\xfe") {
            (Self::Utf16Le, rest)
        } else if let Some(rest) = bytes.strip_prefix(b"\xfe\xff") {
            (Self::Utf16Be, rest)
        } else if let Some(rest) = bytes.strip_prefix(b"\xef\xbb\xbf") {
            (Self::Utf8Bom, rest)
        } else if bytes.contains(&0) {
            // BOM-less UTF-16 can pass UTF-8 validation. Appending UTF-8 to it
            // would leave a mixed-encoding script that the host cannot load.
            return Err(io::Error::new(
                ErrorKind::InvalidData,
                "profile contains NUL bytes without a BOM; save it as UTF-8 or UTF-16 with a BOM",
            ));
        } else {
            (Self::Utf8, bytes)
        };
        let text = match encoding {
            Self::Utf8 | Self::Utf8Bom => std::str::from_utf8(bytes)
                .map_err(|error| io::Error::new(ErrorKind::InvalidData, error))?
                .to_owned(),
            Self::Utf16Le | Self::Utf16Be => {
                let pairs = bytes.chunks_exact(2);
                if !pairs.remainder().is_empty() {
                    return Err(io::Error::new(
                        ErrorKind::InvalidData,
                        "truncated UTF-16 code unit",
                    ));
                }
                let units = pairs.map(|pair| {
                    if matches!(encoding, Self::Utf16Le) {
                        u16::from_le_bytes([pair[0], pair[1]])
                    } else {
                        u16::from_be_bytes([pair[0], pair[1]])
                    }
                });
                char::decode_utf16(units)
                    .collect::<Result<String, _>>()
                    .map_err(|error| {
                        io::Error::new(ErrorKind::InvalidData, format!("invalid UTF-16: {error}"))
                    })?
            }
        };
        Ok((encoding, text))
    }

    pub(crate) fn encode(&self, text: &str) -> Vec<u8> {
        match self {
            Self::Utf8 => text.as_bytes().to_vec(),
            Self::Utf8Bom => [b"\xef\xbb\xbf", text.as_bytes()].concat(),
            Self::Utf16Le => b"\xff\xfe"
                .iter()
                .copied()
                .chain(text.encode_utf16().flat_map(u16::to_le_bytes))
                .collect(),
            Self::Utf16Be => b"\xfe\xff"
                .iter()
                .copied()
                .chain(text.encode_utf16().flat_map(u16::to_be_bytes))
                .collect(),
        }
    }
}
