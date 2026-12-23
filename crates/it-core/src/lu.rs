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
    scratch: Scratch<T>,
    pub stats: LuStats,
}

impl<T: Scalar> SparseLu<T> {
    pub fn new() -> Self {
        SparseLu {
            n: 0,
            col_ptr: Vec::new(),
            row_idx: Vec::new(),
            factors: None,
            scratch: Scratch::new(),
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
        full_factor(a, &mut self.scratch, &mut self.factors)?;
        if self.n != a.n() || self.col_ptr != a.pattern.col_ptr || self.row_idx != a.pattern.row_idx
        {
            self.n = a.n();
            self.col_ptr.clone_from(&a.pattern.col_ptr);
            self.row_idx.clone_from(&a.pattern.row_idx);
        }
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

/// One elimination step of a full factorization, recorded for replay.
struct LogStep {
    pivot_row: usize,
    pivot_col: usize,
    /// Columns of the pivot row that are still active (`log_ucols` range).
    ucols: (usize, usize),
    /// Rows that were updated (`log_rows` range).
    rows: (usize, usize),
}

/// Buffers reused across full factorizations, so a re-pivot does not
/// allocate once they have grown to the size the circuit needs.
struct Scratch<T> {
    rows: Vec<Vec<(usize, T)>>,
    row_done: Vec<bool>,
    col_done: Vec<bool>,
    col_max: Vec<f64>,
    col_cnt: Vec<usize>,
    row_cnt: Vec<usize>,
    urow: Vec<(usize, T)>,
    log: Vec<LogStep>,
    log_ucols: Vec<usize>,
    log_rows: Vec<usize>,
}

impl<T> Scratch<T> {
    fn new() -> Self {
        Scratch {
            rows: Vec::new(),
            row_done: Vec::new(),
            col_done: Vec::new(),
            col_max: Vec::new(),
            col_cnt: Vec::new(),
            row_cnt: Vec::new(),
            urow: Vec::new(),
            log: Vec::new(),
            log_ucols: Vec::new(),
            log_rows: Vec::new(),
        }
    }
}

fn full_factor<T: Scalar>(
    a: &SparseMatrix<T>,
    sc: &mut Scratch<T>,
    out: &mut Option<Factors<T>>,
) -> Result<(), SingularError> {
    let n = a.n();
    let p = &a.pattern;
    sc.rows.resize_with(n, Vec::new);
    sc.rows.truncate(n);
    for r in &mut sc.rows {
        r.clear();
    }
    // Columns are visited in order, so every row ends up sorted by column.
    for c in 0..n {
        for k in p.col_ptr[c]..p.col_ptr[c + 1] {
            sc.rows[p.row_idx[k]].push((c, a.vals[k]));
        }
    }
    sc.row_done.clear();
    sc.row_done.resize(n, false);
    sc.col_done.clear();
    sc.col_done.resize(n, false);
    sc.col_max.resize(n, 0.0);
    sc.col_cnt.resize(n, 0);
    sc.row_cnt.resize(n, 0);
    sc.log.clear();
    sc.log_ucols.clear();
    sc.log_rows.clear();
    let Scratch {
        rows,
        row_done,
        col_done,
        col_max,
        col_cnt,
        row_cnt,
        urow,
        log,
        log_ucols,
        log_rows,
    } = sc;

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
        urow.clear();
        urow.extend(
            rows[pr]
                .iter()
                .filter(|e| !col_done[e.0] && e.0 != pc)
                .copied(),
        );
        let ucols_start = log_ucols.len();
        log_ucols.extend(urow.iter().map(|e| e.0));
        let rows_start = log_rows.len();
        for i in 0..n {
            if row_done[i] || i == pr {
                continue;
            }
            let Ok(pos) = rows[i].binary_search_by_key(&pc, |e| e.0) else {
                continue;
            };
            let m = rows[i][pos].1 / pivot_val;
            rows[i][pos].1 = m;
            for &(j, u) in urow.iter() {
                match rows[i].binary_search_by_key(&j, |e| e.0) {
                    Ok(q) => rows[i][q].1 -= m * u,
                    Err(q) => rows[i].insert(q, (j, -(m * u))),
                }
            }
            log_rows.push(i);
        }
        row_done[pr] = true;
        col_done[pc] = true;
        log.push(LogStep {
            pivot_row: pr,
            pivot_col: pc,
            ucols: (ucols_start, log_ucols.len()),
            rows: (rows_start, log_rows.len()),
        });
    }

    let f = out.get_or_insert_with(|| Factors {
        row_start: Vec::new(),
        cols: Vec::new(),
        lu: Vec::new(),
        a_map: Vec::new(),
        steps: Vec::new(),
        ops: Vec::new(),
        updates: Vec::new(),
        row_perm: Vec::new(),
        col_perm: Vec::new(),
        col_step: Vec::new(),
    });
    f.row_start.clear();
    f.row_start.push(0);
    for r in rows.iter() {
        f.row_start
            .push(f.row_start[f.row_start.len() - 1] + r.len());
    }
    let total = f.row_start[n];
    f.cols.clear();
    f.lu.clear();
    for r in rows.iter() {
        for e in r {
            f.cols.push(e.0);
            f.lu.push(e.1);
        }
    }
    debug_assert_eq!(f.lu.len(), total);
    let find = |cols: &[usize], row_start: &[usize], row: usize, col: usize| -> usize {
        let slice = &cols[row_start[row]..row_start[row + 1]];
        row_start[row] + slice.binary_search(&col).expect("pattern entry")
    };
    f.a_map.clear();
    f.a_map.resize(a.vals.len(), 0);
    for c in 0..n {
        for k in p.col_ptr[c]..p.col_ptr[c + 1] {
            f.a_map[k] = find(&f.cols, &f.row_start, p.row_idx[k], c);
        }
    }
    f.steps.clear();
    f.ops.clear();
    f.updates.clear();
    f.row_perm.clear();
    f.col_perm.clear();
    f.col_step.clear();
    f.col_step.resize(n, 0);
    for (k, s) in log.iter().enumerate() {
        let op_start = f.ops.len();
        for &i in &log_rows[s.rows.0..s.rows.1] {
            let upd_start = f.updates.len();
            for &j in &log_ucols[s.ucols.0..s.ucols.1] {
                let dst = find(&f.cols, &f.row_start, i, j);
                let src = find(&f.cols, &f.row_start, s.pivot_row, j);
                f.updates.push((dst, src));
            }
            let l_pos = find(&f.cols, &f.row_start, i, s.pivot_col);
            f.ops.push(RowOp {
                row: i,
                l_pos,
                upd_start,
                upd_end: f.updates.len(),
            });
        }
        let pivot_pos = find(&f.cols, &f.row_start, s.pivot_row, s.pivot_col);
        f.steps.push(Step {
            pivot_pos,
            op_start,
            op_end: f.ops.len(),
        });
        f.row_perm.push(s.pivot_row);
        f.col_perm.push(s.pivot_col);
        f.col_step[s.pivot_col] = k;
    }
    Ok(())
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
