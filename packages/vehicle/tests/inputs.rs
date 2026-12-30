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
