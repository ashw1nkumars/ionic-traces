use std::path::PathBuf;
use std::process::Command;

fn ionic() -> Command {
    Command::new(env!("CARGO_BIN_EXE_ionic"))
}

fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("ionic-cli-{}-{name}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn run_prints_an_operating_point() {
    let dir = scratch("run");
    let file = dir.join("div.cir");
    std::fs::write(
        &file,
        "div\nV1 in 0 DC 10\nR1 in out 1k\nR2 out 0 3k\n.op\n.end\n",
    )
    .unwrap();
    let out = ionic().arg("run").arg(&file).output().unwrap();
    assert!(out.status.success());
    let text = String::from_utf8_lossy(&out.stdout);
    let line = text
        .lines()
        .find(|l| l.starts_with("v(out)"))
        .expect("v(out) line");
    let v: f64 = line.split_whitespace().nth(1).unwrap().parse().unwrap();
    assert!((v - 7.5).abs() < 1e-9, "{text}");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn run_reports_parse_errors_with_line_numbers() {
    let dir = scratch("err");
    let file = dir.join("bad.cir");
    std::fs::write(&file, "bad\nR1 a 0 abc\n.op\n").unwrap();
    let out = ionic().arg("run").arg(&file).output().unwrap();
    assert_eq!(out.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&out.stderr).contains("line 2"));
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn verify_writes_a_report_and_fails_on_mismatch_free_suite() {
    let root = scratch("verify");
    let circuits = root.join("circuits");
    std::fs::create_dir_all(&circuits).unwrap();
    std::fs::write(
        circuits.join("a.cir"),
        "div\nV1 in 0 DC 10\nR1 in out 1k\nR2 out 0 3k\n.op\n.end\n",
    )
    .unwrap();
    let out = ionic().arg("verify").arg(&circuits).output().unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stdout)
    );
    let report = std::fs::read_to_string(root.join("REPORT.md")).unwrap();
    assert!(report.contains("**1 of 1 analyses pass.**"), "{report}");
    let _ = std::fs::remove_dir_all(root);
}
