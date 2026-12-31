use full_emulator::{Bench, session, synthetic};
use images::{Boot, Encoding, ImageSet, Slot};
use ipc_core::{Channel, Coverage, Frame, Machine, Node};
use vehicle::Vehicle;

fn make(input: &ImageSet) -> Bench {
    let mut b = Bench::new(Machine::new(input, Boot::Reset, Coverage::Strict).unwrap());
    b.vehicle = Some(Vehicle::default());
    b
}
fn packets(data: &[u8]) -> Vec<(&str, &[u8])> {
    let mut out = vec![];
    let mut rest = data;
    while !rest.is_empty() {
        let n = u32::from_be_bytes(rest[..4].try_into().unwrap()) as usize;
        let h = std::str::from_utf8(&rest[4..4 + n]).unwrap();
        assert!(h.starts_with("IPC1 "));
        let pixels = h
            .split_ascii_whitespace()
            .find_map(|s| s.strip_prefix("pixels="))
            .unwrap()
            .parse::<usize>()
            .unwrap();
        let end = 4 + n + pixels;
        out.push((h, &rest[4 + n..end]));
        rest = &rest[end..];
    }
    out
}
#[test]
fn session_accepts_inputs_and_only_emits_new_scans_unless_asked() {
    let script = b"set rpm 1000\nrun 0\nrun 21\nrun 0\nlcd\nstep 1\nquit\n";
    let mut report = Vec::new();
    session::serve(make(&synthetic::pattern()), script.as_slice(), &mut report).unwrap();
    let samples = packets(&report);
    assert_eq!(samples.len(), 4);
    assert!(samples[0].1.is_empty());
    assert_eq!(samples[1].1.len(), 480 * 272 * 4);
    assert!(samples[1].0.contains("Vehicle"));
    assert!(samples[2].1.is_empty());
    assert_eq!(samples[3].1, samples[1].1);
    assert_ne!(samples[2].0, samples[3].0);
}
#[test]
fn checkpoint_restores_a_pending_wire_keyboard_and_display_exactly() {
    let mut report = Vec::new();
    let script=b"run 20\ntap ok\nsend 0 s 123 0405\nsave\nrun 147\nset rpm 5500\nrun 50\nrestore\nrun 147\nquit\n";
    session::serve(make(&synthetic::pattern()), script.as_slice(), &mut report).unwrap();
    let samples = packets(&report);
    assert_eq!(samples[1], samples[3]);
    assert!(samples[1].0.contains("Adapter 123 S 2 0405"));
    assert_ne!(samples[1], samples[2]);
}
#[test]
fn machine_clones_share_only_immutable_images() {
    let mut images = synthetic::pattern();
    images
        .put(Slot::Eeprom(Encoding::Physical), &[0x42; 2048])
        .unwrap();
    let mut a = make(&images);
    let mut b = a.clone();
    a.machine.drive_pin(8, true);
    a.machine.enqueue(
        Channel::Can0,
        Node::Adapter,
        Frame::new(33, &[1, 2]).unwrap(),
    );
    a.traffic = Some(Vec::new());
    b.traffic = Some(Vec::new());
    for session in [&mut a, &mut b] {
        session.run_ms(16).unwrap();
    }
    assert_ne!(a.traffic, b.traffic);
    assert_eq!(a.display, b.display);
}
#[test]
fn invalid_input_fails_explicitly() {
    for line in [
        "send 0 s 800 AA",
        "send 2 x 1 FF",
        "send 0 s 12 0",
        "set pcm 2",
        "tap invalid",
        "restore",
        "analog 42 22",
    ] {
        let mut out = Vec::new();
        assert!(session::serve(make(&synthetic::pattern()), line.as_bytes(), &mut out).is_err());
    }
}

#[test]
fn synthetic_lcd_does_not_masquerade_as_a_diagnostic_ecu() {
    let mut out = Vec::new();
    let script = b"ft open\nft 415445300d\nrun 0\nft 303130300d\nrun 205\nft close\nrun 0\n";
    let mut bench = make(&synthetic::pattern());
    bench.vehicle = None;
    session::serve(bench, script.as_slice(), &mut out).unwrap();
    let samples = packets(&out);
    assert!(samples[0].0.contains("ft=ELM"));
    assert!(samples[0].0.contains(":415445300D4F4B0D0D3E"));
    assert!(
        samples[1]
            .0
            .contains("Adapter 7DF S 8 0201000000000000 Inactive")
    );
    assert!(samples[1].0.contains(":4E4F20444154410D0D3E"));
    assert!(!samples[2].0.contains("ft="));
}

