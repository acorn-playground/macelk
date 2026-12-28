//! Apple's LZ4 container (what NSData's `.lz4` writes: "bv41" compressed and "bv4-" stored blocks, ending "bv4$").

/// Compresses `data` in Apple's container: independent blocks of up to 64K, each LZ4 (greedy, with a hash of the last
/// place each four bytes were seen), or stored if that's no smaller.
pub fn compress(data: &[u8]) -> Vec<u8> {
    let mut output = Vec::with_capacity(data.len() / 2 + 64);
    for chunk in data.chunks(65536) {
        let block = encode_block(chunk);
        let size = (chunk.len() as u32).to_le_bytes();
        if block.len() < chunk.len() {
            output.extend_from_slice(b"bv41");
            output.extend_from_slice(&size);
            output.extend_from_slice(&(block.len() as u32).to_le_bytes());
            output.extend_from_slice(&block);
        } else {
            output.extend_from_slice(b"bv4-");
            output.extend_from_slice(&size);
            output.extend_from_slice(chunk);
        }
    }
    output.extend_from_slice(b"bv4$");
    output
}

fn append_length(output: &mut Vec<u8>, mut length: usize) {
    while length >= 255 {
        output.push(255);
        length -= 255;
    }
    output.push(length as u8);
}

fn append_literals(output: &mut Vec<u8>, literals: &[u8], match_code: usize) {
    output.push((literals.len().min(15) << 4 | match_code.min(15)) as u8);
    if literals.len() >= 15 {
        append_length(output, literals.len() - 15);
    }
    output.extend_from_slice(literals);
}

/// One LZ4 block of `source`, its matches within it.
fn encode_block(source: &[u8]) -> Vec<u8> {
    let n = source.len();
    let mut output = Vec::with_capacity(n / 2 + 16);
    let mut table = vec![usize::MAX; 1 << 14];
    let word = |i: usize| u32::from_le_bytes([source[i], source[i + 1], source[i + 2], source[i + 3]]);
    let mut anchor = 0;
    let mut i = 0;
    // The last match starts 12 bytes from the end at the latest, and the last 5 bytes are literals (LZ4's block format).
    while i + 12 < n {
        let value = word(i);
        let hash = (value.wrapping_mul(2_654_435_761) >> 18) as usize;
        let candidate = std::mem::replace(&mut table[hash], i);
        if candidate == usize::MAX || i - candidate > 65535 || word(candidate) != value {
            i += 1;
            continue;
        }
        let mut length = 4;
        while i + length < n - 5 && source[candidate + length] == source[i + length] {
            length += 1;
        }
        append_literals(&mut output, &source[anchor..i], length - 4);
        output.extend_from_slice(&((i - candidate) as u16).to_le_bytes());
        if length - 4 >= 15 {
            append_length(&mut output, length - 4 - 15);
        }
        i += length;
        anchor = i;
    }
    // The last literals, with no match.
    append_literals(&mut output, &source[anchor..], 0);
    output
}

pub fn decompress(mut data: &[u8]) -> Option<Vec<u8>> {
    fn size(data: &mut &[u8]) -> Option<usize> {
        Some(u32::from_le_bytes(*data.split_off(..4)?.first_chunk()?) as usize)
    }
    let mut output = Vec::new();
    loop {
        match data.split_off(..4)? {
            b"bv4$" => return Some(output),
            b"bv4-" => {
                let size = size(&mut data)?;
                output.extend_from_slice(data.split_off(..size)?);
            }
            b"bv41" => {
                let raw = size(&mut data)?;
                let size = size(&mut data)?;
                let expected = output.len() + raw;
                decode_block(data.split_off(..size)?, &mut output)?;
                if output.len() != expected {
                    return None;
                }
            }
            _ => return None,
        }
    }
}

/// One LZ4 block (https://github.com/lz4/lz4/blob/dev/doc/lz4_Block_format.md), whose matches may reach back into earlier
/// blocks' output.
fn decode_block(mut input: &[u8], output: &mut Vec<u8>) -> Option<()> {
    fn length(input: &mut &[u8], nibble: u8) -> Option<usize> {
        let mut n = nibble as usize;
        if n == 15 {
            loop {
                let byte = *input.split_off_first()?;
                n += byte as usize;
                if byte != 255 {
                    break;
                }
            }
        }
        Some(n)
    }
    while let Some(&token) = input.split_off_first() {
        let literals = length(&mut input, token >> 4)?;
        output.extend_from_slice(input.split_off(..literals)?);
        // The last sequence has no match.
        if input.is_empty() {
            return Some(());
        }
        let offset = u16::from_le_bytes(*input.split_off(..2)?.first_chunk()?) as usize;
        let match_length = length(&mut input, token & 15)?;
        if offset == 0 || offset > output.len() {
            return None;
        }
        let start = output.len() - offset;
        for i in 0..match_length + 4 {
            output.push(output[start + i]);
        }
    }
    Some(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trips() {
        let mixed: Vec<u8> = (0..200_000u32)
            .map(|i| if i % 3000 < 2000 { (i / 700) as u8 } else { ((i as u64 * i as u64) >> 7) as u8 })
            .collect();
        for data in [&[][..], &[1, 2, 3], &[7; 70_000], &mixed] {
            let compressed = compress(data);
            assert_eq!(decompress(&compressed).as_deref(), Some(data));
        }
        assert!(compress(&[7; 70_000]).len() < 1000);
        assert_eq!(decompress(b"bv41\xFF\xFF\xFF\xFF\x01\0\0\0"), None);
        assert_eq!(decompress(b"nope"), None);
    }
}
