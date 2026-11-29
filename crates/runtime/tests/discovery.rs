//! Discovery must be safe on any machine, including zero HID devices.
use peripheral_core::{Connection, Source};
use peripheral_runtime::discovery;

#[test]
fn enumeration_never_panics_and_ids_are_unique() {
    let devices = discovery::enumerate();
    let mut ids: Vec<u64> = devices.iter().map(|d| d.id.0).collect();
    ids.sort();
    let before = ids.len();
    ids.dedup();
    assert_eq!(before, ids.len(), "duplicate device ids");
    assert!(devices.len() <= 32, "enumerate must stay bounded");
    for d in &devices {
        assert_eq!(d.connection, Connection::Detected);
        assert_eq!(
            d.source,
            Source::HidReadOnly,
            "enumeration never claims an adapter"
        );
        assert!(d.dpi.is_none(), "enumeration cannot know DPI capabilities");
        assert!(
            d.readings.is_empty(),
            "enumeration must not report readings"
        );
        assert!(
            d.hardware.is_some(),
            "enumerated devices carry their USB ids"
        );
    }
}