#[test]
fn virtual_peer_acknowledgements_are_per_wire_and_checkpointed() {
    let mut report = Vec::new();
    let script = b"ack 0 0\nsave\nrun 1\nack 0 1\nack 1 0\nrun 1\nrestore\nrun 1\nquit\n";
    session::serve(make(&synthetic::pattern()), script.as_slice(), &mut report).unwrap();
    let samples = packets(&report);
    assert!(samples[0].0.contains(" ack0=0 ") && samples[0].0.contains(" ack1=1 "));
    assert!(samples[1].0.contains(" ack0=1 ") && samples[1].0.contains(" ack1=0 "));
    assert_eq!(samples[0], samples[2])
}

#[test]
fn a_local_tx_fault_does_not_alter_peer_ack_and_checkpoints_are_per_channel() {
    let mut report = Vec::new();
    let script =
        b"tx-fault 0 1\nsave\nrun 1\ntx-fault 0 0\ntx-fault 1 1\nrun 1\nrestore\nrun 1\nquit\n";
    session::serve(make(&synthetic::pattern()), script.as_slice(), &mut report).unwrap();
    let s = packets(&report);
    assert!(s[0].0.contains(" txFault0=1 ") && s[0].0.contains(" txFault1=0 "));
    assert!(s[1].0.contains(" txFault0=0 ") && s[1].0.contains(" txFault1=1 "));
    for (h, _) in &s {
        assert!(h.contains(" ack0=1 ") && h.contains(" ack1=1 "));
        assert!(h.contains(" bitErr0=0 busOff0=0 offCount0=0 recoveries0=0 idleGroups0=0 "));
    }
    assert_eq!(s[0], s[2]);
}

#[test]
fn a_saved_stop_restores_registers_and_pc_history_without_a_second_fetch() {
    let mut report = Vec::new();
    let commands =
        b"history 4\nbreak 0x18\nrun 5\nsave\nrun 0\nstep 1\nrestore\nrun 0\nstep 1\nquit\n";
    session::serve(
        make(&synthetic::pattern()),
        commands.as_slice(),
        &mut report,
    )
    .unwrap();
    let s = packets(&report);
    assert!(s[0].0.contains(" stopped=0x00000018 "));
    assert!(
        s[0].0
            .contains(" recent=00000008@0@0,0000000C@16@1,00000010@32@2,00000014@48@3")
    );
    assert!(s[0].0.contains(" r31="));
    assert_eq!(s[1], s[3]);
    assert_eq!(s[2], s[4]);
    assert!(s[2].0.contains(" ops=5 pc=28 "));
    assert!(!s[2].0.contains(" stopped="))
}
#[test]
fn a_session_rejects_oversize_history_and_invalid_breakpoints() {
    for input in ["history 4097\n", "break fff\n", "break garbage\n"] {
        assert!(session::serve(make(&synthetic::pattern()), input.as_bytes(), Vec::new()).is_err());
    }
}

#[test]
fn explicit_chip_copy_is_one_reply_in_selected_polarity_and_restore_never_repeats_it() {
    let mut input = synthetic::pattern();
    let mut bytes = [0u8; images::CHIP_SIZE];
    bytes[..4].copy_from_slice(&[0x12, 0x34, 0x56, 0x78]);
    input.put(Slot::Eeprom(Encoding::Logical), &bytes).unwrap();
    let mut out = Vec::new();
    let script = b"chip logical\nsave\nrun 20\nrestore\nrun 0\nchip physical\nrun 0\nquit\n";
    session::serve(make(&input), script.as_slice(), &mut out).unwrap();
    let mut rest = out.as_slice();
    for encoding in ["Logical", "", "Physical"] {
        let n = u32::from_be_bytes(rest[..4].try_into().unwrap()) as usize;
        let header = std::str::from_utf8(&rest[4..4 + n]).unwrap();
        let len = header
            .split_whitespace()
            .find_map(|s| s.strip_prefix("pixels="))
            .unwrap()
            .parse::<usize>()
            .unwrap();
        rest = &rest[4 + n + len..];
        if encoding.is_empty() {
            assert!(!header.contains("chipBytes="));
            continue;
        }
        assert!(header.contains(&format!("chipBytes=2048 chipFormat={encoding}")));
        let expected = if encoding == "Logical" {
            bytes
        } else {
            bytes.map(|v| !v)
        };
        assert_eq!(rest[..2048], expected);
        rest = &rest[2048..];
    }
    assert!(rest.is_empty());
}

