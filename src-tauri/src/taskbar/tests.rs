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
    c.enabled = true;
    c.double_line = false;
    c.width = 260;
    c.block = Align::Right;
    c.lines = Align::Left;
    let saved = serde_json::to_value(c).unwrap();
    assert_eq!(saved["doubleLine"], false);
    assert_eq!(serde_json::from_value::<Config>(saved).unwrap(), c);
}
