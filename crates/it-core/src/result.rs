//! Analysis results as named series over a common axis.

#[derive(Debug, Clone, PartialEq)]
pub struct Series {
    /// `v(node)` or `i(source)`.
    pub name: String,
    pub re: Vec<f64>,
    /// Empty for real-valued results.
    pub im: Vec<f64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Op,
    Dc,
    Tran,
    Ac,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Table {
    pub kind: Kind,
    /// `time`, `frequency`, the swept source name, or `op`.
    pub axis_name: String,
    pub axis: Vec<f64>,
    pub series: Vec<Series>,
}

impl Table {
    pub fn get(&self, name: &str) -> Option<&Series> {
        self.series.iter().find(|s| s.name == name)
    }

    /// Value of a series at the single point of an operating-point table.
    pub fn op_value(&self, name: &str) -> Option<f64> {
        self.get(name).and_then(|s| s.re.first().copied())
    }
}