#[test]
fn estimated_board_timing_restores_the_pipeline_and_read_buffers() {
    let mut a = make(&synthetic::pattern());
    a.machine.set_timing(ipc_core::Timing::Board);
    let mut report = Vec::new();
    let commands = b"run 1\nsave\nrun 19\nrestore\nrun 19\nquit\n";
    session::serve(a, commands.as_slice(), &mut report).unwrap();
    let s = packets(&report);
    assert_eq!(s[1], s[2]);
    assert!(s[1].0.contains(" timing=board "));
    assert!(s[1].0.contains(" flashWait=20 bridgeWait=20 "));
    assert!(!s[1].1.is_empty())
}

#[test]
fn csv_capture_matches_streamed_report_across_variable_slices_and_chip_output() {
    let mut stream = Vec::new();
    let mut wire = Vec::new();
    let script = b"chip physical\ncsv\nrun 8\ncsv\nrun 17\ncsv\nrun 4\nrun 0\nquit\n";
    let last = session::serve_recorded(
        make(&synthetic::pattern()),
        script.as_slice(),
        &mut wire,
        Some(&mut stream),
    )
    .unwrap();
    let mut bytes = wire.as_slice();
    let mut joined = Vec::new();
    for i in 0..4 {
        let n = u32::from_be_bytes(bytes[..4].try_into().unwrap()) as usize;
        let header = std::str::from_utf8(&bytes[4..4 + n])
            .unwrap()
            .lines()
            .next()
            .unwrap();
        let field = |key: &str| {
            header
                .split_whitespace()
                .find_map(|x| x.strip_prefix(key))
                .unwrap_or("0")
                .parse::<usize>()
                .unwrap()
        };
        let count = field("csvBytes=");
        bytes = &bytes[4 + n + field("pixels=") + field("chipBytes=")..];
        if i == 3 {
            assert_eq!(count, 0);
            assert!(!header.contains("csvRows="));
            continue;
        }
        let csv = &bytes[..count];
        let first = csv.iter().position(|b| *b == b'\n').unwrap();
        assert_eq!(&csv[..first], ipc_core::CAN_HEADER.as_bytes());
        assert_eq!(
            csv.iter().filter(|&&b| b == b'\n').count(),
            field("csvRows=") + 1
        );
        joined.extend_from_slice(if i == 0 { csv } else { &csv[first + 1..] });
        bytes = &bytes[count..]
    }
    assert!(bytes.is_empty());
    assert_eq!(joined, stream);
    let log = ipc_core::Recording::parse(&stream[..], ipc_core::REFERENCE_HZ).unwrap();
    assert!(log.len() > 5);
    assert_eq!(last.machine.cycles(), 29 * 64000);
}

#[test]
fn restoring_a_checkpoint_does_not_repeat_an_export_request() {
    let mut wire = Vec::new();
    let script = b"csv\nsave\nrun 4\nrestore\nrun 4\nquit\n";
    session::serve(make(&synthetic::pattern()), script.as_slice(), &mut wire).unwrap();
    let raw = String::from_utf8_lossy(&wire);
    assert_eq!(raw.matches(" csvBytes=").count(), 1);
    assert_eq!(raw.matches(ipc_core::CAN_HEADER).count(), 1)
}

