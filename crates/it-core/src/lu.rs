//! Sparse LU factorization with Markowitz ordering.
//!
//! The first factorization picks pivots by Markowitz cost among entries that
//! pass a threshold test against their column maximum, and records the
//! elimination as a replayable program. Later factorizations of a matrix with
//! the same pattern only replay that program on new values (numeric refactor)
//! and fall back to a full re-pivot when a pivot becomes too small.

use crate::scalar::Scalar;
use crate::sparse::SparseMatrix;
use std::fmt;

/// Threshold for choosing pivots in a full factorization.
const PIVOT_THRESHOLD: f64 = 0.1;
/// A refactor is accepted while each pivot is at least this fraction of the
/// largest candidate in its column.
const REFACTOR_THRESHOLD: f64 = 1e-3;
const TINY: f64 = 1e-300;

#[derive(Debug, Clone, PartialEq)]
pub struct SingularError {
    /// Elimination step at which no usable pivot was found.
    pub step: usize,
    /// An unknown (column) that could not be pivoted.
    pub column: usize,
}

impl fmt::Display for SingularError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "singular matrix: no pivot for unknown {} at step {}",
            self.column, self.step
        )
    }
}

impl std::error::Error for SingularError {}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct LuStats {
    pub full: usize,
    pub refactor: usize,
    /// Refactors rejected because a pivot went bad.
    pub repivot: usize,
}

struct Step {
    pivot_pos: usize,
    op_start: usize,
    op_end: usize,
}

struct RowOp {
    row: usize,
    l_pos: usize,
    upd_start: usize,
    upd_end: usize,
}

struct Factors<T> {
    row_start: Vec<usize>,
    cols: Vec<usize>,
    lu: Vec<T>,
    a_map: Vec<usize>,
    steps: Vec<Step>,
    ops: Vec<RowOp>,
    updates: Vec<(usize, usize)>,
    row_perm: Vec<usize>,
    col_perm: Vec<usize>,
    col_step: Vec<usize>,
}

pub struct SparseLu<T> {
    n: usize,
    col_ptr: Vec<usize>,
    row_idx: Vec<usize>,
    factors: Option<Factors<T>>,
    pub stats: LuStats,
}

impl<T: Scalar> SparseLu<T> {
    pub fn new() -> Self {
        SparseLu {
            n: 0,
            col_ptr: Vec::new(),
            row_idx: Vec::new(),
            factors: None,
            stats: LuStats::default(),
        }
    }

    /// Number of stored entries in L and U together (after the first factor).
    pub fn factor_nnz(&self) -> usize {
        self.factors.as_ref().map_or(0, |f| f.lu.len())
    }

    pub fn factor(&mut self, a: &SparseMatrix<T>) -> Result<(), SingularError> {
        let same = self.factors.is_some()
            && self.n == a.n()
            && self.col_ptr == a.pattern.col_ptr
            && self.row_idx == a.pattern.row_idx;
        if same {
            let f = self.factors.as_mut().expect("checked");
            if refactor(f, &a.vals) {
                self.stats.refactor += 1;
                return Ok(());
            }
            self.stats.repivot += 1;
        }
        let f = full_factor(a)?;
        self.n = a.n();
        self.col_ptr = a.pattern.col_ptr.clone();
        self.row_idx = a.pattern.row_idx.clone();
        self.factors = Some(f);
        self.stats.full += 1;
        Ok(())
    }

    /// Solves `A x = b` in place: `b` holds the right-hand side on entry and
    /// the solution on return. `work` must have the same length.
    pub fn solve(&self, b: &mut [T], work: &mut [T]) {
        let f = self.factors.as_ref().expect("factor before solve");
        let n = self.n;
        for k in 0..n {
            let bp = b[f.row_perm[k]];
            let s = &f.steps[k];
            for op in &f.ops[s.op_start..s.op_end] {
                b[op.row] -= f.lu[op.l_pos] * bp;
            }
        }
        for k in (0..n).rev() {
            let p = f.row_perm[k];
            let mut sum = b[p];
            for pos in f.row_start[p]..f.row_start[p + 1] {
                let j = f.cols[pos];
                if f.col_step[j] > k {
                    sum -= f.lu[pos] * work[j];
                }
            }
            work[f.col_perm[k]] = sum / f.lu[f.steps[k].pivot_pos];
        }
        b.copy_from_slice(work);
    }
}

