//! Raw deflate (RFC 1951) decoding, and gzip's and zlib's wrappers around it. Its canonical Huffman decoding follows Mark
//! Adler's puff, zlib's reference inflater.

/// The data in the deflate stream at the start of `input`, and how many bytes of `input` the stream took; None if it's
/// malformed or truncated.
pub fn inflate(input: &[u8]) -> Option<(Vec<u8>, usize)> {
    let mut reader = BitReader { bytes: input, position: 0, buffer: 0, count: 0 };
    let mut output = Vec::new();
    loop {
        let last = reader.bits(1)?;
        match reader.bits(2)? {
            0 => {
                reader.align_to_byte();
                let len = reader.bits(16)?;
                let nlen = reader.bits(16)?;
                if len != !nlen & 0xFFFF {
                    return None;
                }
                output.extend_from_slice(reader.bytes(len)?);
            }
            1 => {
                let literals: Vec<usize> = (0..288)
                    .map(|i| {
                        if i < 144 {
                            8
                        } else if i < 256 {
                            9
                        } else if i < 280 {
                            7
                        } else {
                            8
                        }
                    })
                    .collect();
                reader.codes(&Huffman::new(&literals)?, &Huffman::new(&[5; 30])?, &mut output)?;
            }
            2 => {
                let (literals, distances) = reader.dynamic_tables()?;
                reader.codes(&literals, &distances, &mut output)?;
            }
            _ => return None,
        }
        if last == 1 {
            return Some((output, reader.position));
        }
    }
}

/// Canonical Huffman decoding table: symbols by code length.
struct Huffman {
    counts: [usize; 16],
    symbols: Vec<usize>,
}

impl Huffman {
    fn new(lengths: &[usize]) -> Option<Self> {
        let mut counts = [0; 16];
        for &length in lengths {
            counts[length] += 1;
        }
        counts[0] = 0;
        // Over-subscribed code sets are invalid; incomplete ones are allowed (a single distance code, say).
        let mut left = 1;
        for count in &counts[1..] {
            left = (left << 1) - *count as i32;
            if left < 0 {
                return None;
            }
        }
        let mut offsets = [0; 16];
        for length in 1..15 {
            offsets[length + 1] = offsets[length] + counts[length];
        }
        let mut symbols = vec![0; lengths.len()];
        for (symbol, &length) in lengths.iter().enumerate().filter(|(_, length)| **length != 0) {
            symbols[offsets[length]] = symbol;
            offsets[length] += 1;
        }
        Some(Huffman { counts, symbols })
    }
}

#[rustfmt::skip]
const LENGTH_BASE: [usize; 29] = [3, 4, 5, 6, 7, 8, 9, 10, 11, 13, 15, 17, 19, 23, 27, 31,
                                  35, 43, 51, 59, 67, 83, 99, 115, 131, 163, 195, 227, 258];
#[rustfmt::skip]
const LENGTH_EXTRA: [u32; 29] = [0, 0, 0, 0, 0, 0, 0, 0, 1, 1, 1, 1, 2, 2, 2, 2,
                                 3, 3, 3, 3, 4, 4, 4, 4, 5, 5, 5, 5, 0];
#[rustfmt::skip]
const DISTANCE_BASE: [usize; 30] = [1, 2, 3, 4, 5, 7, 9, 13, 17, 25, 33, 49, 65, 97, 129, 193,
                                    257, 385, 513, 769, 1025, 1537, 2049, 3073, 4097, 6145, 8193, 12289, 16385, 24577];
#[rustfmt::skip]
const DISTANCE_EXTRA: [u32; 30] = [0, 0, 0, 0, 1, 1, 2, 2, 3, 3, 4, 4, 5, 5, 6, 6,
                                   7, 7, 8, 8, 9, 9, 10, 10, 11, 11, 12, 12, 13, 13];
const CODE_LENGTH_ORDER: [usize; 19] = [16, 17, 18, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1, 15];

struct BitReader<'a> {
    bytes: &'a [u8],
    /// Whole bytes consumed so far (a partly used byte counts).
    position: usize,
    buffer: usize,
    count: u32,
}

impl<'a> BitReader<'a> {
    fn bits(&mut self, n: u32) -> Option<usize> {
        while self.count < n {
            self.buffer |= (*self.bytes.get(self.position)? as usize) << self.count;
            self.position += 1;
            self.count += 8;
        }
        let value = self.buffer & ((1 << n) - 1);
        self.buffer >>= n;
        self.count -= n;
        Some(value)
    }

    fn align_to_byte(&mut self) {
        self.buffer = 0;
        self.count = 0;
    }