#[test]
fn external_key_off_timer_round_trips_in_a_session_snapshot() {
    let script = b"set ignition 0\nset quietAfter 5\nrun 4\nsave\nrun 4\nset quietAfter -1\nrun 4\nrestore\nrun 4\nquit\n";
    let mut report = Vec::new();
    session::serve(make(&synthetic::pattern()), script.as_slice(), &mut report).unwrap();
    let result = packets(&report);
    assert!(result[0].0.contains("quietAfter=5 busQuiet=0"));
    assert!(result[1].0.contains("quietAfter=5 busQuiet=1"));
    assert!(result[2].0.contains("quietAfter=-1 busQuiet=0"));
    assert_eq!(result[1], result[3]);
}

#[test]
fn standby_and_external_wake_are_distinct_debug_boundaries() {
    let mut b = make(&synthetic::standby());
    b.vehicle = None;
    let script = b"break standby\nrun 20\nsave\nstep 500\nrun 100\nbreak reset\nsend 1 s 321 22\nrun 5\nrestore\nbreak reset\nsend 1 s 321 22\nrun 5\nquit\n";
    let mut out = Vec::new();
    session::serve(b, script.as_slice(), &mut out).unwrap();
    let rows = packets(&out);
    assert_eq!(rows.len(), 5);
    assert!(rows[0].0.contains("stopped=standby"));
    assert!(rows[0].0.contains("standby=1 sleeps=1 wkpu=0"));
    for (hdr, pixels) in &rows[..3] {
        assert!(hdr.contains("ops=45 "));
        assert!(hdr.contains("phase=Standby "));
        assert!(pixels.is_empty());
    }
    for (hdr, _) in &rows[3..] {
        assert!(hdr.contains("wakeFlags=32"));
        assert!(hdr.contains("pc=8 "));
        assert!(hdr.contains("stopped=reset"));
        assert!(hdr.contains("reset=StandbyWake"));
    }
}

#[test]
fn a_user_array_snapshot_is_one_shot_and_distinct_from_eeprom() {
    let mut input = synthetic::pattern();
    let bytes: Vec<_> = (0..images::DATA_FLASH_SIZE)
        .map(|i| (i / 16) as u8)
        .collect();
    input.put(Slot::DataFlash, &bytes).unwrap();
    let mut output = Vec::new();
    session::serve(
        make(&input),
        b"chip dflash\nsave\nrun 0\nrestore\nrun 0\nquit\n".as_slice(),
        &mut output,
    )
    .unwrap();
    let n = u32::from_be_bytes(output[..4].try_into().unwrap()) as usize;
    let fields = std::str::from_utf8(&output[4..4 + n]).unwrap();
    assert!(fields.contains("chipBytes=65536 chipFormat=DataFlash"));
    assert!(fields.contains("dflashPhase=Idle"));
    for name in ["cflash0", "cflash1"] {
        assert!(fields.contains(&format!("{name}Phase=Idle {name}Due=0")));
        assert!(fields.contains(&format!("{name}Waits=0")));
        assert!(!fields.contains(&format!("{name}Changed=")));
    }
    assert_eq!(&output[4 + n..4 + n + bytes.len()], bytes.as_slice());
    let rest = packets(&output[4 + n + bytes.len()..]);
    assert_eq!(rest.len(), 1);
    assert!(!rest[0].0.contains("chipBytes"));
}

#[test]
fn sensor_values_round_trip_and_auto_follows_future_coolant_changes() {
    let script=b"set coolant 70\nset head 65\nset oil 20\nset trans 55\nset boost -600\nset oilLow 1\nset idleStatus 2\nsave\nrun 0\nset head auto\nset oil auto\nset trans auto\nset coolant 80\nset boost 500\nset oilLow 0\nset idleStatus 0\nrun 0\nrestore\nrun 0\nquit\n";
    let mut out = Vec::new();
    session::serve(make(&synthetic::pattern()), script.as_slice(), &mut out).unwrap();
    let rows = packets(&out);
    assert!(
        rows[0]
            .0
            .contains("headC=65 oilC=20 transC=55 boost=-600 oilLow=1 idleStatus=2")
    );
    assert!(
        rows[1]
            .0
            .contains("headC=85 oilC=82 transC=74 boost=500 oilLow=0 idleStatus=0")
    );
    assert_eq!(rows[0], rows[2]);
}
#[test]
fn out_of_field_sensor_values_are_reported_to_the_session_host() {
    for command in [
        "set head -61",
        "set oil 196",
        "set trans -80",
        "set boost -2069",
        "set boost 6124",
        "set oilLow 2",
        "set idleStatus 3",
        "set boost auto",
        "analog 36 1024",
    ] {
        let script = format!("{command}\nrun 0\n");
        let result = session::serve(make(&synthetic::pattern()), script.as_bytes(), Vec::new());
        assert!(result.is_err(), "{command}");
    }
}

