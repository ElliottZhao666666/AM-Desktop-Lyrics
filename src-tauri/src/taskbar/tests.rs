use super::*;

#[test]
fn controls_stay_on_selected_monitor() {
    let slot = Slot {
        x: 221,
        y: 1020,
        width: 325,
        height: 60,
        dpi: 120,
        screen: 1920,
        origin: (0, 0),
        bar: 0,
        light: false,
    };
    let secondary = Slot {
        x: -1900,
        y: -60,
        origin: (-1920, -1080),
        ..slot
    };
    assert_eq!(geometry(secondary, true), (-1920, -115, 800, 55));
    assert_eq!(
        geometry(
            Slot {
                x: -350,
                y: 1080,
                origin: (-1920, 1080),
                ..slot
            },
            true
        ),
        (-800, 1140, 800, 55)
    );
    assert_eq!(geometry(slot, false), (221, 1020, 325, 60));
    assert_eq!(geometry(slot, true), (0, 965, 800, 55));
    assert_eq!(
        geometry(
            Slot {
                x: 1570,
                y: 0,
                ..slot
            },
            true
        ),
        (1120, 60, 800, 55)
    );
}

#[test]
fn taskbar_preferences_are_independent_and_default_to_auto() {
    let mut c: Config = serde_json::from_str("{}").unwrap();
    assert!(!c.enabled && c.double_line && c.width == 0 && c.side == Side::Left);
    assert_eq!(c.monitor, 0);
    c.monitor = 3;
    c.enabled = true;
    c.double_line = false;
    c.width = 260;
    c.block = Align::Right;
    c.lines = Align::Left;
    let saved = serde_json::to_value(c).unwrap();
    assert_eq!(saved["doubleLine"], false);
    assert_eq!(serde_json::from_value::<Config>(saved).unwrap(), c);
}
