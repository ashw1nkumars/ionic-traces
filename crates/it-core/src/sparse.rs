//! Compressed sparse column storage with a fixed pattern.

use crate::scalar::Scalar;
use std::collections::BTreeSet;

/// Collects the nonzero positions of a matrix before its storage exists.
#[derive(Default)]
pub struct PatternBuilder {
    entries: BTreeSet<(usize, usize)>,
}

impl PatternBuilder {
    pub fn add(&mut self, row: usize, col: usize) {
        self.entries.insert((col, row));
    }

    /// Builds the pattern for an `n` by `n` matrix. The diagonal is always
    /// present so every unknown has a pivot candidate.
    pub fn build(mut self, n: usize) -> Pattern {
        for i in 0..n {
            self.entries.insert((i, i));
        }
        let mut col_ptr = vec![0; n + 1];
        let mut row_idx = Vec::with_capacity(self.entries.len());
        for &(c, r) in &self.entries {
            col_ptr[c + 1] += 1;
            row_idx.push(r);
        }
        for c in 0..n {
            col_ptr[c + 1] += col_ptr[c];
        }
        Pattern {
            n,
            col_ptr,
            row_idx,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Pattern {
    pub n: usize,
    pub col_ptr: Vec<usize>,
    pub row_idx: Vec<usize>,
}

impl Pattern {
    pub fn nnz(&self) -> usize {
        self.row_idx.len()
    }

    /// Index of entry `(row, col)` in the value array.
    pub fn slot(&self, row: usize, col: usize) -> Option<usize> {
        let range = self.col_ptr[col]..self.col_ptr[col + 1];
        self.row_idx[range.clone()]
            .binary_search(&row)
            .ok()
            .map(|k| range.start + k)
    }
}

#[derive(Clone, Debug)]
pub struct SparseMatrix<T> {
    pub pattern: Pattern,
    pub vals: Vec<T>,
}

impl<T: Scalar> SparseMatrix<T> {
    pub fn new(pattern: &Pattern) -> Self {
        SparseMatrix {
            vals: vec![T::zero(); pattern.nnz()],
            pattern: pattern.clone(),
        }
    }

    /// Builds from `(row, col, value)` triplets; duplicates are summed.
    pub fn from_triplets(n: usize, triplets: &[(usize, usize, T)]) -> Self {
        let mut pb = PatternBuilder::default();
        for &(r, c, _) in triplets {
            pb.add(r, c);
        }
        let mut m = SparseMatrix::new(&pb.build(n));
        for &(r, c, v) in triplets {
            let s = m.pattern.slot(r, c).expect("slot exists");
            m.vals[s] += v;
        }
        m
    }

    pub fn n(&self) -> usize {
        self.pattern.n
    }

    pub fn clear(&mut self) {
        self.vals.fill(T::zero());
    }

    pub fn get(&self, row: usize, col: usize) -> T {
        self.pattern
            .slot(row, col)
            .map_or_else(T::zero, |s| self.vals[s])
    }

    /// `y = A x`.
    pub fn mul_vec(&self, x: &[T], y: &mut [T]) {
        y.fill(T::zero());
        let p = &self.pattern;
        for c in 0..p.n {
            for k in p.col_ptr[c]..p.col_ptr[c + 1] {
                y[p.row_idx[k]] += self.vals[k] * x[c];
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn triplets_sum_and_lookup() {
        let m = SparseMatrix::from_triplets(3, &[(0, 0, 1.0), (0, 0, 2.0), (2, 1, 5.0)]);
        assert_eq!(m.get(0, 0), 3.0);
        assert_eq!(m.get(2, 1), 5.0);
        assert_eq!(m.get(1, 2), 0.0);
        assert!(m.pattern.slot(1, 1).is_some(), "diagonal is always stored");
        let mut y = [0.0; 3];
        m.mul_vec(&[1.0, 1.0, 1.0], &mut y);
        assert_eq!(y, [3.0, 0.0, 5.0]);
    }
}