#[test]
fn drive_checkpoint_holds_the_actual_timeline_and_restores_the_same_wire() {
    use session::{Session, Update};
    let mut ui = Session::new(make(&synthetic::pattern()));
    for cmd in [
        "set rpm 1000",
        "set lon 35",
        "set ground 1212",
        "ramp 4000 1600 40 brake",
        "run 20",
        "save",
    ] {
        ui.submit(cmd).unwrap();
    }
    let car = ui.bench().vehicle.as_ref().unwrap();
    assert_eq!(
        (car.speed_centi_kph, car.rpm, car.ground_speed(), car.pedal),
        (2000, 1300, 1212, true)
    );
    for cmd in [
        "ramp 1 1 0",
        "ramp bad 6 10",
        "set speed -1",
        "set ground 70000",
        "set pedal -1",
    ] {
        assert!(ui.submit(cmd).is_err());
    }
    assert!(ui.bench().vehicle.as_ref().unwrap().ramp().is_some());
    let mut finish = |restore: bool| {
        if restore {
            ui.submit("restore").unwrap();
        }
        ui.submit("csv").unwrap();
        let Update::Reply(reply) = ui.submit("run 20").unwrap() else {
            panic!()
        };
        assert!(
            reply
                .header
                .contains(" road=4000 rpm=1600 ground=1212 groundAuto=0 ")
        );
        assert!(reply.header.contains(" pedal=0 lat=0 lon=35 "));
        assert!(reply.header.contains(" rampLeft=0 "));
        assert!(!reply.csv.is_empty());
        reply.csv
    };
    assert_eq!(finish(false), finish(true));
}
#[test]
fn manual_drive_edits_stop_only_the_inputs_owned_by_a_ramp() {
    let mut ui = session::Session::new(make(&synthetic::pattern()));
    for cmd in [
        "set rpm 1200",
        "set lon 11",
        "ramp 8000 2800 80 brake",
        "run 20",
        "set ground 900",
        "set pedalStatus 0",
        "set speedStatus 0",
        "set lat -30",
        "set belt 1",
    ] {
        ui.submit(cmd).unwrap();
    }
    assert!(ui.bench().vehicle.as_ref().unwrap().ramp().is_some());
    ui.submit("set speed 1250").unwrap();
    ui.submit("set ground auto").unwrap();
    ui.submit("run 80").unwrap();
    let v = ui.bench().vehicle.as_ref().unwrap();
    assert!(v.ramp().is_none());
    assert_eq!(
        (v.ground_speed(), v.rpm, v.pedal, v.longitudinal_centi_g),
        (1250, 1600, false, 11)
    );
    assert!(!v.abs.speed_status && !v.abs.pedal_status && v.belt);
    ui.submit("ramp 0 800 60 brake").unwrap();
    ui.submit("ramp stop").unwrap();
    assert!(!ui.bench().vehicle.as_ref().unwrap().pedal);
    ui.submit("ramp 0 800 60 brake").unwrap();
    ui.submit("set ignition 0").unwrap();
    assert!(ui.bench().vehicle.as_ref().unwrap().ramp().is_none());
    assert!(ui.submit("ramp 1 800 60").is_err());
}

#[test]
fn events_have_separate_depth_and_checkpoint_sequence() {
    let commands=b"events 6\nrun 24\nsave\nreset\nrun 24\nrestore\nreset\nrun 24\nevents 1\nrun 0\nevents 0\nrun 0\nquit\n";
    let mut bytes = Vec::new();
    session::serve(make(&synthetic::pattern()), commands.as_slice(), &mut bytes).unwrap();
    let observations = packets(&bytes);
    assert!(
        observations[0]
            .0
            .contains(" eventDepth=6 eventTotal=2 eventDropped=0 ")
    );
    assert!(observations[0].0.contains("@LCD@Populated@1@-"));
    assert!(observations[1].0.contains("@Reset@Host@8@-"));
    assert_eq!(observations[1], observations[2]);
    assert!(
        observations[3]
            .0
            .contains(" eventDepth=1 eventTotal=5 eventDropped=4 ")
    );
    assert!(!observations[4].0.contains("eventLog="));
    assert!(
        observations
            .iter()
            .all(|(header, _)| header.contains(" history=0 "))
    );
    let mut session = session::Session::new(make(&synthetic::pattern()));
    assert!(session.submit("events 257").is_err());
}

