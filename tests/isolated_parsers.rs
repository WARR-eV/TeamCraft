//! The `teamcraft parse-file` child itself (#659): the real binary, its
//! sandbox and its limits, answers like the parsers called directly.

use std::{
    io::Write,
    process::{Command, Stdio},
};

use teamcraft::isolated::Job;

fn child(job: &Job, input: Option<&std::path::Path>, stdin: &[u8]) -> std::process::Output {
    let mut command = Command::new(env!("CARGO_BIN_EXE_teamcraft"));
    command
        .arg("parse-file")
        .arg("--job")
        .arg(serde_json::to_string(job).unwrap())
        .arg("--max-memory-bytes")
        .arg(job.memory_bytes().to_string());
    if let Some(input) = input {
        command.arg("--input").arg(input);
    }
    let mut child = command
        .env_clear()
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child.stdin.take().unwrap().write_all(stdin).unwrap();
    child.wait_with_output().unwrap()
}

#[test]
fn the_child_reads_a_stored_file() {
    let dir = std::env::temp_dir().join(format!("tc-parse-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("stored");
    std::fs::write(&path, "Mass flow 2.25 kg/s\n").unwrap();
    let job = Job::TextIndex {
        filename: "run.log".into(),
    };
    let out = child(&job, Some(&path), b"");
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let text: String = serde_json::from_slice(&out.stdout).unwrap();
    assert!(text.contains("2.25"), "{text:?}");

    let missing = child(&job, Some(&dir.join("missing")), b"");
    assert!(!missing.status.success());
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn the_child_reads_uploaded_bytes_from_standard_input() {
    let job = Job::CsvGrid {
        filename: "bom.csv".into(),
    };
    let out = child(&job, None, b"part number;qty\nA-1;2\n");
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let grid: Result<Vec<Vec<String>>, String> = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(grid.unwrap()[1], ["A-1", "2"]);
}
