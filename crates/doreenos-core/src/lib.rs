//! DoreenOS core: pure logic, no async. The only I/O is reading layout overrides at start.
#![warn(missing_docs)]
/// Fills a page's view from a frame and its layout.
pub mod builder;
/// The player's own checklists: which steps they moved, hid, reworded, removed or added.
pub mod checklists;
/// The DoreenOS pages a player can be on, and how long each must hold before it shows.
pub mod context;
/// Values DoreenOS works out from the frames over time (fuel burn, jumps, sessions, logs).
pub mod derive;
/// Which page each device shows: auto's pick or its own pinned page.
pub mod device_page;
/// Whether the player is downed, even when the game sends no revive event.
pub mod downed;
/// Whether the player is in a fight, worked out from gunfire, hits, missiles and shields.
pub mod fight;
/// Hand-made telemetry frames for tests and the mock flight.
pub mod frames;
/// The session journal: stats, the event log and the last ship, saved between restarts.
pub mod journal;
/// Page layouts read from TOML and checked against the field catalog.
pub mod layout;
/// What a device's Logbook page asks the PC, and the answers.
pub mod logbook;
/// The messages the PC and the device send each other: one JSON message per WebSocket frame,
/// each with a `"type"` field that says which kind it is.
pub mod protocol;
/// Picks the right page from what the game reports.
pub mod resolver;
/// Scripted scenarios for `--mock` and tests.
pub mod scenarios;
/// Turns raw telemetry frames into simple, typed snapshots.
pub mod snapshot;
/// Warnings that go beyond the banner: the missile frame and the full screen for low oxygen and
/// fuel.
pub mod takeover;
/// What a page shows: ship strip, annunciators and panels, already formatted.
pub mod view;