#[test]
fn an_event_observer_does_not_change_the_processor_scanout_or_wire() {
    let mut a = make(&synthetic::pattern());
    let mut b = a.clone();
    a.traffic = Some(Vec::new());
    b.traffic = Some(Vec::new());
    b.set_event_depth(32);
    a.run_ms(45).unwrap();
    for _ in 0..45 {
        b.run_ms(1).unwrap();
    }
    assert_eq!(a.machine.cycles(), b.machine.cycles());
    assert_eq!(a.machine.retired(), b.machine.retired());
    assert_eq!(a.machine.regs(), b.machine.regs());
    assert_eq!(a.machine.scans(), b.machine.scans());
    assert_eq!(a.display.unwrap().rgba, b.display.unwrap().rgba);
    assert_eq!(a.traffic, b.traffic);
}

#[test]
fn device_observation_is_opt_in_and_matches_without_changing_execution() {
    let run = |prefix: &str| {
        let mut output = Vec::new();
        let script = format!("{prefix}events 16\nhistory 8\nrun 0\nrun 25\nrun 25\nquit\n");
        session::serve(make(&synthetic::pattern()), script.as_bytes(), &mut output).unwrap();
        output
    };
    let observed = run("devices on\n");
    let plain = run("");
    let fields = |h: &str| {
        h.lines()
            .next()
            .unwrap()
            .split_ascii_whitespace()
            .skip(1)
            .map(|pair| {
                let (k, v) = pair.split_once('=').unwrap();
                (k.to_owned(), v.to_owned())
            })
            .collect::<std::collections::BTreeMap<_, _>>()
    };
    let samples = packets(&observed);
    let base = packets(&plain);
    assert_eq!(samples.len(), 3);
    assert_eq!(samples.len(), base.len());
    for ((header, pixels), (reference, original)) in samples.into_iter().zip(base) {
        assert_eq!(pixels, original);
        assert_eq!(
            header.lines().skip(1).collect::<Vec<_>>(),
            reference.lines().skip(1).collect::<Vec<_>>()
        );
        let mut f = fields(header);
        let map = f.remove("deviceMap").unwrap();
        for row in map.split(',') {
            let mut items = row.split('@');
            assert!(!items.next().unwrap().is_empty());
            let key = items.next().unwrap();
            let addr = items.next().unwrap().parse::<u32>().unwrap();
            let bits = items.next().unwrap().parse::<u8>().unwrap();
            assert!(items.next().is_none());
            assert_eq!(key.starts_with("GATE_"), bits == 1);
            assert_eq!(addr == 0, bits == 1);
            assert!(matches!(bits, 1 | 16 | 32));
            let value = f
                .remove(key)
                .unwrap_or_else(|| panic!("missing or duplicate {key}"));
            assert!(value.parse::<u64>().unwrap() < (1_u64 << bits));
        }
        assert_eq!(f, fields(reference));
    }
}

#[test]
fn device_layout_survives_restore_and_skips_the_unavailable_adc_slot() {
    let script = b"save\ndevices on\nrestore\nrun 0\ndevices off\nrestore\nrun 0\nquit\n";
    let mut data = vec![];
    session::serve(make(&synthetic::pattern()), script.as_slice(), &mut data).unwrap();
    let frames = packets(&data);
    let (on, off) = (frames[0].0, frames[1].0);
    for key in [
        "RGM_DES=32768",
        "ADC_MCR=1",
        "ADC_CDR41=0",
        "ADC_CDR43=0",
        "ADC_CDR71=0",
        "GATE_EMIOS0=",
        "CAN1_ECR=",
        "PIT3_CVAL=",
        "deviceMap=",
    ] {
        assert!(on.contains(key), "{key}");
        assert!(!off.contains(key), "{key}");
    }
    assert!(!on.contains("ADC_CDR42"));
    assert!(!on.contains("ADC_CDR72"));
    assert!(!on.contains("ADC_CDR63"));
}

