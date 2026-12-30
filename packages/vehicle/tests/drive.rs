use vehicle::{RampTarget, Vehicle};

fn ramp(speed: u16, rpm: u16, ms: u32, brake: bool) -> RampTarget {
    RampTarget {
        speed_centi_kph: speed,
        rpm,
        duration_ms: ms.try_into().unwrap(),
        brake,
    }
}
#[test]
fn ground_speed_status_uses_independent_bits_and_obeys_abs_presence() {
    let mut car = Vehicle {
        speed_centi_kph: 0x2530,
        lateral_centi_g: 60,
        longitudinal_centi_g: -45,
        ..Default::default()
    };
    let speed = car.frame(2).unwrap();
    let first = car.frame(19).unwrap();
    assert_eq!(first, car.frame(39).unwrap());
    assert_eq!(first.id(), 0x76);
    assert_eq!(first.dlc(), 7);
    assert_eq!(first.data()[2] & 0x20, 0x20);
    assert_eq!(&first.data()[5..], &[0x25, 0x30]);
    car.abs.speed_status = false;
    car.abs.ground_speed = Some(0x1203);
    let other = car.frame(19).unwrap();
    assert_eq!(first.data()[2] ^ other.data()[2], 0x20);
    assert_eq!(&first.data()[3..5], &other.data()[3..5]);
    assert_eq!(&other.data()[5..], &[0x12, 3]);
    assert_eq!(car.frame(2), Some(speed));
    car.abs_online = false;
    assert!(car.frame(19).is_none());
    assert!(car.frame(33).is_none());
    assert_eq!(car.frame(2), Some(speed));
    car.abs_online = true;
    car.ignition = false;
    assert_eq!(car.ground_speed(), 0);
}
#[test]
fn pedal_state_and_status_are_independent_of_brake_warning() {
    let mut car = Vehicle::default();
    let released = car.frame(33).unwrap();
    assert_eq!(released.id(), 0x108);
    assert_eq!(released.data(), [0, 4, 0, 0, 0x40, 0, 0, 0]);
    car.brake_warning = true;
    assert_eq!(car.frame(33), Some(released));
    car.pedal = true;
    assert_eq!(car.frame(33).unwrap().data(), [0, 4, 0, 0, 0x80, 0, 0, 0]);
    car.abs.pedal_status = false;
    assert_eq!(car.frame(33).unwrap().data(), [0, 0, 0, 0, 0x80, 0, 0, 0]);
}
#[test]
fn interpolation_has_exact_endpoints_and_distance_does_not_depend_on_slicing() {
    let mut v = Vehicle {
        rpm: 850,
        consumption_tenths: 100,
        ..Default::default()
    };
    v.start_ramp(400, ramp(7200, 4850, 4000, false));
    let mut coarse = v.clone();
    assert_eq!(v.longitudinal_centi_g, 51);
    for t in 401..=2400 {
        v.advance(t)
    }
    assert_eq!((v.speed_centi_kph, v.rpm), (3600, 2850));
    assert_eq!(v.ramp().unwrap().remaining_ms(2400), 2000);
    for t in 2401..=4400 {
        v.advance(t)
    }
    coarse.advance(4400);
    assert_eq!((v.speed_centi_kph, v.rpm), (7200, 4850));
    assert!(v.ramp().is_none());
    assert_eq!(v.longitudinal_centi_g, 0);
    // Area under 0..72 km/h in 4 seconds is 40 metres.
    assert_eq!(v.frame(4407).unwrap().data()[5], 200);
    assert_eq!(v.frame(4407).unwrap().data()[7], 160);
    assert_eq!(coarse.frame(4407), v.frame(4407));
    v.start_ramp(4400, ramp(0, 850, 4000, true));
    let mut coarse = v.clone();
    for t in 4401..=9420 {
        v.advance(t)
    }
    coarse.advance(9420);
    assert_eq!(v.frame(9447), coarse.frame(9447));
    assert_eq!(v.frame(9447).unwrap().data()[5], 144);
    assert_eq!(v.speed_centi_kph, 0);
    assert!(!v.pedal);
}
#[test]
fn replacing_or_canceling_preserves_current_motion_and_restores_manual_inputs() {
    let mut v = Vehicle {
        speed_centi_kph: 10_000,
        rpm: 3000,
        longitudinal_centi_g: 12,
        ..Default::default()
    };
    v.start_ramp(0, ramp(0, 800, 5000, true));
    v.advance(1250);
    assert_eq!(
        (v.speed_centi_kph, v.rpm, v.longitudinal_centi_g, v.pedal),
        (7500, 2450, -57, true)
    );
    v.start_ramp(1250, ramp(10_000, 3250, 2500, false));
    assert!(!v.pedal);
    assert_eq!(v.longitudinal_centi_g, 28);
    v.advance(2500);
    v.stop_ramp();
    v.advance(6900);
    assert_eq!(
        (v.speed_centi_kph, v.rpm, v.longitudinal_centi_g),
        (8750, 2850, 12)
    );
    v.start_ramp(6900, ramp(0, 850, 5000, true));
    v.ignition = false;
    v.advance(7000);
    assert!(!v.pedal);
    assert_eq!(v.longitudinal_centi_g, 12);
    assert!(v.ramp().is_none());
}
#[test]
fn extreme_inputs_and_end_time_math_do_not_overflow() {
    let mut v = Vehicle::default();
    v.start_ramp(0, ramp(u16::MAX, u16::MAX, u32::MAX, false));
    v.advance(u64::from(u32::MAX));
    assert_eq!(v.speed_centi_kph, u16::MAX);
    v.start_ramp(u64::from(u32::MAX), ramp(0, 0, 1, true));
    assert!(v.longitudinal_centi_g < 0);
    v.advance(u64::MAX);
    assert_eq!(v.speed_centi_kph, 0);
}
