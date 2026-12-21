use std::io::{self, Read};

pub const OUTPUT_BYTES: usize = 8_000;

pub fn read_tail(mut stream: impl Read) -> io::Result<String> {
    let mut bytes = Vec::with_capacity(2 * OUTPUT_BYTES);
    let mut block = [0; OUTPUT_BYTES];
    loop {
        let n = stream.read(&mut block)?;
        if n == 0 {
            break;
        }
        bytes.extend_from_slice(&block[..n]);
        bytes.drain(..bytes.len().saturating_sub(OUTPUT_BYTES));
    }
    let text = String::from_utf8_lossy(&bytes);
    let mut lines: Vec<_> = text.lines().rev().take(40).collect();
    lines.reverse();
    Ok(lines.join("\n"))
}

pub fn truncate_bytes(text: &str, max_bytes: usize) -> String {
    if text.len() <= max_bytes {
        return text.to_string();
    }

    let mut end = max_bytes;
    while !text.is_char_boundary(end) {
        end -= 1;
    }

    format!("{}\n\n[trimmed to {max_bytes} bytes]", &text[..end])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn truncates_on_utf8_boundary() {
        let text = "aébc";
        assert_eq!(truncate_bytes(text, 2), "a\n\n[trimmed to 2 bytes]");
    }

    #[test]
    fn keeps_the_end_of_long_lines_and_multiline_output() {
        let long = format!("{}failure", "x".repeat(OUTPUT_BYTES * 8));
        let tail = read_tail(long.as_bytes()).unwrap();
        assert_eq!(tail.len(), OUTPUT_BYTES);
        assert!(tail.ends_with("failure"));
        let lines = format!("first\n{}last\n", "a\n".repeat(39));
        assert_eq!(read_tail(lines.as_bytes()).unwrap(), lines[6..].trim_end());
    }
}
