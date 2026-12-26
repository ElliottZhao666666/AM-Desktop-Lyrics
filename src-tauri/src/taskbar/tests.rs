use super::*;

#[test]
fn controls_stay_on_primary_monitor() {
    let slot = Slot {
        x: 221,
        y: 1020,
        width: 325,
        height: 60,
        dpi: 120,
        screen: 1920,
        light: false,
    };
    assert_eq!(geometry(slot, false), (221, 1020, 325, 60));
    assert_eq!(geometry(slot, true), (0, 958, 800, 55));
    assert_eq!(
        geometry(
            Slot {
                x: 1570,
                y: 0,
                ..slot
            },
            true
        ),
        (1120, 67, 800, 55)
    );
}
