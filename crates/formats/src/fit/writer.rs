//! The FIT byte layer: file header, definition and data messages, CRC.
//!
//! Written from the public FIT protocol description. Every message is
//! little endian and uses a normal record header. A definition is written
//! the first time a message layout appears and is kept on one of the 16
//! local message types; when all 16 are taken, the oldest is reused.

use super::EncodeError;

/// Size of the file header, which carries its own CRC.
const HEADER_SIZE: u8 = 14;
/// Protocol 1.0: nothing here needs 2.0, and every reader takes 1.0.
const PROTOCOL_VERSION: u8 = 0x10;
/// Profile 21.00. Every message and field written exists in it.
const PROFILE_VERSION: u16 = 2100;
const LOCAL_TYPES: usize = 16;

/// A field value with its FIT base type. `None` is written as the base
/// type's invalid value, which readers treat as "no value".
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) enum Value<'a> {
    Enum(u8),
    U8(Option<u8>),
    U16(Option<u16>),
    U32(Option<u32>),
    /// An array.
    U16s([Option<u16>; 5]),
    /// Written with a terminating NUL.
    Str(&'a str),
}

impl Value<'_> {
    fn base_type(self) -> u8 {
        match self {
            Self::Enum(_) => 0x00,
            Self::U8(_) => 0x02,
            Self::U16(_) | Self::U16s(_) => 0x84,
            Self::U32(_) => 0x86,
            Self::Str(_) => 0x07,
        }
    }

    fn size(self) -> usize {
        match self {
            Self::Enum(_) | Self::U8(_) => 1,
            Self::U16(_) => 2,
            Self::U32(_) => 4,
            Self::U16s(all) => 2 * all.len(),
            Self::Str(s) => s.len() + 1,
        }
    }

    fn write(self, out: &mut Vec<u8>) {
        match self {
            Self::Enum(v) => out.push(v),
            Self::U8(v) => out.push(v.unwrap_or(u8::MAX)),
            Self::U16(v) => out.extend_from_slice(&v.unwrap_or(u16::MAX).to_le_bytes()),
            Self::U32(v) => out.extend_from_slice(&v.unwrap_or(u32::MAX).to_le_bytes()),
            Self::U16s(all) => all.into_iter().for_each(|v| Self::U16(v).write(out)),
            Self::Str(s) => {
                out.extend_from_slice(s.as_bytes());
                out.push(0);
            }
        }
    }
}

/// A field of a message: its number in the FIT profile and its value.
pub(super) type Field<'a> = (u8, Value<'a>);

/// What a definition message describes: global message number and, per
/// field, its number, size and base type.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Layout {
    global: u16,
    fields: Vec<(u8, u8, u8)>,
}

/// Builds a FIT file in memory.
pub(super) struct Writer {
    out: Vec<u8>,
    /// The layout held by each local message type in use.
    locals: Vec<Layout>,
    /// The local type to reuse next once all 16 are taken.
    next_reuse: usize,
}

impl Writer {
    pub(super) fn new() -> Self {
        Self {
            out: vec![0; usize::from(HEADER_SIZE)],
            locals: Vec::new(),
            next_reuse: 0,
        }
    }

