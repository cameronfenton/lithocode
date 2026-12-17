//! Split a replacement at unchanged lines. Large inputs keep one approval.
use std::ops::Range;

pub(crate) struct Hunk {
    pub old: Range<usize>,
    pub new: Range<usize>,
    pub line: usize,
}

pub(crate) fn hunks(before: &str, after: &str) -> Vec<Hunk> {
    let left = before.split_inclusive('\n').take(1001).collect::<Vec<_>>();
    let right = after.split_inclusive('\n').take(1001).collect::<Vec<_>>();
    let (n, m) = (left.len(), right.len());
    if n > 1000 || m > 1000 || n * m > 250_000 {
        return vec![];
    }
    let mut lengths = vec![vec![0u16; m + 1]; n + 1];
    for i in (0..n).rev() {
        for j in (0..m).rev() {
            lengths[i][j] = if left[i] == right[j] {
                1 + lengths[i + 1][j + 1]
            } else {
                lengths[i + 1][j].max(lengths[i][j + 1])
            };
        }
    }
    let (mut i, mut j, mut a, mut b) = (0, 0, 0, 0);
    let mut result = vec![];
    while i < n || j < m {
        if i < n && j < m && left[i] == right[j] {
            a += left[i].len();
            b += right[j].len();
            i += 1;
            j += 1;
            continue;
        }
        let (start, end, line) = (a, b, i);
        while (i < n || j < m) && !(i < n && j < m && left[i] == right[j]) {
            if j == m || (i < n && lengths[i + 1][j] >= lengths[i][j + 1]) {
                a += left[i].len();
                i += 1;
            } else {
                b += right[j].len();
                j += 1;
            }
        }
        result.push(Hunk {
            old: start..a,
            new: end..b,
            line,
        });
        if result.len() > 24 {
            return vec![];
        }
    }
    result
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn separated_deletion_and_insertion_preserve_byte_offsets() {
        let before = "\u{754c}\r\nkeep\r\n";
        let after = "keep\r\nnew";
        let changes = hunks(before, after);
        assert_eq!(changes.len(), 2);
        assert_eq!(&before[changes[0].old.clone()], "\u{754c}\r\n");
        assert_eq!(&after[changes[1].new.clone()], "new");
        assert!(hunks(&"a\n".repeat(1200), "b").is_empty());
    }
}