impl<T: Scalar> Default for SparseLu<T> {
    fn default() -> Self {
        Self::new()
    }
}

fn refactor<T: Scalar>(f: &mut Factors<T>, a_vals: &[T]) -> bool {
    f.lu.fill(T::zero());
    for (e, &v) in a_vals.iter().enumerate() {
        f.lu[f.a_map[e]] += v;
    }
    for s in &f.steps {
        let piv = f.lu[s.pivot_pos];
        let mut col_max = piv.mag();
        for op in &f.ops[s.op_start..s.op_end] {
            col_max = col_max.max(f.lu[op.l_pos].mag());
        }
        if piv.mag() < TINY || piv.mag() < REFACTOR_THRESHOLD * col_max {
            return false;
        }
        for op in &f.ops[s.op_start..s.op_end] {
            let m = f.lu[op.l_pos] / piv;
            f.lu[op.l_pos] = m;
            for &(dst, src) in &f.updates[op.upd_start..op.upd_end] {
                let u = f.lu[src];
                f.lu[dst] -= m * u;
            }
        }
    }
    true
}

/// One elimination step recorded during the first factorization.
struct LogStep {
    pivot_row: usize,
    pivot_col: usize,
    /// Rows updated, each with the columns touched in the pivot row.
    rows: Vec<(usize, Vec<usize>)>,
}

