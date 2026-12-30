use vehicle::{Button, Vehicle};
#[test]
fn parked_key_on_is_stationary_and_no_brake_warning() {
    let v = Vehicle::default();
    for t in 0..20_000 {
        if let Some(f) = v.frame(t) {
            match f.id() {
                0x204 => assert_eq!(f.data(), [0, 0, 0, 0x40, 0]),
                0x202 => assert_eq!(&f.data()[6..], [0, 0]),
                0x416 => assert_eq!(f.data()[1] & 0x20, 0),
                _ => {}
            }
        }
    }
    let v = Vehicle {
        brake_warning: true,
        ..Default::default()
    };
    assert_eq!(v.frame(13).unwrap().data()[1] & 0x20, 0x20);
}
#[test]
fn wheel_and_module_disconnect_are_separate_inputs() {
    let mut car = Vehicle {
        button: Some(Button::Right),
        ..Default::default()
    };
    let button = car.frame(10);
    assert_eq!(button.unwrap().data(), [4, 0]);
    assert!(car.frame(1).is_some());
    car.pcm_online = false;
    assert!(car.frame(1).is_none());
    assert_eq!(car.frame(10), button);
    car.button = None;
    assert_eq!(car.frame(10).unwrap().data(), [0, 0]);
}

#[test]
fn travel_and_consumption_counters_advance_and_wrap_independently() {
    let mut v = Vehicle {
        rpm: 2000,
        speed_centi_kph: 7200,
        ..Default::default()
    };
    v.advance(0);
    v.advance(1000);
    let f = v.frame(1007).unwrap();
    assert_eq!(f.data()[5], 100);
    assert_eq!(f.data()[7], 80);
    v.advance(2560);
    assert_eq!(v.frame(2567).unwrap().data()[5], 0);
    v.ignition = false;
    v.advance(4000);
    assert_eq!(v.frame(4007).unwrap().data()[5], 0);
}
#[test]
fn flasher_and_pressure_hysteresis_come_from_bcm() {
    let mut v = Vehicle {
        turn: 1,
        ..Default::default()
    };
    v.advance(0);
    assert_eq!(v.frame(5).unwrap().data()[6] & 64, 64);
    v.advance(365);
    assert_eq!(v.frame(365).unwrap().data()[6] & 64, 0);
    v.pressure_kpa[0] = 150;
    v.advance(400);
    assert_eq!(v.frame(408).unwrap().data()[0], 0x34);
    v.pressure_kpa[0] = 175;
    v.advance(440);
    assert_eq!(v.frame(448).unwrap().data()[0], 0x34);
    v.pressure_kpa[0] = 185;
    v.advance(480);
    assert_eq!(v.frame(488).unwrap().data()[0], 0);
}
#[test]
fn readiness_request_ends_on_engine_start_and_does_not_recur_until_key_cycle() {
    let mut v = Vehicle {
        incomplete: true,
        ..Default::default()
    };
    v.advance(0);
    v.advance(18000);
    assert_eq!(v.frame(18006).unwrap().data()[0], 8);
    v.rpm = 800;
    v.advance(18020);
    assert_eq!(v.frame(18026).unwrap().data()[0], 0);
    v.rpm = 0;
    v.advance(18100);
    assert_eq!(v.frame(18106).unwrap().data()[0], 4);
}

#[test]
fn key_off_stops_only_scheduled_senders_and_body_activity_restarts_them() {
    let mut v = Vehicle::default();
    assert_eq!(v.quiet_after_ms, Some(10_000));
    v.quiet_after_ms = Some(5000);
    v.advance(20);
    v.ignition = false;
    v.advance(100);
    v.advance(5099);
    assert!(!v.bus_quiet(5099));
    v.advance(5100);
    assert!(v.bus_quiet(5100));
    assert!((5100..5140).all(|ms| v.frame(ms).is_none()));
    v.driver = true;
    v.advance(7000);
    assert!(v.frame(7001).is_some());
    v.advance(12000);
    assert!(v.bus_quiet(12000));
    v.driver = false;
    v.advance(12001);
    assert!(!v.bus_quiet(12001));
    v.turn = 3;
    v.advance(12002);
    v.advance(90000);
    assert!(!v.bus_quiet(90000));
    v.turn = 0;
    v.advance(90001);
    v.advance(95001);
    assert!(v.bus_quiet(95001));
    v.ignition = true;
    v.advance(95002);
    assert!(!v.bus_quiet(95002));
}