    fn bytes(&mut self, n: usize) -> Option<&'a [u8]> {
        let bytes = self.bytes[self.position..].get(..n)?;
        self.position += n;
        Some(bytes)
    }

    fn decode(&mut self, table: &Huffman) -> Option<usize> {
        let (mut code, mut first, mut index) = (0, 0, 0);
        for count in &table.counts[1..] {
            code |= self.bits(1)?;
            if code < first + count {
                return Some(table.symbols[index + code - first]);
            }
            index += count;
            first = (first + count) << 1;
            code <<= 1;
        }
        None
    }

    fn dynamic_tables(&mut self) -> Option<(Huffman, Huffman)> {
        let literal_count = self.bits(5)? + 257;
        let distance_count = self.bits(5)? + 1;
        let code_length_count = self.bits(4)? + 4;
        let mut code_lengths = [0; 19];
        for &i in &CODE_LENGTH_ORDER[..code_length_count] {
            code_lengths[i] = self.bits(3)?;
        }
        let length_code = Huffman::new(&code_lengths)?;
        let total = literal_count + distance_count;
        let mut lengths = Vec::with_capacity(total);
        while lengths.len() < total {
            let (value, count) = match self.decode(&length_code)? {
                symbol @ 0..16 => (symbol, 1),
                16 => (*lengths.last()?, 3 + self.bits(2)?),
                17 => (0, 3 + self.bits(3)?),
                _ => (0, 11 + self.bits(7)?),
            };
            lengths.resize(lengths.len() + count, value);
        }
        if lengths.len() != total || lengths[256] == 0 {
            return None;
        }
        Some((Huffman::new(&lengths[..literal_count])?, Huffman::new(&lengths[literal_count..])?))
    }

    fn codes(&mut self, literals: &Huffman, distances: &Huffman, output: &mut Vec<u8>) -> Option<()> {
        loop {
            match self.decode(literals)? {
                symbol @ 0..256 => output.push(symbol as u8),
                256 => return Some(()),
                symbol => {
                    let l = symbol - 257;
                    let length = LENGTH_BASE.get(l)? + self.bits(LENGTH_EXTRA[l])?;
                    let d = self.decode(distances)?;
                    let distance = DISTANCE_BASE.get(d)? + self.bits(DISTANCE_EXTRA[d])?;
                    let start = output.len().checked_sub(distance)?;
                    for i in 0..length {
                        output.push(output[start + i]);
                    }
                }
            }
        }
    }
}

// gzip and zlib

/// gzip (RFC 1952).
pub fn is_gzip(bytes: &[u8]) -> bool {
    bytes.starts_with(&[0x1F, 0x8B])
}

/// A gzip file's contents: every member's, if they're concatenated. None if it's malformed.
pub fn gunzip(bytes: &[u8]) -> Option<Vec<u8>> {
    let mut output = Vec::new();
    let mut i = 0;
    // Members follow one another; anything else after the first (zero padding, say) is ignored.
    while i == 0 || is_gzip(&bytes[i..]) {
        if bytes.len() - i < 18 || bytes[i + 2] != 8 {
            return None;
        }
        let flags = bytes[i + 3];
        let mut p = i + 10;
        if flags & 0x04 != 0 {
            p += 2 + u16::from_le_bytes(*bytes.get(p..)?.first_chunk()?) as usize;
        }
        for flag in [0x08, 0x10] {
            if flags & flag != 0 {
                // Name, comment: zero terminated.
                p += bytes.get(p..)?.iter().position(|b| *b == 0)? + 1;
            }
        }
        if flags & 0x02 != 0 {
            p += 2;
        }
        let (member, used) = inflate(bytes.get(p..)?)?;
        p += used;
        // The trailer: the member's CRC and size.
        let trailer = [crc32(&member).to_le_bytes(), (member.len() as u32).to_le_bytes()].concat();
        if !bytes[p..].starts_with(&trailer) {
            return None;
        }
        output.extend(member);
        i = p + 8;
    }
    Some(output)
}

/// A zlib (RFC 1950) stream's contents (the Adler-32 isn't checked).
pub fn decompress_zlib(bytes: &[u8]) -> Option<Vec<u8>> {
    let &[cmf, flg, ref stream @ ..] = bytes else { return None };
    if cmf & 0x0F != 8 || u16::from_be_bytes([cmf, flg]) % 31 != 0 || flg & 0x20 != 0 {
        return None;
    }
    Some(inflate(stream)?.0)
}

pub fn crc32(bytes: &[u8]) -> u32 {
    const TABLE: [u32; 256] = {
        let mut table = [0; 256];
        let mut n = 0;
        while n < 256 {
            let mut c = n as u32;
            let mut bit = 0;
            while bit < 8 {
                c = if c & 1 != 0 { 0xEDB8_8320 ^ c >> 1 } else { c >> 1 };
                bit += 1;
            }
            table[n] = c;
            n += 1;
        }
        table
    };
    !bytes.iter().fold(0xFFFF_FFFF, |crc, &byte| TABLE[(crc as u8 ^ byte) as usize] ^ crc >> 8)
}