#[test]
fn mycolor_subscription_is_passive_and_the_request_lives_in_the_checkpoint() {
    use vehicle::mycolor::{Choice, MyColor};
    let mut observed = make(&synthetic::pattern());
    observed.mycolor = Some(MyColor {
        tick: 0,
        ambient: Choice::Custom([3, 5, 1]),
        low: true,
        gauge: Choice::Preset(6),
    });
    let mut result = vec![];
    session::serve(
        observed,
        b"run 0\nmycolor on\nrun 0\nsave\nreset\nrun 0\nrestore\nrun 0\nmycolor off\nrun 0\nquit\n"
            .as_slice(),
        &mut result,
    )
    .unwrap();
    let replies = packets(&result);
    assert_eq!(replies.len(), 5);
    for index in [0, 2, 4] {
        assert!(!replies[index].0.contains("colorTick="));
    }
    for index in [1, 3] {
        let header = replies[index].0;
        for field in [
            "ambientColor=8",
            "ambientR=3",
            "ambientG=5",
            "ambientB=1",
            "gaugeColor=6",
            "ambientLow=1",
            "colorTick=0",
            "tick=0",
            "ops=0",
        ] {
            assert!(header.split_whitespace().any(|s| s == field), "{field}");
        }
        assert!(!header.contains("gaugeR="));
    }
}

#[test]
fn day_night_controls_restore_and_raw_requests_remain_available() {
    let script = b"mycolor on\nset panelMode auto\nset dayLevel 4\nset nightLevel 8\nrun 0\nsave\nset parking 1\nrun 0\nset panelMode day\nrun 0\nset dimmer 0\nrun 0\nrestore\nrun 0\nset panelMode night\nrun 0\nset ignition 0\nrun 0\nquit\n";
    let mut out = Vec::new();
    session::serve(make(&synthetic::pattern()), script.as_slice(), &mut out).unwrap();
    let frames = packets(&out);
    assert_eq!(frames.len(), 7);
    for ((packet, _), (mode, level)) in frames.iter().zip([
        ("Auto", 16),
        ("Auto", 8),
        ("Day", 16),
        ("Raw", 0),
        ("Auto", 16),
        ("Night", 8),
        ("Night", 0),
    ]) {
        assert!(packet.contains(&format!("panelMode={mode} dayLevel=4 nightLevel=8")));
        assert!(packet.contains(&format!("panelRequest={level} ")));
        // No elapsed time. A requested value cannot stand in for a
        // delivered frame or a command from the firmware.
        assert!(!packet.contains("panelCode="));
        assert!(!packet.contains("colorTick="));
    }
}

#[test]
fn invalid_panel_settings_do_not_mutate_the_next_bcm_frame() {
    let mut session = session::Session::new(make(&synthetic::pattern()));
    session.submit("set panelMode night").unwrap();
    for bad in [
        "set dayLevel 0",
        "set dayLevel 7",
        "set nightLevel 0",
        "set nightLevel 13",
        "set panelMode bogus",
        "set dimmer 256",
        "ft open 2",
    ] {
        assert!(session.submit(bad).is_err(), "{bad}");
        let car = session.bench().vehicle.as_ref().unwrap();
        assert_eq!(car.dimmer_request(), 12);
        assert_eq!(car.panel.day, 6);
        assert!(session.bench().adapter.is_none());
    }
}

