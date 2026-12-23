//! Runs ngspice in batch mode on a netlist and reads back its rawfile.

use crate::rawfile::parse_raw;
use it_core::circuit::{AcSweep, Analysis};
use it_core::result::Table;
use std::fs;
use std::path::PathBuf;
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};

static COUNTER: AtomicUsize = AtomicUsize::new(0);

pub fn analysis_card(a: &Analysis) -> String {
    match a {
        Analysis::Op => ".op".to_string(),
        Analysis::Dc {
            source,
            start,
            stop,
            step,
        } => format!(".dc {source} {start:e} {stop:e} {step:e}"),
        Analysis::Tran {
            tstep,
            tstop,
            tstart,
            tmax,
            uic,
        } => {
            let mut s = format!(".tran {tstep:e} {tstop:e} {tstart:e}");
            if let Some(m) = tmax {
                s.push_str(&format!(" {m:e}"));
            }
            if *uic {
                s.push_str(" uic");
            }
            s
        }
        Analysis::Ac {
            sweep,
            points,
            fstart,
            fstop,
        } => {
            let w = match sweep {
                AcSweep::Dec => "dec",
                AcSweep::Oct => "oct",
                AcSweep::Lin => "lin",
            };
            format!(".ac {w} {points} {fstart:e} {fstop:e}")
        }
    }
}

/// The netlist with its own analysis cards replaced by `card`, plus a control
/// block that writes an ASCII rawfile.
pub fn build_deck(text: &str, card: &str, raw_path: &str) -> String {
    let mut out = String::new();
    let mut dropping = false;
    for (i, line) in text.lines().enumerate() {
        if i == 0 {
            out.push_str(line);
            out.push('\n');
            continue;
        }
        let t = line.trim().to_ascii_lowercase();
        let word = t.split_whitespace().next().unwrap_or("");
        let drop = matches!(
            word,
            ".end" | ".op" | ".dc" | ".tran" | ".ac" | ".print" | ".plot" | ".save"
        ) || (dropping && t.starts_with('+'));
        dropping = drop;
        if !drop {
            out.push_str(line);
            out.push('\n');
        }
    }
    out.push_str(card);
    out.push('\n');
    out.push_str(&format!(
        ".control\nset filetype=ascii\nrun\nwrite {raw_path}\nquit\n.endc\n.end\n"
    ));
    out
}

/// First line of `ngspice --version`, for the report header.
pub fn version() -> String {
    let bin = std::env::var("IONIC_NGSPICE").unwrap_or_else(|_| "ngspice".to_string());
    Command::new(bin)
        .arg("--version")
        .output()
        .ok()
        .and_then(|o| {
            String::from_utf8_lossy(&o.stdout)
                .lines()
                .find_map(|l| l.split_whitespace().find(|w| w.starts_with("ngspice-")))
                .map(str::to_string)
        })
        .unwrap_or_else(|| "ngspice (version unknown)".to_string())
}

pub fn run(text: &str, analysis: &Analysis) -> Result<Table, String> {
    let bin = std::env::var("IONIC_NGSPICE").unwrap_or_else(|_| "ngspice".to_string());
    let dir: PathBuf = std::env::temp_dir().join(format!(
        "ionic-verify-{}-{}",
        std::process::id(),
        COUNTER.fetch_add(1, Ordering::SeqCst)
    ));
    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let raw = dir.join("out.raw");
    let deck = dir.join("deck.cir");
    let log = dir.join("log.txt");
    let result = (|| {
        fs::write(
            &deck,
            build_deck(
                text,
                &analysis_card(analysis),
                raw.to_str().ok_or("bad path")?,
            ),
        )
        .map_err(|e| e.to_string())?;
        let out = Command::new(&bin)
            .arg("-b")
            .arg("-o")
            .arg(&log)
            .arg(&deck)
            .output()
            .map_err(|e| format!("could not run `{bin}`: {e}"))?;
        let raw_text = fs::read_to_string(&raw).map_err(|_| {
            let log_text = fs::read_to_string(&log).unwrap_or_default();
            let tail: Vec<&str> = log_text.lines().rev().take(5).collect();
            format!(
                "ngspice wrote no rawfile (status {}): {}",
                out.status,
                tail.into_iter().rev().collect::<Vec<_>>().join(" | ")
            )
        })?;
        parse_raw(&raw_text)?.into_table()
    })();
    let _ = fs::remove_dir_all(&dir);
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn deck_replaces_analysis_cards() {
        let text = "title\nV1 a 0 1\n.tran 1u 1m\n+ uic\nR1 a 0 1k\n.op\n.end\n";
        let deck = build_deck(text, ".ac dec 5 1 1e3", "/x/out.raw");
        assert!(!deck.contains(".tran") && !deck.contains("uic") && !deck.contains(".op"));
        assert!(deck.contains(".ac dec 5 1 1e3\n.control"));
        assert!(deck.contains("R1 a 0 1k"));
        assert_eq!(deck.matches(".end\n").count(), 1);
    }

    #[test]
    fn cards_round_trip_numbers() {
        let c = analysis_card(&Analysis::Tran {
            tstep: 1e-6,
            tstop: 1e-3,
            tstart: 0.0,
            tmax: Some(1e-5),
            uic: true,
        });
        assert_eq!(c, ".tran 1e-6 1e-3 0e0 1e-5 uic");
    }

    #[test]
    fn ngspice_answers_a_known_divider() {
        let text = "div\nV1 in 0 DC 10\nR1 in out 1k\nR2 out 0 3k\n.op\n.end\n";
        let t = run(text, &Analysis::Op).expect("ngspice is installed");
        assert!((t.op_value("v(out)").unwrap() - 7.5).abs() < 1e-9);
        assert!((t.op_value("i(v1)").unwrap() + 2.5e-3).abs() < 1e-12);
    }
}
