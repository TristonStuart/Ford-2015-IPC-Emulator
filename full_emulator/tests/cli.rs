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

#[test]
fn validation_precedes_loading_or_announcing_a_guest() {
    let help = run(&["--pbl", "missing/nonexistent.bin", "--help"]);
    assert!(help.status.success());
    assert_eq!(help.stdout, include_bytes!("../src/cli/help.txt"));
    assert!(help.stderr.is_empty());
    for (args, reason) in [
        (&["--replay-on", "0"][..], "require --replay-can"),
        (&["--quiet-after-ms", "1"], "requires the virtual vehicle"),
        (
            &[
                "--pbl",
                "missing/nonexistent.bin",
                "--steps",
                "3",
                "--run-ms",
                "10",
            ],
            "choose either",
        ),
        (
            &["--session", "--scenario", "missing.ipc"],
            "choose --session",
        ),
    ] {
        let r = run(args);
        assert!(!r.status.success());
        assert!(r.stdout.is_empty());
        assert!(String::from_utf8(r.stderr).unwrap().contains(reason))
    }
}
#[test]
fn the_same_wheel_tap_and_check_configuration_are_accepted_on_the_command_line() {
    // No hardware is needed to confirm option parsing. Supply a
    // temporary test PBL to select the generated vehicle profile.
    let root = std::env::temp_dir().join(format!("ipc-cli-options-{}", std::process::id()));
    std::fs::create_dir(&root).unwrap();
    let pbl = root.join("test pbl.bin");
    let images = full_emulator::synthetic::pattern();
    std::fs::write(&pbl, images.get(images::Slot::Pbl).unwrap()).unwrap();
    for delay in ["never", "0", "13000"] {
        let out = run(&[
            "--check-inputs",
            "--pbl",
            pbl.to_str().unwrap(),
            "--quiet-after-ms",
            delay,
            "--can0-rate",
            "250000",
            "--can1-rate",
            "500000",
            "--no-ack",
            "0",
            "--tx-fault",
            "1",
            "--keys",
            "right,down,ok",
        ]);
        assert!(out.status.success());
        let text = String::from_utf8(out.stdout).unwrap();
        assert!(text.contains("CAN0    250000 bit/s"));
        assert!(text.contains("CAN1    500000 bit/s"));
        assert!(text.contains("PBL     Raw"));
    }
    std::fs::remove_file(pbl).unwrap();
    std::fs::remove_dir(root).unwrap();
}

#[test]
fn version_works_offline_and_never_opens_a_session() {
    for option in ["--version", "-V"] {
        let out = run(&[option]);
        assert!(out.status.success() && out.stderr.is_empty());
        assert_eq!(
            String::from_utf8(out.stdout).unwrap().trim(),
            concat!("Ford-2015-IPC-Emulator ", env!("CARGO_PKG_VERSION"))
        );
    }
    assert!(!run(&["--version", "--session"]).status.success());
}

#[test]
fn boot_watch_is_explicit_and_does_not_confuse_the_pattern_with_application_code() {
    let opts = ["--boot-status", "--until-screen"];
    let out = run(&opts);
    assert!(out.status.success());
    let report = String::from_utf8(out.stdout).unwrap();
    assert!(report.contains("application code retired=false   populated LCD=true"));
    let plain = run(&["--until-screen"]);
    assert!(
        !String::from_utf8(plain.stdout)
            .unwrap()
            .contains("application code retired=")
    );
}

#[test]
fn gt_example_is_an_explicit_logical_chip_and_rejects_conflicting_inputs() {
    let root = std::env::temp_dir().join(format!("ipc-gt-example-{}", std::process::id()));
    std::fs::create_dir(&root).unwrap();
    let pbl = root.join("synthetic.bin");
    let chip = root.join("chip.bin");
    let blank = root.join("blank.bin");
    let input = full_emulator::synthetic::pattern();
    std::fs::write(&pbl, input.get(images::Slot::Pbl).unwrap()).unwrap();
    let pbl = pbl.to_str().unwrap();
    let selected = run(&["--pbl", pbl, "--eeprom-example", "gt", "--check-inputs"]);
    let text = String::from_utf8(selected.stdout).unwrap();
    assert!(selected.status.success());
    let line = text
        .lines()
        .find(|line| line.starts_with("EEPROM"))
        .unwrap();
    assert_eq!(
        line.split_ascii_whitespace().collect::<Vec<_>>(),
        ["EEPROM", "GT-example", "2048", "45fc0a72"]
    );
    let example = full_emulator::synthetic::GT_EEPROM;
    let export = run(&[
        "--pbl",
        pbl,
        "--eeprom-example",
        "gt",
        "--steps",
        "1",
        "--save-logical",
        chip.to_str().unwrap(),
    ]);
    assert!(export.status.success());
    assert_eq!(std::fs::read(&chip).unwrap(), example.as_slice());
    let erased = run(&[
        "--pbl",
        pbl,
        "--steps",
        "1",
        "--save-logical",
        blank.to_str().unwrap(),
    ]);
    assert!(erased.status.success());
    assert_eq!(std::fs::read(&blank).unwrap(), [0; images::CHIP_SIZE]);
    for flag in ["--eeprom-logical", "--eeprom-physical"] {
        let conflict = run(&[
            "--pbl",
            pbl,
            flag,
            chip.to_str().unwrap(),
            "--eeprom-example",
            "gt",
            "--check-inputs",
        ]);
        assert!(!conflict.status.success());
        assert!(String::from_utf8_lossy(&conflict.stderr).contains("duplicate image"));
    }
    assert!(
        !run(&["--pbl", pbl, "--eeprom-example", "unknown"])
            .status
            .success()
    );
    assert!(!run(&["--eeprom-example", "gt"]).status.success());
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn gt_example_keeps_redundant_options_and_no_vin_shaped_strings() {
    let sample = full_emulator::synthetic::GT_EEPROM;
    assert_eq!(images::crc32(sample), 0x8b416193);
    let options = &sample[0x180 * 2..0x1c8 * 2];
    assert!(options.iter().any(|&byte| byte != 0));
    for group in options.as_chunks::<6>().0 {
        assert_eq!(&group[..2], &group[2..4]);
        assert_eq!(&group[..2], &group[4..6]);
    }
    // Shape check only. The release script also pins the complete reviewed image.
    for mask in [0, 0xff] {
        let mut bytes = sample.map(|b| b ^ mask);
        for _ in 0..2 {
            for (start, stride) in [(0, 1), (0, 2), (1, 2)] {
                let lane = bytes
                    .iter()
                    .copied()
                    .skip(start)
                    .step_by(stride)
                    .collect::<Vec<_>>();
                assert!(
                    !lane
                        .windows(17)
                        .any(|part| part.iter().all(u8::is_ascii_alphanumeric))
                );
            }
            for pair in bytes.as_chunks_mut::<2>().0 {
                pair.swap(0, 1)
            }
        }
    }
}
