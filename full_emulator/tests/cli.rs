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