    /// Writes one data message, preceded by a definition when its layout
    /// is not on a local type yet.
    pub(super) fn message(&mut self, global: u16, fields: &[Field<'_>]) -> Result<(), EncodeError> {
        let layout = Layout {
            global,
            fields: fields
                .iter()
                .map(|&(num, value)| {
                    u8::try_from(value.size())
                        .map(|size| (num, size, value.base_type()))
                        .map_err(|_| EncodeError::TooLarge)
                })
                .collect::<Result<_, _>>()?,
        };
        let local = match self.locals.iter().position(|l| *l == layout) {
            Some(local) => local,
            None => self.define(layout)?,
        };
        // Normal header, data message: bit 6 clear, local type in bits 0-3.
        self.out.push(local_type_bits(local));
        for &(_, value) in fields {
            value.write(&mut self.out);
        }
        Ok(())
    }

    fn define(&mut self, layout: Layout) -> Result<usize, EncodeError> {
        let count = u8::try_from(layout.fields.len()).map_err(|_| EncodeError::TooLarge)?;
        let local = if self.locals.len() < LOCAL_TYPES {
            self.locals.push(layout.clone());
            self.locals.len() - 1
        } else {
            let local = self.next_reuse;
            self.next_reuse = (local + 1) % LOCAL_TYPES;
            self.locals[local] = layout.clone();
            local
        };
        // Normal header, definition message: bit 6 set.
        self.out.push(0x40 | local_type_bits(local));
        self.out.push(0); // reserved
        self.out.push(0); // architecture: little endian
        self.out.extend_from_slice(&layout.global.to_le_bytes());
        self.out.push(count);
        for (num, size, base_type) in layout.fields {
            self.out.extend_from_slice(&[num, size, base_type]);
        }
        Ok(local)
    }

    /// Fills in the file header and appends the file CRC.
    pub(super) fn finish(mut self) -> Result<Vec<u8>, EncodeError> {
        let data_size = u32::try_from(self.out.len() - usize::from(HEADER_SIZE))
            .map_err(|_| EncodeError::TooLarge)?;
        let mut header = [0; HEADER_SIZE as usize];
        header[0] = HEADER_SIZE;
        header[1] = PROTOCOL_VERSION;
        header[2..4].copy_from_slice(&PROFILE_VERSION.to_le_bytes());
        header[4..8].copy_from_slice(&data_size.to_le_bytes());
        header[8..12].copy_from_slice(b".FIT");
        let header_crc = crc16(0, &header[..12]);
        header[12..14].copy_from_slice(&header_crc.to_le_bytes());
        self.out[..header.len()].copy_from_slice(&header);
        // The file CRC covers the header and every message.
        let crc = crc16(0, &self.out);
        self.out.extend_from_slice(&crc.to_le_bytes());
        Ok(self.out)
    }
}

fn local_type_bits(local: usize) -> u8 {
    debug_assert!(local < LOCAL_TYPES);
    (local & 0x0f) as u8
}

/// The FIT checksum: CRC-16 with the reflected polynomial 0xA001 and a
/// start value of 0 (also known as CRC-16/ARC).
pub(super) fn crc16(mut crc: u16, bytes: &[u8]) -> u16 {
    for &byte in bytes {
        crc ^= u16::from(byte);
        for _ in 0..8 {
            crc = if crc & 1 == 1 {
                (crc >> 1) ^ 0xA001
            } else {
                crc >> 1
            };
        }
    }
    crc
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn crc_matches_check_value() {
        // The standard check input for CRC-16/ARC.
        assert_eq!(crc16(0, b"123456789"), 0xBB3D);
        assert_eq!(crc16(0, b""), 0);
    }

    #[test]
    fn crc_over_data_and_its_crc_is_zero() {
        let data = b"Take a Pull";
        let crc = crc16(0, data);
        let mut with_crc = data.to_vec();
        with_crc.extend_from_slice(&crc.to_le_bytes());
        assert_eq!(crc16(0, &with_crc), 0);
    }

    #[test]
    fn empty_file_has_header_and_crc() {
        let bytes = Writer::new().finish().unwrap();
        assert_eq!(bytes.len(), 16);
        assert_eq!(bytes[0], 14);
        assert_eq!(bytes[1], 0x10);
        assert_eq!(u16::from_le_bytes([bytes[2], bytes[3]]), 2100);
        assert_eq!(&bytes[4..8], &[0, 0, 0, 0]);
        assert_eq!(&bytes[8..12], b".FIT");
        assert_eq!(crc16(0, &bytes[..14]), 0);
        assert_eq!(crc16(0, &bytes), 0);
    }

    #[test]
    fn definition_is_written_once_per_layout() {
        let mut w = Writer::new();
        w.message(
            20,
            &[(253, Value::U32(Some(1))), (7, Value::U16(Some(200)))],
        )
        .unwrap();
        w.message(20, &[(253, Value::U32(Some(2))), (7, Value::U16(None))])
            .unwrap();
        let bytes = w.finish().unwrap();
        let body = &bytes[14..bytes.len() - 2];
        #[rustfmt::skip]
        let expected = [
            // definition, local type 0: record, two fields
            0x40, 0, 0, 20, 0, 2, 253, 4, 0x86, 7, 2, 0x84,
            // data
            0x00, 1, 0, 0, 0, 200, 0,
            0x00, 2, 0, 0, 0, 0xff, 0xff,
        ];
        assert_eq!(body, expected);
    }

    #[test]
    fn local_types_are_reused_after_sixteen_layouts() {
        let mut w = Writer::new();
        for global in 0..17 {
            w.message(global, &[(0, Value::Enum(1))]).unwrap();
        }
        // The 17th layout takes local type 0 back.
        assert_eq!(w.locals[0].global, 16);
        assert_eq!(w.locals[1].global, 1);
        let bytes = w.finish().unwrap();
        let body = &bytes[14..bytes.len() - 2];
        // Each message: 9-byte definition and 2-byte data.
        let last = &body[16 * 11..];
        assert_eq!(last, [0x40, 0, 0, 16, 0, 1, 0, 1, 0, 0x00, 1]);
    }

    #[test]
    fn strings_end_with_nul() {
        let mut w = Writer::new();
        w.message(0, &[(8, Value::Str("ab"))]).unwrap();
        let bytes = w.finish().unwrap();
        let body = &bytes[14..bytes.len() - 2];
        assert_eq!(body, [0x40, 0, 0, 0, 0, 1, 8, 3, 0x07, 0x00, b'a', b'b', 0]);
    }
}
