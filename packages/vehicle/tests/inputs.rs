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
