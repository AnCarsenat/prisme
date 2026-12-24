//! Columns to and from CSV text: a header of column names (`D1,D2` or `C1,C2`), then one line per
//! row, an empty field where a column is shorter. Reading takes the names in the header (any
//! letter followed by the column's digit) or, without a header, the columns in order; `;` works
//! as the separator too.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use crate::COLS;

/// The name of column `i` (0..10) with `letter`: D1..D9 then D0, as on HP OS.
pub fn name(letter: char, i: usize) -> String {
    format!("{letter}{}", (i + 1) % 10)
}

/// The columns as CSV, up to the last one with data; "" when every column is empty.
pub fn write(cols: &[Vec<f64>], letter: char) -> String {
    let used = cols.iter().rposition(|c| !c.is_empty()).map_or(0, |i| i + 1);
    if used == 0 {
        return String::new();
    }
    let mut s: String = (0..used).map(|i| name(letter, i)).collect::<Vec<_>>().join(",");
    s.push('\n');
    let rows = cols.iter().map(Vec::len).max().unwrap_or(0);
    for r in 0..rows {
        let line: Vec<String> =
            cols[..used].iter().map(|c| c.get(r).map_or(String::new(), |v| format!("{v}"))).collect();
        s += &line.join(",");
        s.push('\n');
    }
    s
}

/// Columns read from CSV text: always [`COLS`] of them.
pub fn read(text: &str) -> Result<Vec<Vec<f64>>, String> {
    let mut cols: Vec<Vec<f64>> = (0..COLS).map(|_| Vec::new()).collect();
    let sep = if text.contains(',') { ',' } else { ';' };
    let mut lines = text.lines().map(str::trim).filter(|l| !l.is_empty()).peekable();
    let first: Vec<&str> = match lines.peek() {
        Some(l) => l.split(sep).map(str::trim).collect(),
        None => return Ok(cols),
    };
    let header = first.iter().any(|f| !f.is_empty() && f.parse::<f64>().is_err());
    let map: Vec<Option<usize>> = if header {
        lines.next();
        first
            .iter()
            .map(|f| {
                let d = f.chars().last()?.to_digit(10)? as usize;
                Some((d + COLS - 1) % COLS)
            })
            .collect()
    } else {
        (0..first.len()).map(|i| (i < COLS).then_some(i)).collect()
    };
    for (n, line) in lines.enumerate() {
        for (i, field) in line.split(sep).map(str::trim).enumerate() {
            let Some(Some(c)) = map.get(i) else { continue };
            if field.is_empty() {
                continue;
            }
            let v: f64 =
                field.parse().map_err(|_| format!("Line {}: {field:?} is not a number", n + 1 + header as usize))?;
            cols[*c].push(v);
        }
    }
    Ok(cols)
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec;

    #[test]
    fn round_trip() {
        let mut cols: Vec<Vec<f64>> = (0..COLS).map(|_| Vec::new()).collect();
        cols[0] = vec![1.0, 2.5, -3.0];
        cols[2] = vec![0.1];
        let s = write(&cols, 'D');
        assert_eq!(s, "D1,D2,D3\n1,,0.1\n2.5,,\n-3,,\n");
        assert_eq!(read(&s).unwrap(), cols);
        assert_eq!(write(&(0..COLS).map(|_| Vec::new()).collect::<Vec<_>>(), 'C'), "");
    }

    #[test]
    fn reads_without_a_header_and_with_names_out_of_order() {
        let c = read("1;2\n3;4\n").unwrap();
        assert_eq!((c[0].clone(), c[1].clone()), (vec![1.0, 3.0], vec![2.0, 4.0]));
        let c = read("C0,C2\n5,6\n").unwrap();
        assert_eq!((c[9].clone(), c[1].clone()), (vec![5.0], vec![6.0]));
        assert!(read("D1\nx\n").is_err());
    }
}
