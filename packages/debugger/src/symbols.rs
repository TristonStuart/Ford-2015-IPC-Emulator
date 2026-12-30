//! [OBSERVER OBS-01] Local reference labels for the AJ build only. They do
//! not establish the same function or outcome for a different revision.
pub const AJ_SYMBOLS: &[(u32, &str)] = &[
    (8, "reset"),
    (0x4b90, "PBL main"),
    (0x4902, "handoff routine"),
    (0xdc00, "application entry"),
    (0x921c6, "application main"),
    (0x917c4, "scheduler"),
    (0x7084e, "display setup"),
    (0x71b06, "display interrupt"),
];