fn full_factor<T: Scalar>(a: &SparseMatrix<T>) -> Result<Factors<T>, SingularError> {
    let n = a.n();
    let p = &a.pattern;
    let mut rows: Vec<Vec<(usize, T)>> = vec![Vec::new(); n];
    for c in 0..n {
        for k in p.col_ptr[c]..p.col_ptr[c + 1] {
            rows[p.row_idx[k]].push((c, a.vals[k]));
        }
    }
    for r in &mut rows {
        r.sort_by_key(|e| e.0);
    }
    let mut row_done = vec![false; n];
    let mut col_done = vec![false; n];
    let mut log: Vec<LogStep> = Vec::with_capacity(n);
    let mut col_max = vec![0.0f64; n];
    let mut col_cnt = vec![0usize; n];
    let mut row_cnt = vec![0usize; n];

    for step in 0..n {
        col_max.fill(0.0);
        col_cnt.fill(0);
        row_cnt.fill(0);
        for (i, row) in rows.iter().enumerate() {
            if row_done[i] {
                continue;
            }
            for &(j, v) in row {
                if col_done[j] {
                    continue;
                }
                // Structure counts regardless of the value: a refactor must stay
                // valid when an entry that is zero now becomes nonzero later.
                col_cnt[j] += 1;
                row_cnt[i] += 1;
                col_max[j] = col_max[j].max(v.mag());
            }
        }
        let mut best: Option<(usize, usize, usize, f64)> = None;
        for (i, row) in rows.iter().enumerate() {
            if row_done[i] {
                continue;
            }
            for &(j, v) in row {
                if col_done[j] {
                    continue;
                }
                let m = v.mag();
                if m < TINY || m < PIVOT_THRESHOLD * col_max[j] {
                    continue;
                }
                let cost = (row_cnt[i] - 1) * (col_cnt[j] - 1);
                let better = match best {
                    None => true,
                    Some((_, _, bc, bm)) => cost < bc || (cost == bc && m > bm),
                };
                if better {
                    best = Some((i, j, cost, m));
                }
            }
        }
        let Some((pr, pc, _, _)) = best else {
            let column = (0..n).find(|&j| !col_done[j]).unwrap_or(0);
            return Err(SingularError { step, column });
        };
        let pivot_val = rows[pr]
            .iter()
            .find(|e| e.0 == pc)
            .map(|e| e.1)
            .expect("pivot entry");
        let urow: Vec<(usize, T)> = rows[pr]
            .iter()
            .filter(|e| !col_done[e.0] && e.0 != pc)
            .copied()
            .collect();
        let ucols: Vec<usize> = urow.iter().map(|e| e.0).collect();
        let mut updated = Vec::new();
        for i in 0..n {
            if row_done[i] || i == pr {
                continue;
            }
            let Ok(pos) = rows[i].binary_search_by_key(&pc, |e| e.0) else {
                continue;
            };
            let m = rows[i][pos].1 / pivot_val;
            rows[i][pos].1 = m;
            for &(j, u) in &urow {
                match rows[i].binary_search_by_key(&j, |e| e.0) {
                    Ok(q) => rows[i][q].1 -= m * u,
                    Err(q) => rows[i].insert(q, (j, -(m * u))),
                }
            }
            updated.push((i, ucols.clone()));
        }
        row_done[pr] = true;
        col_done[pc] = true;
        log.push(LogStep {
            pivot_row: pr,
            pivot_col: pc,
            rows: updated,
        });
    }

    let mut row_start = vec![0; n + 1];
    for i in 0..n {
        row_start[i + 1] = row_start[i] + rows[i].len();
    }
    let total = row_start[n];
    let mut cols = Vec::with_capacity(total);
    for r in &rows {
        cols.extend(r.iter().map(|e| e.0));
    }
    let find = |row: usize, col: usize| -> usize {
        let slice = &cols[row_start[row]..row_start[row + 1]];
        row_start[row] + slice.binary_search(&col).expect("pattern entry")
    };
    let mut a_map = vec![0; a.vals.len()];
    for c in 0..n {
        for k in p.col_ptr[c]..p.col_ptr[c + 1] {
            a_map[k] = find(p.row_idx[k], c);
        }
    }
    let mut steps = Vec::with_capacity(n);
    let mut ops = Vec::new();
    let mut updates = Vec::new();
    let mut row_perm = Vec::with_capacity(n);
    let mut col_perm = Vec::with_capacity(n);
    let mut col_step = vec![0; n];
    for (k, s) in log.iter().enumerate() {
        let op_start = ops.len();
        for (i, ucols) in &s.rows {
            let upd_start = updates.len();
            for &j in ucols {
                updates.push((find(*i, j), find(s.pivot_row, j)));
            }
            ops.push(RowOp {
                row: *i,
                l_pos: find(*i, s.pivot_col),
                upd_start,
                upd_end: updates.len(),
            });
        }
        steps.push(Step {
            pivot_pos: find(s.pivot_row, s.pivot_col),
            op_start,
            op_end: ops.len(),
        });
        row_perm.push(s.pivot_row);
        col_perm.push(s.pivot_col);
        col_step[s.pivot_col] = k;
    }
    let mut lu = vec![T::zero(); total];
    for (row, r) in rows.iter().enumerate() {
        for (q, e) in r.iter().enumerate() {
            lu[row_start[row] + q] = e.1;
        }
    }
    Ok(Factors {
        row_start,
        cols,
        lu,
        a_map,
        steps,
        ops,
        updates,
        row_perm,
        col_perm,
        col_step,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scalar::Complex;

    struct Rng(u64);
    impl Rng {
        fn next(&mut self) -> f64 {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 7;
            self.0 ^= self.0 << 17;
            (self.0 >> 11) as f64 / (1u64 << 53) as f64
        }
        fn signed(&mut self) -> f64 {
            2.0 * self.next() - 1.0
        }
        fn index(&mut self, n: usize) -> usize {
            ((self.next() * n as f64) as usize).min(n - 1)
        }
    }

    /// Gaussian elimination with partial pivoting, used as the oracle.
    fn dense_solve<T: Scalar>(a: &SparseMatrix<T>, b: &[T]) -> Option<Vec<T>> {
        let n = a.n();
        let mut m = vec![vec![T::zero(); n + 1]; n];
        for (i, row) in m.iter_mut().enumerate() {
            for (j, cell) in row.iter_mut().take(n).enumerate() {
                *cell = a.get(i, j);
            }
            row[n] = b[i];
        }
        for k in 0..n {
            let p = (k..n).max_by(|&x, &y| m[x][k].mag().total_cmp(&m[y][k].mag()))?;
            if m[p][k].mag() < 1e-300 {
                return None;
            }
            m.swap(k, p);
            for i in k + 1..n {
                let f = m[i][k] / m[k][k];
                for j in k..=n {
                    let t = m[k][j];
                    m[i][j] -= f * t;
                }
            }
        }
        let mut x = vec![T::zero(); n];
        for i in (0..n).rev() {
            let mut s = m[i][n];
            for j in i + 1..n {
                s -= m[i][j] * x[j];
            }
            x[i] = s / m[i][i];
        }
        Some(x)
    }

    fn random_matrix(rng: &mut Rng, n: usize, per_row: usize) -> Vec<(usize, usize, f64)> {
        let mut t = Vec::new();
        for i in 0..n {
            t.push((i, i, rng.signed() * 2.0));
            for _ in 0..per_row {
                t.push((i, rng.index(n), rng.signed()));
            }
        }
        t
    }

    fn rel_err(x: &[f64], y: &[f64]) -> f64 {
        let scale = y.iter().fold(1e-12f64, |m, v| m.max(v.abs()));
        x.iter()
            .zip(y)
            .fold(0.0f64, |m, (a, b)| m.max((a - b).abs()))
            / scale
    }

    #[test]
    fn random_sparse_systems_match_dense_oracle() {
        let mut rng = Rng(0x1234_5678_9abc_def1);
        let mut checked = 0;
        for trial in 0..200 {
            let n = 2 + trial % 40;
            let t = random_matrix(&mut rng, n, 1 + trial % 4);
            let a = SparseMatrix::from_triplets(n, &t);
            let b: Vec<f64> = (0..n).map(|_| rng.signed()).collect();
            let Some(want) = dense_solve(&a, &b) else {
                continue;
            };
            if want.iter().any(|v| v.abs() > 1e6) {
                continue;
            }
            let mut lu = SparseLu::new();
            lu.factor(&a).expect("nonsingular");
            let mut x = b.clone();
            let mut w = vec![0.0; n];
            lu.solve(&mut x, &mut w);
            assert!(rel_err(&x, &want) < 1e-8, "trial {trial} n {n}");
            checked += 1;
        }
        assert!(checked > 150, "only {checked} usable systems");
    }

    #[test]
    fn complex_systems_match_dense_oracle() {
        let mut rng = Rng(42);
        for trial in 0..60 {
            let n = 3 + trial % 20;
            let mut t = Vec::new();
            for i in 0..n {
                t.push((i, i, Complex::new(2.0 + rng.next(), rng.signed())));
                for _ in 0..2 {
                    t.push((i, rng.index(n), Complex::new(rng.signed(), rng.signed())));
                }
            }
            let a = SparseMatrix::from_triplets(n, &t);
            let b: Vec<Complex> = (0..n)
                .map(|_| Complex::new(rng.signed(), rng.signed()))
                .collect();
            let want = dense_solve(&a, &b).expect("nonsingular");
            let mut lu = SparseLu::new();
            lu.factor(&a).unwrap();
            let mut x = b.clone();
            let mut w = vec![Complex::zero(); n];
            lu.solve(&mut x, &mut w);
            for (p, q) in x.iter().zip(&want) {
                assert!((*p - *q).abs() < 1e-8 * (1.0 + q.abs()), "trial {trial}");
            }
        }
    }

    #[test]
    fn refactor_reuses_ordering_and_matches_oracle() {
        let mut rng = Rng(7);
        let n = 30;
        let t = random_matrix(&mut rng, n, 3);
        let mut a = SparseMatrix::from_triplets(n, &t);
        let mut lu = SparseLu::new();
        lu.factor(&a).unwrap();
        assert_eq!(lu.stats.full, 1);
        for _ in 0..5 {
            for v in a.vals.iter_mut() {
                *v *= 1.0 + 0.05 * rng.signed();
            }
            let b: Vec<f64> = (0..n).map(|_| rng.signed()).collect();
            let want = dense_solve(&a, &b).unwrap();
            lu.factor(&a).unwrap();
            let mut x = b.clone();
            let mut w = vec![0.0; n];
            lu.solve(&mut x, &mut w);
            assert!(rel_err(&x, &want) < 1e-7);
        }
        assert_eq!(lu.stats.full, 1, "same ordering reused");
        assert_eq!(lu.stats.refactor, 5);
    }

    #[test]
    fn bad_pivot_triggers_repivot() {
        // The first pivot is a(0,0); making it vanish forces a new ordering.
        let t = [(0, 0, 4.0), (0, 1, 1.0), (1, 0, 1.0), (1, 1, 3.0)];
        let mut a = SparseMatrix::from_triplets(2, &t);
        let mut lu = SparseLu::new();
        lu.factor(&a).unwrap();
        let s00 = a.pattern.slot(0, 0).unwrap();
        let s11 = a.pattern.slot(1, 1).unwrap();
        a.vals[s00] = 1e-9;
        a.vals[s11] = 1e-9;
        lu.factor(&a).unwrap();
        assert_eq!(lu.stats.repivot, 1);
        assert_eq!(lu.stats.full, 2);
        let mut x = vec![1.0, 2.0];
        let mut w = vec![0.0; 2];
        lu.solve(&mut x, &mut w);
        let want = dense_solve(&a, &[1.0, 2.0]).unwrap();
        assert!(rel_err(&x, &want) < 1e-9);
    }

    #[test]
    fn entries_that_start_at_zero_are_still_factored() {
        // (1,0) is zero on the first factorization and nonzero afterwards.
        let t = [
            (0, 0, 2.0),
            (0, 1, 1.0),
            (1, 0, 0.0),
            (1, 1, 3.0),
            (2, 2, 1.0),
            (2, 0, 1.0),
        ];
        let mut a = SparseMatrix::from_triplets(3, &t);
        let mut lu = SparseLu::new();
        lu.factor(&a).unwrap();
        let s = a.pattern.slot(1, 0).unwrap();
        a.vals[s] = 1.5;
        lu.factor(&a).unwrap();
        let b = vec![1.0, 2.0, 3.0];
        let want = dense_solve(&a, &b).unwrap();
        let mut x = b.clone();
        let mut w = vec![0.0; 3];
        lu.solve(&mut x, &mut w);
        assert!(rel_err(&x, &want) < 1e-12);
    }

    #[test]
    fn singular_matrix_is_reported() {
        let a = SparseMatrix::from_triplets(
            3,
            &[
                (0, 0, 1.0),
                (0, 1, 1.0),
                (1, 0, 1.0),
                (1, 1, 1.0),
                (2, 2, 1.0),
            ],
        );
        let mut lu = SparseLu::new();
        let e = lu.factor(&a).unwrap_err();
        assert!(e.to_string().contains("singular"));
    }

    #[test]
    fn markowitz_limits_fill_on_arrow_matrix() {
        // A dense first row and column with a diagonal: eliminating the hub
        // first fills everything, the Markowitz order eliminates it last.
        let n = 40;
        let mut t = Vec::new();
        for i in 0..n {
            t.push((i, i, 4.0));
            if i > 0 {
                t.push((0, i, 1.0));
                t.push((i, 0, 1.0));
            }
        }
        let a = SparseMatrix::from_triplets(n, &t);
        let mut lu = SparseLu::new();
        lu.factor(&a).unwrap();
        assert!(lu.factor_nnz() <= a.pattern.nnz(), "no fill expected");
        let b = vec![1.0; n];
        let want = dense_solve(&a, &b).unwrap();
        let mut x = b.clone();
        let mut w = vec![0.0; n];
        lu.solve(&mut x, &mut w);
        assert!(rel_err(&x, &want) < 1e-12);
    }
}
