//! NumPy's `.npy` format, version 1.0, for little-endian `f32` arrays: a text
//! header and the raw values, so the encoder needs no image crate on this side.

use std::fs::File;
use std::io::{self, BufWriter, Write};
use std::path::Path;

/// The magic, version and header length before the header text.
const PREFIX: usize = 10;

fn header(shape: &[usize]) -> Vec<u8> {
    // A trailing comma makes Python read a one-dimensional shape as a tuple.
    let sizes: String = shape.iter().map(|n| format!("{n}, ")).collect();
    let mut text = format!("{{'descr': '<f4', 'fortran_order': False, 'shape': ({sizes}), }}");
    // Spaces and a newline end it on a multiple of 64 bytes.
    let length = (PREFIX + text.len() + 1).next_multiple_of(64) - PREFIX;
    text.push_str(&" ".repeat(length - 1 - text.len()));
    text.push('\n');
    let mut bytes = b"\x93NUMPY\x01\x00".to_vec();
    bytes.extend((length as u16).to_le_bytes());
    bytes.extend(text.into_bytes());
    bytes
}

/// Writes `data`, row-major, as an array of `shape`.
pub fn write(path: &Path, shape: &[usize], data: &[f32]) -> io::Result<()> {
    assert_eq!(shape.iter().product::<usize>(), data.len());
    let mut file = BufWriter::new(File::create(path)?);
    file.write_all(&header(shape))?;
    for value in data {
        file.write_all(&value.to_le_bytes())?;
    }
    file.flush()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_header_names_the_shape_and_ends_on_a_64_byte_line() {
        let bytes = header(&[2048, 2048, 3]);
        assert_eq!(bytes.len(), 128);
        assert_eq!(&bytes[..8], b"\x93NUMPY\x01\x00");
        assert_eq!(u16::from_le_bytes([bytes[8], bytes[9]]) as usize, 118);
        let text = std::str::from_utf8(&bytes[PREFIX..]).expect("an ASCII header");
        assert!(
            text.starts_with(
                "{'descr': '<f4', 'fortran_order': False, 'shape': (2048, 2048, 3, ), }"
            )
        );
        assert!(text.ends_with('\n'));
    }
}
