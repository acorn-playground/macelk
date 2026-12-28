//! Text as Foundation shows it, for the few places the core writes for people.

use std::cmp::Ordering;

/// A size as ByteCountFormatter's binary style has it: "Zero KB", "1,023 bytes", "200 KB", "1.4 MB".
pub fn byte_count(bytes: u64) -> String {
    match bytes {
        0 => "Zero KB".to_string(),
        1 => "1 byte".to_string(),
        2..1024 => format!("{} bytes", grouped(bytes)),
        _ => {
            // Whole KB, MB to a tenth and GB to a hundredth, without trailing zeros.
            let units = [("KB", 1u64 << 10, 1u64), ("MB", 1 << 20, 10), ("GB", 1 << 30, 100)];
            for (n, (unit, size, scale)) in units.into_iter().enumerate() {
                let scaled = (bytes as f64 * scale as f64 / size as f64).round() as u64;
                if scaled < 1024 * scale || n == 2 {
                    let mut text = grouped(scaled / scale);
                    if !scaled.is_multiple_of(scale) {
                        let digits = scale.ilog10() as usize;
                        text += format!(".{:0digits$}", scaled % scale).trim_end_matches('0');
                    }
                    return format!("{text} {unit}");
                }
            }
            unreachable!()
        }
    }
}

fn grouped(n: u64) -> String {
    let digits = n.to_string();
    let mut text = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            text.push(',');
        }
        text.push(c);
    }
    text
}

/// Names in the order Finder lists them (localizedStandardCompare's, for ASCII): punctuation, then numbers by value,
/// then letters whatever their case.
pub fn finder_order(a: &str, b: &str) -> Ordering {
    let (x, y) = (sort_key(a), sort_key(b));
    // With nothing else between them: lower case first, and fewer leading zeros.
    x.cmp(&y).then_with(|| a.len().cmp(&b.len())).then_with(|| b.cmp(a))
}

#[derive(PartialEq, Eq, PartialOrd, Ord)]
enum SortUnit {
    Punctuation(usize),
    Number(u128),
    Letter(char),
}

fn sort_key(text: &str) -> Vec<SortUnit> {
    const PUNCTUATION: &str = " _-,;:!?.'\"()[]{}@*/\\&#%`^+<=>|~$";
    let mut key = Vec::new();
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if let Some(mut number) = c.to_digit(10).map(u128::from) {
            while let Some(digit) = chars.peek().and_then(|c| c.to_digit(10)) {
                number = number.saturating_mul(10).saturating_add(digit as u128);
                chars.next();
            }
            key.push(SortUnit::Number(number));
        } else if let Some(i) = PUNCTUATION.find(c) {
            key.push(SortUnit::Punctuation(i));
        } else {
            key.extend(c.to_lowercase().map(SortUnit::Letter));
        }
    }
    key
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn byte_counts_read_as_foundation_writes_them() {
        for (bytes, text) in [
            (0, "Zero KB"),
            (1, "1 byte"),
            (2, "2 bytes"),
            (1023, "1,023 bytes"),
            (1024, "1 KB"),
            (1535, "1 KB"),
            (1536, "2 KB"),
            (2560, "3 KB"),
            (204_800, "200 KB"),
            (1_047_552, "1,023 KB"),
            (1_048_575, "1 MB"),
            (1_153_434, "1.1 MB"),
            (1_500_000, "1.4 MB"),
            (10_500_000, "10 MB"),
            (1_500_000_000, "1.4 GB"),
        ] {
            assert_eq!(byte_count(bytes), text);
        }
    }

    #[test]
    fn names_sort_as_finder_lists_them() {
        use Ordering::*;
        for (a, b, order) in [
            ("a10", "a9", Greater),
            ("a-b", "ab", Less),
            ("A", "a", Greater),
            ("a01", "a1", Greater),
            ("a!1", "a1", Less),
            ("AB", "a_b", Greater),
            ("file", "file2", Less),
            ("a1b", "a01c", Less),
            ("a-2", "a-10", Less),
            ("a.5", "a.25", Less),
            ("a_", "aa", Less),
        ] {
            assert_eq!(finder_order(a, b), order, "{a} and {b}");
        }
    }
}
