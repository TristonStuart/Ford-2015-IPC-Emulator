//! Run the public command with only the bundled, redistributable image.
use std::process::{Command, Output};

fn run(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_full_emulator"))
        .args(args)
        .output()
        .unwrap()
}
#[test]
fn timing_selection_reaches_the_same_guest_pattern_and_prints_its_costs() {
    for policy in ["fixed", "core", "board"] {
        let out = run(&["--timing", policy, "--run-ms", "21", "--trace-regions"]);
        let s = String::from_utf8(out.stdout).unwrap();
        assert!(out.status.success(), "{s}");
        assert!(s.contains("PASS synthetic CPU and LCD"));
        assert_eq!(s.contains("Cycles "), policy != "fixed");
        assert!(s.contains("Region PBL") && s.contains("Region BootWindow"));
        assert!(s.contains("122820 foreground pixels"))
    }
}
#[test]
fn missing_targets_and_conflicting_or_unknown_budgets_are_distinct() {
    for (args, reason) in [
        (&["--run-ms", "1", "--steps", "100"][..], "choose either"),
        (&["--timing", "unknown"], "expected fixed, core or board"),
        (
            &["--run-ms", "1", "--break", "reset"],
            "observation ended before reaching reset",
        ),
        (&["--run-ms", "1"], "budget ended before a populated frame"),
        (&["--run-ms", "abc"], "invalid duration"),
    ] {
        let out = run(args);
        let err = String::from_utf8(out.stderr).unwrap();
        assert!(!out.status.success());
        assert!(err.contains(reason), "{err}");
    }
}
#[test]
fn explicit_pc_stop_works_before_a_synthetic_screen() {
    let out = run(&["--timing", "board", "--break", "0x18", "--history", "4"]);
    let s = String::from_utf8(out.stdout).unwrap();
    assert!(out.status.success());
    assert!(s.contains("Break  0x00000018"));
    assert_eq!(s.matches("Recent tick").count(), 4);
    assert!(s.contains("retired 4"));
    assert!(!s.contains("PASS synthetic"))
}

#[test]
fn a_session_can_stream_record_and_finalize_independent_outputs() {
    use std::{io::Write, process::Stdio};
    let root = std::env::temp_dir().join(format!(
        "ipc-session-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir(&root).unwrap();
    let mut child = Command::new(env!("CARGO_BIN_EXE_full_emulator"))
        .current_dir(&root)
        .args([
            "--session",
            "--can-report",
            "frames.csv",
            "--save-physical",
            "chip.bin",
            "--save-dflash",
            "user-data.bin",
            "--eeprom-report",
            "time.csv",
            "--frame",
            "display.bmp",
            "--pwm-report",
            "pwm.csv",
            "--mmio-report",
            "mmio.csv",
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(b"send 1 s 123 0102\nrun 10\nsend 0 x 303 R4\nrun 10\nquit\n")
        .unwrap();
    assert!(child.wait().unwrap().success());
    let input = std::fs::File::open(root.join("frames.csv")).unwrap();
    let log =
        ipc_core::Recording::parse(std::io::BufReader::new(input), ipc_core::REFERENCE_HZ).unwrap();
    assert_eq!(log.len(), 2);
    assert_eq!(log.samples(ipc_core::Channel::Can1)[0].frame.data(), [1, 2]);
    assert!(log.samples(ipc_core::Channel::Can0)[0].frame.is_remote());
    assert_eq!(
        std::fs::metadata(root.join("chip.bin")).unwrap().len(),
        2048
    );
    assert_eq!(
        std::fs::read(root.join("user-data.bin")).unwrap(),
        vec![255; images::DATA_FLASH_SIZE]
    );
    for file in ["display.bmp", "pwm.csv", "mmio.csv", "time.csv"] {
        assert!(std::fs::metadata(root.join(file)).unwrap().len() > 0);
    }
    for file in [
        "display.bmp",
        "pwm.csv",
        "mmio.csv",
        "time.csv",
        "frames.csv",
        "chip.bin",
        "user-data.bin",
    ] {
        std::fs::remove_file(root.join(file)).unwrap()
    }
    std::fs::remove_dir(&root).unwrap();
}

#[test]
fn processor_versions_are_explicit_and_invalid_fields_never_default_to_zero() {
    let out = run(&[
        "--pir", "0x2a", "--pvr", "0123ABcd", "--svr", "0XCAFE", "--break", "0x18",
    ]);
    let text = String::from_utf8(out.stdout).unwrap();
    assert!(out.status.success(), "{text}");
    assert!(
        text.contains("PIR 2a   PVR 0123abcd   SVR 0000cafe"),
        "{text}"
    );
    for args in [
        ["--pir", "100"],
        ["--pvr", "none"],
        ["--svr", "123456789"],
        ["--pvr", "0x"],
    ] {
        assert!(!run(&args).status.success())
    }
}

#[test]
fn profile_check_reports_normalized_slots_without_running_or_creating_output() {
    let dest = std::env::temp_dir().join(format!("ipc-check-output-{}.bmp", std::process::id()));
    assert!(!dest.exists());
    let out = run(&["--check-inputs", "--frame", dest.to_str().unwrap()]);
    assert!(out.status.success());
    let text = String::from_utf8(out.stdout).unwrap();
    assert!(text.contains("Boot    Reset    0x00000008"));
    assert!(text.contains("PBL     Synthetic"));
    assert!(text.contains("ROM     Unknown"));
    assert!(text.contains("PASS input check only."));
    assert!(!text.contains("CPU    PC"));
    assert!(!dest.exists());
    assert!(!run(&["--check-inputs", "--session"]).status.success());
    assert!(
        !run(&["--check-inputs", "--application-only"])
            .status
            .success()
    );
}
