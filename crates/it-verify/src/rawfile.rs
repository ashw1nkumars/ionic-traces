//! Reader for ngspice ASCII rawfiles.

use it_core::result::{Kind, Series, Table};

pub struct RawPlot {
    pub plotname: String,
    pub complex: bool,
    pub names: Vec<String>,
    /// `data[var][point]` as (re, im).
    pub data: Vec<Vec<(f64, f64)>>,
}

pub fn parse_raw(text: &str) -> Result<RawPlot, String> {
    let mut plotname = String::new();
    let mut complex = false;
    let mut nvars = 0usize;
    let mut npoints = 0usize;
    let mut names = Vec::new();
    let mut lines = text.lines();
    while let Some(line) = lines.next() {
        let line = line.trim_end();
        if let Some(v) = line.strip_prefix("Plotname:") {
            plotname = v.trim().to_string();
        } else if let Some(v) = line.strip_prefix("Flags:") {
            complex = v.contains("complex");
        } else if let Some(v) = line.strip_prefix("No. Variables:") {
            nvars = v.trim().parse().map_err(|_| "bad variable count")?;
        } else if let Some(v) = line.strip_prefix("No. Points:") {
            npoints = v.trim().parse().map_err(|_| "bad point count")?;
        } else if line.starts_with("Variables:") {
            for _ in 0..nvars {
                let l = lines.next().ok_or("truncated variable list")?;
                let mut it = l.split_whitespace();
                it.next();
                names.push(it.next().ok_or("variable without a name")?.to_string());
            }
        } else if line.starts_with("Values:") {
            break;
        }
    }
    if nvars == 0 || names.len() != nvars {
        return Err("rawfile has no variables".to_string());
    }
    let rest: Vec<&str> = lines.flat_map(|l| l.split_whitespace()).collect();
    let mut data = vec![Vec::with_capacity(npoints); nvars];
    let mut pos = 0;
    for _ in 0..npoints {
        pos += 1;
        for col in data.iter_mut() {
            let tok = rest.get(pos).ok_or("truncated values")?;
            pos += 1;
            let pair = match tok.split_once(',') {
                Some((a, b)) => (num(a)?, num(b)?),
                None => (num(tok)?, 0.0),
            };
            col.push(pair);
        }
    }
    Ok(RawPlot {
        plotname,
        complex,
        names,
        data,
    })
}

fn num(s: &str) -> Result<f64, String> {
    s.parse().map_err(|_| format!("bad number `{s}`"))
}

impl RawPlot {
    /// Converts to a table keeping node voltages and branch currents.
    pub fn into_table(self) -> Result<Table, String> {
        let p = self.plotname.to_ascii_lowercase();
        let kind = if p.contains("operating") {
            Kind::Op
        } else if p.contains("transient") {
            Kind::Tran
        } else if p.contains("ac analysis") {
            Kind::Ac
        } else if p.contains("dc transfer") {
            Kind::Dc
        } else {
            return Err(format!("unknown plot `{}`", self.plotname));
        };
        let has_axis = kind != Kind::Op;
        let first = usize::from(has_axis);
        let (axis_name, axis) = if has_axis {
            (
                self.names[0].clone(),
                self.data[0].iter().map(|v| v.0).collect(),
            )
        } else {
            ("op".to_string(), vec![0.0])
        };
        let mut series = Vec::new();
        for k in first..self.names.len() {
            let name = &self.names[k];
            if !(name.starts_with("v(") || name.starts_with("i(")) {
                continue;
            }
            let re = self.data[k].iter().map(|v| v.0).collect();
            let im = if self.complex {
                self.data[k].iter().map(|v| v.1).collect()
            } else {
                Vec::new()
            };
            series.push(Series {
                name: name.clone(),
                re,
                im,
            });
        }
        Ok(Table {
            kind,
            axis_name,
            axis,
            series,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const OP: &str = "Title: t\nPlotname: Operating Point\nFlags: real\nNo. Variables: 2\nNo. Points: 1\nVariables:\n\t0\tv(a)\tvoltage\n\t1\ti(v1)\tcurrent\nValues:\n 0\t1.5e+00\n\t-2.0e-03\n";
    const AC: &str = "Plotname: AC Analysis\nFlags: complex\nNo. Variables: 2\nNo. Points: 2\nVariables:\n\t0\tfrequency\tfrequency grid=3\n\t1\tv(o)\tvoltage\nValues:\n 0\t1.0e+01,0.0e+00\n\t0.5e+00,-0.5e+00\n\n 1\t1.0e+02,0.0e+00\n\t0.1e+00,-0.9e+00\n";

    #[test]
    fn parses_operating_point() {
        let t = parse_raw(OP).unwrap().into_table().unwrap();
        assert_eq!(t.kind, Kind::Op);
        assert_eq!(t.op_value("v(a)"), Some(1.5));
        assert_eq!(t.op_value("i(v1)"), Some(-2e-3));
    }

    #[test]
    fn parses_complex_ac() {
        let t = parse_raw(AC).unwrap().into_table().unwrap();
        assert_eq!(t.kind, Kind::Ac);
        assert_eq!(t.axis, vec![10.0, 100.0]);
        let s = t.get("v(o)").unwrap();
        assert_eq!(s.re, vec![0.5, 0.1]);
        assert_eq!(s.im, vec![-0.5, -0.9]);
    }

    #[test]
    fn rejects_empty() {
        assert!(parse_raw("Title: x\n").is_err());
    }
}
