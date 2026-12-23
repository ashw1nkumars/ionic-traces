use it_core::analysis;
use it_core::netlist::parse;
use it_core::result::{Kind, Table};
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

const USAGE: &str = "usage:
  ionic run <netlist.cir>
  ionic verify <circuits-dir> [--report <path>]
  ionic bench <netlist.cir>... [--seconds <n>]
  ionic --version";

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let result = match args.first().map(String::as_str) {
        Some("--version") | Some("-V") => {
            println!("ionic {}", env!("CARGO_PKG_VERSION"));
            Ok(0)
        }
        Some("run") if args.len() == 2 => run(Path::new(&args[1])),
        Some("verify") if args.len() >= 2 => verify(&args[1..]),
        Some("bench") if args.len() >= 2 => bench(&args[1..]),
        _ => Err(USAGE.to_string()),
    };
    match result {
        Ok(0) => ExitCode::SUCCESS,
        Ok(_) => ExitCode::FAILURE,
        Err(e) => {
            eprintln!("{e}");
            ExitCode::from(2)
        }
    }
}

fn run(path: &Path) -> Result<u8, String> {
    let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let circuit = parse(&text).map_err(|e| format!("{}: {e}", path.display()))?;
    if circuit.analyses.is_empty() {
        return Err(format!(
            "{}: no analysis card (.op .dc .tran .ac)",
            path.display()
        ));
    }
    let mut failed = 0;
    for a in &circuit.analyses {
        match analysis::run(&circuit, a) {
            Ok(t) => print!("{}", format_table(&t, a)),
            Err(e) => {
                eprintln!("{a:?}: {e}");
                failed = 1;
            }
        }
    }
    Ok(failed)
}

fn format_table(t: &Table, a: &it_core::circuit::Analysis) -> String {
    let mut s = String::new();
    let _ = writeln!(s, "# {a:?}");
    if t.kind == Kind::Op {
        for v in &t.series {
            let _ = writeln!(s, "{:<16} {:.9e}", v.name, v.re[0]);
        }
        return s;
    }
    let complex = t.kind == Kind::Ac;
    let mut header = vec![t.axis_name.clone()];
    for v in &t.series {
        if complex {
            header.push(format!("{} dB", v.name));
            header.push(format!("{} deg", v.name));
        } else {
            header.push(v.name.clone());
        }
    }
    let _ = writeln!(s, "{}", header.join("\t"));
    for k in 0..t.axis.len() {
        let mut row = vec![format!("{:.9e}", t.axis[k])];
        for v in &t.series {
            if complex {
                let (re, im) = (v.re[k], v.im[k]);
                row.push(format!("{:.6}", 20.0 * re.hypot(im).log10()));
                row.push(format!("{:.4}", im.atan2(re).to_degrees()));
            } else {
                row.push(format!("{:.9e}", v.re[k]));
            }
        }
        let _ = writeln!(s, "{}", row.join("\t"));
    }
    s
}

/// Simulated time per wall-clock second of live stepping, as a Markdown table.
fn bench(args: &[String]) -> Result<u8, String> {
    let mut seconds = 2.0;
    let mut files = Vec::new();
    let mut it = args.iter();
    while let Some(a) = it.next() {
        if a == "--seconds" {
            seconds = it
                .next()
                .and_then(|s| s.parse().ok())
                .ok_or("--seconds needs a number")?;
        } else {
            files.push(PathBuf::from(a));
        }
    }
    println!("| circuit | simulated time per wall second | internal steps per second | LU full / numeric / re-pivot |");
    println!("|---|---|---|---|");
    for f in files {
        let text = std::fs::read_to_string(&f).map_err(|e| format!("{}: {e}", f.display()))?;
        let name = f
            .file_stem()
            .map(|s| s.to_string_lossy().to_string())
            .unwrap_or_default();
        let mut sim = it_core::live::Live::new(&text, 0.0).map_err(|e| format!("{name}: {e}"))?;
        let chunk = sim.hmax() * 1000.0;
        let warm = std::time::Instant::now();
        while warm.elapsed().as_secs_f64() < 0.2 {
            sim.advance(chunk, usize::MAX)
                .map_err(|e| format!("{name}: {e}"))?;
        }
        let (t0, s0, l0) = (sim.time(), sim.counters().0, sim.lu_stats());
        let start = std::time::Instant::now();
        while start.elapsed().as_secs_f64() < seconds {
            sim.advance(chunk, usize::MAX)
                .map_err(|e| format!("{name}: {e}"))?;
        }
        let wall = start.elapsed().as_secs_f64();
        let rate = (sim.time() - t0) / wall;
        let steps = (sim.counters().0 - s0) as f64 / wall;
        let l1 = sim.lu_stats();
        println!(
            "| {name} | {} | {steps:.3e} | {} / {} / {} |",
            engineering_seconds(rate),
            l1.full - l0.full,
            l1.refactor - l0.refactor,
            l1.repivot - l0.repivot
        );
    }
    Ok(0)
}

fn engineering_seconds(t: f64) -> String {
    let (scale, unit) = if t >= 1.0 {
        (1.0, "s")
    } else if t >= 1e-3 {
        (1e3, "ms")
    } else if t >= 1e-6 {
        (1e6, "us")
    } else {
        (1e9, "ns")
    };
    format!("{:.2} {unit}", t * scale)
}

fn verify(args: &[String]) -> Result<u8, String> {
    let dir = PathBuf::from(&args[0]);
    let mut report: Option<PathBuf> = dir.parent().map(|p| p.join("REPORT.md"));
    let mut it = args[1..].iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--report" => {
                report = Some(PathBuf::from(it.next().ok_or("--report needs a path")?));
            }
            other => return Err(format!("unexpected argument `{other}`\n{USAGE}")),
        }
    }
    let cases = it_verify::suite::verify_dir(&dir)?;
    print!("{}", it_verify::report::table(&cases));
    if let Some(path) = report {
        let md = it_verify::report::markdown(&cases, &it_verify::ngspice::version());
        std::fs::write(&path, md).map_err(|e| format!("{}: {e}", path.display()))?;
        println!("report written to {}", path.display());
    }
    Ok(u8::from(cases.iter().any(|c| !c.pass())))
}
