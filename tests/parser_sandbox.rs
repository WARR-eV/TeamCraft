//! The sandbox of the parser child processes (`src/sandbox.rs`, threat model
//! F21): code running in one reaches neither other files, programs, the
//! network nor the server's process.
#![cfg(target_os = "linux")]

use std::{
    io::{Read as _, Write as _},
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

/// Set for the copy of this test binary that puts itself into the sandbox.
const CHILD: &str = "TEAMCRAFT_TEST_SANDBOX_DIR";

fn denied<T>(result: std::io::Result<T>) -> bool {
    result.is_err_and(|e| e.kind() == std::io::ErrorKind::PermissionDenied)
}

/// Runs in the child of [`a_confined_process_reaches_only_its_files`]:
/// plays the attacker and exits with a message when something got through.
#[test]
#[ignore = "started by a_confined_process_reaches_only_its_files"]
fn confined_child() {
    let Some(dir) = std::env::var_os(CHILD).map(PathBuf::from) else {
        return;
    };
    let (input, output, secret) = (dir.join("input"), dir.join("output"), dir.join("secret"));
    let confined = teamcraft::sandbox::confine(&[&input], &[&output]);

    // what a parser needs still works, also on a thread of its own
    assert_eq!(std::fs::read(&input).unwrap(), b"input");
    let target = output.clone();
    std::thread::spawn(move || std::fs::write(target, "result").unwrap())
        .join()
        .unwrap();

    if confined.system_calls {
        assert!(denied(Command::new("/bin/true").status()), "a program");
        assert!(
            denied(std::net::UdpSocket::bind("127.0.0.1:0")),
            "a UDP socket"
        );
        assert!(
            denied(std::net::TcpStream::connect("127.0.0.1:9")),
            "a TCP connection"
        );
        assert!(
            denied(std::os::unix::net::UnixStream::connect(dir.join("sock"))),
            "a Unix socket"
        );
    }
    if confined.files {
        assert!(denied(std::fs::read(&secret)), "another file");
        assert!(denied(std::fs::read("/etc/passwd")), "a system file");
        assert!(
            denied(std::fs::write(dir.join("new"), "x")),
            "a file next to the output"
        );
        assert!(denied(std::fs::write(&input, "x")), "its input");
        assert!(denied(std::fs::remove_file(&secret)), "removing a file");
        let parent = format!("/proc/{}/environ", std::os::unix::process::parent_id());
        assert!(denied(std::fs::read(parent)), "the server's environment");
    }
    println!(
        "confined files={} system_calls={}",
        confined.files, confined.system_calls
    );
}

#[test]
fn a_confined_process_reaches_only_its_files() {
    let dir = std::env::temp_dir().join(format!("tc-sandbox-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&dir).unwrap();
    for (name, content) in [("input", "input"), ("output", ""), ("secret", "secret")] {
        std::fs::write(dir.join(name), content).unwrap();
    }
    let out = Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "confined_child", "--ignored", "--nocapture"])
        .env(CHILD, &dir)
        .output()
        .unwrap();
    let text = format!(
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(out.status.success(), "{text}");
    // seccomp is in every kernel the tests run on; Landlock may be off
    assert!(text.contains("system_calls=true"), "{text}");
    if teamcraft::sandbox::support().starts_with("files") {
        assert!(text.contains("files=true"), "{text}");
    }
    assert_eq!(std::fs::read(dir.join("output")).unwrap(), b"result");
    std::fs::remove_dir_all(&dir).ok();
}

fn status_of(pid: u32) -> String {
    std::fs::read_to_string(format!("/proc/{pid}/status")).unwrap()
}

/// The real `text-extract` child is confined before it reads its input.
#[test]
fn the_text_process_confines_itself_before_reading() {
    let mut child = Command::new(env!("CARGO_BIN_EXE_teamcraft"))
        .args(["text-extract", "--format", "html"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut stdin = child.stdin.take().unwrap();
    stdin.write_all(b"<p>Hello</p>").unwrap();
    // it waits for the end of its input: the filter must already be there
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(20);
    while !status_of(child.id()).contains("Seccomp:\t2") {
        assert!(
            std::time::Instant::now() < deadline,
            "not confined: {}",
            status_of(child.id())
        );
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    assert!(status_of(child.id()).contains("NoNewPrivs:\t1"));
    drop(stdin);
    let mut text = String::new();
    child
        .stdout
        .take()
        .unwrap()
        .read_to_string(&mut text)
        .unwrap();
    assert!(child.wait().unwrap().success());
    assert!(text.contains("Hello"), "{text}");
}

/// The preview child converts inside the sandbox: a STEP model comes out
/// with its signature and mass, and only the named files are written.
#[test]
fn the_preview_process_converts_inside_the_sandbox() {
    let dir = std::env::temp_dir().join(format!("tc-sandbox-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&dir).unwrap();
    let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/cube.step");
    let out = Command::new(env!("CARGO_BIN_EXE_teamcraft"))
        .args(["preview-mesh", "--format", "step", "--input"])
        .arg(&fixture)
        .arg("--output")
        .arg(dir.join("cube.tcm"))
        .arg("--signature")
        .arg(dir.join("cube.sig"))
        .arg("--mass-properties")
        .arg(dir.join("cube.mass"))
        .env_clear()
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    for name in ["cube.tcm", "cube.sig", "cube.mass"] {
        assert!(std::fs::metadata(dir.join(name)).unwrap().len() > 0);
    }
    assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 3);
    std::fs::remove_dir_all(&dir).ok();
}

/// The real `scan-refs` child is confined before it reads its input: it
/// blocks opening a FIFO, and the seccomp filter must already be in force
/// while it waits – the sandbox is set up before the first byte is read.
#[test]
fn the_scan_process_confines_itself_before_reading() {
    let dir = std::env::temp_dir().join(format!("tc-sandbox-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&dir).unwrap();
    let fifo = dir.join("input");
    assert!(
        std::process::Command::new("mkfifo")
            .arg(&fifo)
            .status()
            .unwrap()
            .success(),
        "mkfifo failed"
    );
    let child = Command::new(env!("CARGO_BIN_EXE_teamcraft"))
        .args(["scan-refs", "--format", "solidworks-assembly", "--input"])
        .arg(&fifo)
        .args(["--own-name", "input"])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    // opening a FIFO for reading blocks until a writer appears: the filter
    // must be there while the child waits
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(20);
    while !status_of(child.id()).contains("Seccomp:\t2") {
        assert!(
            std::time::Instant::now() < deadline,
            "not confined: {}",
            status_of(child.id())
        );
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    assert!(status_of(child.id()).contains("NoNewPrivs:\t1"));
    // a writer appears and closes at once: the child reads the FIFO, cannot
    // seek in it and stops with an error – what this test pins is that the
    // filter was already in force while the child waited above
    drop(std::fs::OpenOptions::new().write(true).open(&fifo).unwrap());
    let out = child.wait_with_output().unwrap();
    assert!(!out.status.success(), "an unseekable input is an error");
    assert!(
        String::from_utf8_lossy(&out.stderr).starts_with("Error:"),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    std::fs::remove_dir_all(&dir).ok();
}