#[test]
fn a_quiet_bus_is_configurable_and_does_not_reconnect_disabled_modules() {
    let mut v = Vehicle {
        ignition: false,
        quiet_after_ms: Some(0),
        pcm_online: false,
        ..Default::default()
    };
    v.advance(1);
    assert!(v.bus_quiet(1));
    v.quiet_after_ms = None;
    v.advance(50001);
    assert!(!v.bus_quiet(50001));
    assert!(v.frame(50001).is_none());
    assert!(v.frame(50010).is_some());
    v.quiet_after_ms = Some(3);
    v.advance(50004);
    assert!(v.bus_quiet(50004));
}

#[test]
fn dimmer_request_tracks_power_without_rewriting_the_selected_level() {
    let mut car = Vehicle {
        dimmer: 12,
        ..Default::default()
    };
    assert_eq!(car.frame(0).unwrap().data()[3], 12);
    car.ignition = false;
    car.advance(1);
    assert_eq!(car.frame(20).unwrap().data()[3], 0);
    car.advance(12000);
    assert!(car.bus_quiet(12000));
    car.hold_dimmer = true;
    car.advance(12020);
    assert_eq!(car.frame(12020).unwrap().data()[3], 12);
    car.hold_dimmer = false;
    car.parking = true;
    car.dimmer = 181;
    assert_eq!(car.frame(12040).unwrap().data()[3], 181);
    car.parking = false;
    car.ignition = true;
    assert_eq!(car.frame(12060).unwrap().data()[3], 181);
}

#[test]
fn independent_gauge_temperatures_preserve_the_automatic_baseline_and_other_lanes() {
    let mut v = Vehicle::default();
    assert_eq!(v.frame(3).unwrap().data(), [150, 152, 0, 0, 3, 0, 0, 0]);
    assert_eq!(
        v.frame(16).unwrap().data(),
        [0, 0, 0, 147, 155, 0x40, 0xa0, 0]
    );
    assert_eq!(v.frame(18).unwrap().data(), [0, 0, 0x40, 144, 0, 0, 0, 0]);
    v.gauges.cylinder_head_c = Some(80);
    v.gauges.engine_oil_c = Some(20);
    v.gauges.transmission_c = Some(55);
    v.coolant_c = 135;
    assert_eq!(v.frame(23).unwrap().data(), [195, 80, 0, 0, 3, 0, 0, 0]);
    assert_eq!(v.frame(16).unwrap().data()[4], 140);
    assert_eq!(v.frame(18).unwrap().data()[3], 115);
    v.gauges.cylinder_head_c = None;
    assert_eq!(v.frame(16).unwrap().data()[4], 200);
    v.coolant_c = i16::MAX;
    assert_eq!(v.frame(16).unwrap().data()[4], 255);
    v.coolant_c = i16::MIN;
    assert_eq!(v.frame(3).unwrap().data()[0], 0);
}
#[test]
fn manifold_pressure_is_signed_and_never_corrupts_head_or_afr() {
    let mut v = Vehicle::default();
    for (request, raw) in [
        (i16::MIN, 0),
        (-600, 1468),
        (0, 2068),
        (500, 2568),
        (3000, 5068),
        (i16::MAX, 8191),
    ] {
        v.gauges.manifold_deci_kpa = request;
        let f = v.frame(16).unwrap();
        assert_eq!(&f.data()[..5], &[0, 0, 0, 147, 155]);
        assert_eq!(u16::from_be_bytes([f.data()[5], f.data()[6]]), raw << 3);
        assert_eq!(f.data()[7], 0);
    }
}
#[test]
fn status_signals_coexist_with_the_mil_and_do_not_stop_the_virtual_engine() {
    let mut v = Vehicle {
        rpm: 870,
        mil_fault: true,
        ..Default::default()
    };
    let rpm = v.frame(1).unwrap();
    v.gauges.oil_pressure_low = true;
    for (mode, byte) in [
        (vehicle::IdleStatus::Clear, 0),
        (vehicle::IdleStatus::Countdown, 1),
        (vehicle::IdleStatus::Stopped, 2),
    ] {
        v.gauges.idle = mode;
        assert_eq!(v.frame(6).unwrap().data(), [4, byte, 4, 0, 0, 0, 0, 0]);
        assert_eq!(v.frame(1).unwrap(), rpm);
    }
}

