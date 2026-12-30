//! End-to-end tests via the public executable. No external software or
//! firmware images are needed.
use full_emulator::{
    Bench,
    session::{Session, Update, serve},
    synthetic,
};
use images::{Boot, PBL_SIZE};
use ipc_core::{Coverage, Machine};
use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
    process::{Command, Output, Stdio},
};
struct Case(PathBuf);
impl Case {
    fn new(label: &str) -> Self {
        let tick = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let path =
            std::env::temp_dir().join(format!("ipc-test-{label}-{}-{tick}", std::process::id()));
        fs::create_dir(&path).unwrap();
        Self(path)
    }
    fn run(&self, args: &[&str], script: &str) -> Output {
        let mut p = Command::new(env!("CARGO_BIN_EXE_full_emulator"))
            .current_dir(&self.0)
            .args(["--scenario", "-"])
            .args(args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        p.stdin
            .take()
            .unwrap()
            .write_all(script.as_bytes())
            .unwrap();
        p.wait_with_output().unwrap()
    }
    fn bytes(&self, name: impl AsRef<Path>) -> Vec<u8> {
        fs::read(self.0.join(name)).unwrap()
    }
}
impl Drop for Case {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
#[test]
fn the_distributed_example_compares_full_buffers_and_can_across_a_restore() {
    let case = Case::new("lcd");
    let out = case.run(
        &[
            "--artifacts",
            "capture",
            "--can-report",
            "capture/whole.csv",
        ],
        include_str!("../../example_assets/scenarios/lcd.ipc"),
    );
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(String::from_utf8_lossy(&out.stdout).contains("13 checks"));
    assert_eq!(
        case.bytes("capture/whole.csv").split(|&b| b == 10).count(),
        6
    );
    let timeline = String::from_utf8(case.bytes("capture/timeline.tsv")).unwrap();
    assert_eq!(timeline.lines().count(), 4);
    for suffix in ["bmp", "csv", "bin"] {
        assert_eq!(
            case.bytes(format!("capture/002-second.{suffix}")),
            case.bytes(format!("capture/003-repeated.{suffix}"))
        )
    }
    assert_eq!(case.bytes("capture/002-second.bin").len(), 2048);
    let occupied = case.run(&["--artifacts", "capture"], "run 1");
    assert!(!occupied.status.success());
    assert_eq!(timeline.as_bytes(), case.bytes("capture/timeline.tsv"));
}
#[test]
fn comparison_failure_includes_line_and_keeps_final_outputs() {
    let case = Case::new("failure");
    let out = case.run(
        &["--artifacts", "report", "--frame", "last.bmp"],
        "\u{feff}# header\r\nrun 25\r\ncapture image\r\nexpect pc == 0xFF00  # bad expectation\r\n",
    );
    assert!(!out.status.success());
    let stderr = String::from_utf8(out.stderr).unwrap();
    assert!(
        stderr.contains("line 4") && stderr.contains("got 152"),
        "{stderr}"
    );
    let fault = String::from_utf8(case.bytes("report/failure.txt")).unwrap();
    assert!(fault.contains("line 4") && fault.contains("pc=152"));
    assert_eq!(case.bytes("report/failure.bmp"), case.bytes("last.bmp"));
}
#[test]
fn commands_and_captures_cannot_escape_the_output_folder_or_silently_use_stale_replies() {
    let case = Case::new("labels");
    for (i, s) in [
        "run 1\ncapture ../outer",
        "run 10\ncapture one\ncapture one",
        "run 5\nrestore",
        "step 5\nsave\nexpect pc > 0",
        "run 0\nexpect missing != 1",
        "run 0\nexpect tick == @unknown",
        "run 0\ncapture empty\nexpect lcd == @empty",
        "run 0\nquit\nrun 1",
        "run 0\nexpect phase != @unknown.phase",
        "run 0\nexpect pc > string",
        "save\nquit",
    ]
    .iter()
    .enumerate()
    {
        let out = case.run(&["--artifacts", &format!("out{i}")], s);
        assert!(!out.status.success(), "{s}")
    }
    assert!(!case.0.join("outer.txt").exists());
}
#[test]
fn an_expected_model_stop_is_distinct_from_an_unacknowledged_gap_or_guest_reset() {
    let case = Case::new("gap");
    let mut raw = vec![0xff; PBL_SIZE];
    raw[..10].copy_from_slice(&[0, 0x5a, 0, 0x5a, 0, 0, 0, 8, 0, 0x0b]);
    fs::write(case.0.join("synthetic.bin"), raw).unwrap();
    let run = |s| case.run(&["--pbl", "synthetic.bin"], s);
    let failure = run("step 1\nexpect resets == 0\nquit");
    assert!(!failure.status.success());
    assert!(String::from_utf8_lossy(&failure.stderr).contains("UnknownInstruction"));
    assert!(!run("step 1\nreset\nrun 0").status.success());
    assert!(run("step 1\nexpect modelStop == 1").status.success());
    assert!(
        !run("step 1\nexpect modelStop == 1\nstep 1")
            .status
            .success()
    );
    let observed = run(
        "step 1\nexpect modelStop == 1\nexpect pc == 0x008\nexpect ops == 0\nexpect resets == 0\nquit",
    );
    assert!(
        observed.status.success(),
        "{}",
        String::from_utf8_lossy(&observed.stderr)
    );
}
#[test]
fn the_typed_driver_and_stream_transport_agree_for_every_boundary() {
    let make =
        || Bench::new(Machine::new(&synthetic::pattern(), Boot::Reset, Coverage::Strict).unwrap());
    let script = "history 6\nbreak scan\nrun 42\nsave\nsend 0 s 123 12\nchip dflash\ncsv\nrun 25\nrestore\nstep 1\nrun 0\nquit\n";
    let mut reference = Vec::new();
    serve(make(), script.as_bytes(), &mut reference).unwrap();
    let mut own = Session::new(make());
    let mut bytes = Vec::new();
    let mut replies = 0;
    for line in script.lines() {
        match own.submit(line).unwrap() {
            Update::Pending => {}
            Update::Quit => break,
            Update::Reply(reply) => {
                assert_eq!(
                    reply.fields().find(|(k, _)| *k == "width").unwrap().1,
                    "480"
                );
                assert_eq!(reply.display.unwrap().height, 272);
                assert_eq!(reply.failure(), None);
                if replies == 1 {
                    assert_eq!(reply.traffic.len(), 1);
                    assert_eq!(reply.chip.as_deref().unwrap().len(), 65536);
                    assert!(!reply.csv.is_empty());
                }
                reply.write_to(&mut bytes).unwrap();
                replies += 1
            }
        }
    }
    assert_eq!(replies, 4);
    assert_eq!(bytes.len(), reference.len());
    assert!(bytes == reference);
    assert_eq!(own.bench().machine.scans(), 1);
}