#[test]
fn fr33_connector_defaults_to_can1_and_allows_an_independent_can0_fixture() {
    for (open, wire, expected_rate, count) in [
        ("ft open", Channel::Can1, 500_000, 1),
        ("ft open 1", Channel::Can1, 500_000, 1),
        ("ft open 0", Channel::Can0, 500_000, 1),
        ("ft open", Channel::Can1, 125_000, 0),
    ] {
        let mut bench = make(&synthetic::pattern());
        bench.vehicle = None;
        let mut link = session::Session::new(bench);
        link.submit(open).unwrap();
        // Switch to binary and select pins 3/11, initially at 125 kbit/s.
        link.submit("ft 44584450310d31020104c7").unwrap();
        if expected_rate == 500_000 {
            link.submit("ft 34021506ae").unwrap();
        }
        link.submit("ft 31020201c9").unwrap();
        link.submit("run 0").unwrap();
        link.submit("ft 1006000007203e0084").unwrap();
        let session::Update::Reply(reply) = link.submit("run 10").unwrap() else {
            panic!("no reply")
        };
        assert!(reply.header.contains(&format!(
            "ftHz={expected_rate} ftBus={} ftPins=3/11",
            wire as u8
        )));
        assert_eq!(reply.traffic.len(), count);
        if count == 0 {
            assert!(reply.header.contains("ftMiss=1"));
        } else {
            let t = reply.traffic[0];
            assert_eq!(t.channel, wire);
            assert_eq!(t.transfer.sender, ipc_core::Sender::Adapter);
            assert_eq!(t.transfer.frame.id(), 0x720);
            assert_eq!(t.transfer.frame.data(), [2, 0x3e, 0, 0, 0, 0, 0, 0]);
            assert_eq!(t.outcome, ipc_core::Outcome::Inactive);
        }
        // The synthetic ROM cannot respond. Only a DVI write ACK.
        assert_eq!(
            reply
                .header
                .lines()
                .filter_map(|s| s.strip_prefix(':'))
                .collect::<Vec<_>>(),
            ["200100DE"]
        );
    }
}

#[test]
fn boot_status_needs_retirement_and_follows_reset_and_checkpoint_epochs() {
    let mut input = ImageSet::default();
    let mut pbl = vec![0; Slot::Pbl.capacity()];
    pbl[4..8].copy_from_slice(&(images::PBL_SIZE as u32).to_be_bytes());
    let mut program = vec![0; Slot::Application.capacity()];
    program[0..2].copy_from_slice(&[0xe8, 0]); // se_b .
    input.put(Slot::Pbl, &pbl).unwrap();
    input.put(Slot::Application, &program).unwrap();
    let mut b = make(&input);
    b.observe_boot();
    let mut buf = vec![];
    session::serve(
        b,
        b"run 0\nstep 1\nsave\nreset\nrun 0\nrestore\nrun 0\nquit\n".as_slice(),
        &mut buf,
    )
    .unwrap();
    let rows = packets(&buf);
    assert_eq!(rows.len(), 4);
    for ((header, _), flag) in rows.iter().zip([0, 1, 0, 1]) {
        assert!(header.contains("region=Application"));
        assert!(header.contains(&format!("appExecuted={flag} ")));
        assert!(header.contains("lcdPopulated=0"));
        assert!(header.contains(concat!("workerVersion=", env!("CARGO_PKG_VERSION"))));
    }
    assert!(rows[2].0.contains("bootTicks=0 "));
}

#[test]
fn boot_observation_does_not_change_clock_or_lcd_and_reports_model_faults() {
    let first = make(&synthetic::pattern());
    let mut watcher = first.clone();
    watcher.observe_boot();
    let mut a = vec![];
    let mut b = vec![];
    let script = b"run 80\nquit\n".as_slice();
    session::serve(first, script, &mut a).unwrap();
    session::serve(watcher, script, &mut b).unwrap();
    let (base, image) = packets(&a)[0];
    let (extra, observed) = packets(&b)[0];
    assert_eq!(image, observed);
    assert!(extra.contains("lcdPopulated=1"));
    for field in base.split_ascii_whitespace() {
        assert!(
            extra.split_ascii_whitespace().any(|value| field == value),
            "{field}"
        );
    }

    let mut input = ImageSet::default();
    let mut pbl = vec![0; Slot::Pbl.capacity()];
    pbl[4..8].copy_from_slice(&0x1234_0000u32.to_be_bytes());
    input.put(Slot::Pbl, &pbl).unwrap();
    let mut broken = make(&input);
    broken.observe_boot();
    let mut failure = vec![];
    session::serve(broken, b"step 1\nquit\n".as_slice(), &mut failure).unwrap();
    let header = packets(&failure)[0].0;
    assert!(
        header.contains("faultKind=Unmapped") && header.contains("appExecuted=0"),
        "{header}"
    );
}