#[test]
fn panel_auto_uses_disjoint_ranges_and_preserves_the_inactive_setting() {
    use vehicle::PanelMode;
    let mut v = Vehicle::default();
    v.panel.mode = PanelMode::Auto;
    assert_eq!(v.frame(0).unwrap().data()[3], 18);
    for day in 1..=6 {
        v.panel.day = day;
        assert_eq!(v.frame(20).unwrap().data()[3], 12 + day);
        v.parking = true;
        for night in 1..=12 {
            v.panel.night = night;
            assert_eq!(v.frame(40).unwrap().data()[3], night);
        }
        v.parking = false;
        assert_eq!(v.frame(60).unwrap().data()[3], 12 + day);
    }
    v.panel.mode = PanelMode::Night;
    v.panel.night = 7;
    assert_eq!(v.frame(80).unwrap().data()[3], 7);
    v.ignition = false;
    assert_eq!(v.frame(100).unwrap().data()[3], 0);
    v.hold_dimmer = true;
    assert_eq!(v.frame(120).unwrap().data()[3], 7);
    v.parking = true;
    v.hold_dimmer = false;
    v.panel.mode = PanelMode::Day;
    assert_eq!(v.frame(140).unwrap().data()[3], 18);
    v.panel.mode = PanelMode::Raw;
    v.dimmer = 255;
    assert_eq!(v.frame(160).unwrap().data()[3], 255);
}

#[test]
fn cabin_uses_the_delivered_code_from_the_correct_wire_including_playback() {
    use can::{Acknowledgement, Channel, Frame, Outcome, Sender, Traffic, Transmission};
    let mut row = Traffic {
        channel: Channel::Can1,
        transfer: Transmission {
            ack: Acknowledgement::Dominant,
            start: 1,
            end: 12345,
            frame: Frame::new(0x3b3, &[0x40, 0, 0, 17, 0, 0, 0, 0]).unwrap(),
            sender: Sender::Recorded,
            rate: 500_000,
        },
        outcome: Outcome::Received,
        mailbox: Some(2),
        controller_hz: 500_000,
    };
    assert_eq!(vehicle::panel_code(&row), Some(17));
    row.channel = Channel::Can0;
    assert_eq!(vehicle::panel_code(&row), None);
    row.channel = Channel::Can1;
    row.outcome = Outcome::RateMismatch;
    assert_eq!(vehicle::panel_code(&row), None);
    row.outcome = Outcome::Received;
    row.transfer.sender = Sender::Controller(1);
    assert_eq!(vehicle::panel_code(&row), None);
    row.transfer.sender = Sender::Vehicle;
    for frame in [
        Frame::new(0x3b3, &[0; 3]).unwrap(),
        Frame::extended(0x3b3, &[0; 8]).unwrap(),
        Frame::remote(0x3b3, false, 8).unwrap(),
        Frame::new(0x3b4, &[0; 8]).unwrap(),
    ] {
        row.transfer.frame = frame;
        assert_eq!(vehicle::panel_code(&row), None);
    }
}
