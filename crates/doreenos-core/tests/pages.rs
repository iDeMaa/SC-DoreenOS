//! Every page in typical states, checked against `web/src/fixtures/pages.json`.
//! The web renderer is tested against the same file, so the Rust and TypeScript sides can't
//! drift apart. After a deliberate change, rewrite the file with
//! `DOREENOS_UPDATE_FIXTURE=1 cargo test -p doreenos-core --test pages` and review the diff.

use doreenos_core::builder::{self, build, build_with};
use doreenos_core::context::Context;
use doreenos_core::derive::Deriver;
use doreenos_core::frames::{AnnunciatorState, FrameBuilder};
use doreenos_core::layout::Layouts;
use doreenos_core::protocol::View;
use doreenos_core::resolver::Connection;
use doreenos_core::scenarios;
use doreenos_core::snapshot::{QuantumState, Snapshot};
use sc_telemetry_proto::v1::{
    ContractDetails, ContractObjective, QuantumTravelState, TelemetryStreamResponse,
};
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::time::{Duration, Instant};

fn cutlass() -> FrameBuilder {
    FrameBuilder::in_ship("Cutlass Black", "Drake Interplanetary")
        .location("Stanton", "Area18", "ArcCorp", false)
}

/// A short session for the previews: board at Area18, fly to ARC-L1, jump to CRU-L4, land at
/// Port Tressler, walk off. Gives the logs, session stats, debrief and "your ship" something to
/// show.
fn history() -> (Deriver, Instant, i64) {
    let mut d = Deriver::default();
    let start = Instant::now();
    let base: i64 = 1_797_850_000_000;
    let mut t = 0u64;
    let mut feed = |d: &mut Deriver, secs: u64, frame: &dyn Fn(u64) -> FrameBuilder| {
        for i in 0..secs {
            let f = frame(i).build();
            #[allow(clippy::cast_possible_wrap)]
            let wall = base + (t as i64) * 1000;
            d.update(
                Some(&f),
                &Snapshot::from_frame(&f),
                start + Duration::from_secs(t),
                wall,
            );
            t += 1;
        }
    };
    let ship = |place: &'static str| {
        FrameBuilder::in_ship("Cutlass Black", "Drake Interplanetary")
            .location("Stanton", place, "ArcCorp", false)
            .wallet(184_250, 0)
    };
    feed(&mut d, 2, &|_| {
        FrameBuilder::on_foot().location("Stanton", "Area18", "ArcCorp", false)
    });
    feed(&mut d, 5, &|_| ship("Area18").landed().fuel(0.9, 0.7));
    feed(&mut d, 600, &|_| {
        ship("Area18").flying(187.0, 3000.0).fuel(0.85, 0.7)
    });
    feed(&mut d, 5, &|_| {
        ship("ARC-L1")
            .fuel(0.84, 0.7)
            .quantum(QuantumTravelState::Aligning, 1.0, 1.0)
            .jump("CRU-L4", None)
    });
    #[allow(clippy::cast_precision_loss, clippy::cast_possible_truncation)]
    feed(&mut d, 192, &|i| {
        let done = i as f64 / 192.0;
        ship("ARC-L1")
            .fuel(0.84, (0.7 - 0.11 * done) as f32)
            .quantum(QuantumTravelState::Traveling, 1.0, 1.0)
            .jump(
                "CRU-L4",
                Some((31.8e9 * (1.0 - done), (192.0 - done * 192.0) as f32)),
            )
    });
    feed(&mut d, 5, &|_| {
        ship("CRU-L4")
            .fuel(0.84, 0.59)
            .quantum(QuantumTravelState::Cooldown, 0.0, 0.0)
    });
    feed(&mut d, 300, &|_| {
        ship("Port Tressler").flying(120.0, 800.0).fuel(0.80, 0.59)
    });
    feed(&mut d, 3, &|_| {
        ship("Port Tressler")
            .flying(2.0, 1.0)
            .vertical(-1.5, 0.0)
            .fuel(0.79, 0.59)
    });
    feed(&mut d, 5, &|_| {
        ship("Port Tressler").landed().fuel(0.79, 0.59)
    });
    feed(&mut d, 2, &|_| {
        FrameBuilder::on_foot().location("Stanton", "Port Tressler", "Crusader", false)
    });
    #[allow(clippy::cast_possible_wrap)]
    let wall = base + (t as i64) * 1000;
    (d, start + Duration::from_secs(t), wall)
}

/// The page as the session would build it after [`history`]: the page's frame fed for 20 s.
fn with_history(
    frame: &sc_telemetry_proto::v1::TelemetryStreamResponse,
    layout: Option<&doreenos_core::layout::Layout>,
    touchdown: bool,
) -> doreenos_core::view::PageView {
    let (mut d, mut at, mut wall) = history();
    if touchdown {
        // Board, then set down gently just before the page frame (Landed: shutdown phase).
        for _ in 0..3 {
            let f = cutlass().flying(4.0, 2.0).vertical(-0.8, 2.0).build();
            d.update(Some(&f), &Snapshot::from_frame(&f), at, wall);
            at += Duration::from_secs(1);
            wall += 1000;
        }
    }
    for i in 0..20u64 {
        #[allow(clippy::cast_possible_wrap)]
        let w = wall + (i as i64) * 1000;
        d.update(
            Some(frame),
            &Snapshot::from_frame(frame),
            at + Duration::from_secs(i),
            w,
        );
    }
    let mut page = build_with(Some(frame), layout, &d.values());
    page.summary = d.summary(wall + 20_000);
    page
}

fn pages() -> BTreeMap<&'static str, View> {
    let layouts = Layouts::built_in();
    let states = [
        (
            "flight",
            Context::Flight,
            cutlass()
                .flying(212.4, 3480.0)
                .vertical(4.2, 121.0)
                .fuel(0.62, 0.81),
        ),
        (
            "flight_low_fuel",
            Context::Flight,
            cutlass()
                .flying(240.0, 5200.0)
                .fuel(0.18, 0.44)
                .health(0.61, 0.3)
                .power(true, false, true),
        ),
        (
            "approach",
            Context::Approach,
            cutlass()
                .location("Stanton", "Area18", "ArcCorp", true)
                .flying(18.0, 42.0)
                .vertical(-3.1, 302.0)
                .gear(true)
                .lights(true)
                .prox_lamp(AnnunciatorState::MinorFlashing),
        ),
        (
            "landed_preflight",
            Context::Landed,
            cutlass()
                .landed()
                .power(false, false, false)
                .doors(true, false),
        ),
        (
            "landed_shutdown",
            Context::Landed,
            cutlass().landed().power(true, true, false).lights(true),
        ),
        (
            "quantum_aligning",
            Context::Quantum,
            cutlass()
                .nav_mode(true, true)
                .quantum(QuantumTravelState::Aligning, 0.64, 0.9)
                .jump("ArcCorp", None),
        ),
        (
            "quantum_traveling",
            Context::Quantum,
            cutlass()
                .nav_mode(true, true)
                .quantum(QuantumTravelState::Traveling, 1.0, 1.0)
                .jump("ArcCorp", Some((13_600_000_000.0, 75.0)))
                .fuel(0.62, 0.7),
        ),
        (
            "quantum_arrival",
            Context::Quantum,
            cutlass()
                .nav_mode(true, true)
                .quantum(QuantumTravelState::Cooldown, 0.0, 0.0)
                .jump("ArcCorp", None),
        ),
    ];
    let mut out: BTreeMap<_, _> = states
        .into_iter()
        .map(|(name, page, frame)| {
            let frame = frame.build();
            let view = View {
                rev: 1,
                page,
                pinned: false,
                pin: None,
                auto: page,
                game: Connection::Connected,
                traveling: traveling(&frame),
                missile: None,
                critical: Vec::new(),
                volatile: None,
                content: with_history(&frame, layouts.get(page), name == "landed_shutdown"),
            };
            (name, view)
        })
        .collect();
    // The other pages: each scenario's last frame.
    for scenario in scenarios::ALL {
        if matches!(scenario.name, "menu" | "flight") {
            continue;
        }
        let frame = (scenario.frames)().pop().unwrap();
        out.insert(
            scenario.name,
            View {
                rev: 1,
                page: scenario.page,
                pinned: false,
                pin: None,
                auto: scenario.page,
                game: Connection::Connected,
                traveling: traveling(&frame),
                missile: None,
                critical: Vec::new(),
                volatile: None,
                content: with_history(&frame, layouts.get(scenario.page), false),
            },
        );
    }
    // Combat with more kinds of guns than a large device has rows for, and with no list at all.
    let combat = scenarios::find("combat").unwrap();
    let fight = (combat.frames)().pop().unwrap();
    for (name, guns) in [
        ("combat_many_guns", scenarios::MANY_GUNS),
        ("combat_no_guns", &[]),
    ] {
        let frame = FrameBuilder::from(fight.clone()).guns(guns).build();
        let mut view = out["combat"].clone();
        view.content = with_history(&frame, layouts.get(combat.page), false);
        out.insert(name, view);
    }
    // Mining before the cooler runs hot, at a laser seat, and pinned with mining mode off.
    let first = |name: &str| (scenarios::find(name).unwrap().frames)().remove(0);
    let elsewhere = FrameBuilder::in_ship("Prospector", "MISC")
        .flying(86.0, 912.0)
        .fuel(0.71, 0.58);
    for (name, frame) in [
        ("mining_calm", first("mining")),
        ("mining_seat", first("mining_seat")),
        ("mining_off", elsewhere.build()),
    ] {
        let mut view = out["mining"].clone();
        view.content = with_history(&frame, layouts.get(Context::Mining), false);
        out.insert(name, view);
    }
    let off = out.get_mut("mining_off").unwrap();
    (off.pinned, off.pin, off.auto) = (true, Some(Context::Mining), Context::Flight);
    // The session adds the tracked contract; show one on the flight page.
    let flight = out.get_mut("flight").unwrap();
    flight.content.contract = Some(builder::contract(&ContractDetails {
        title: "Deliver cargo to Area18".into(),
        current_objective: Some(ContractObjective {
            text: "Drop off 3/5 boxes at Area18".into(),
        }),
        objectives_completed: 1,
        objectives_total: 3,
        ends_at_unix_ms: Some(1_900_000_000_000),
        ..ContractDetails::default()
    }));
    out.insert(
        "flight_no_data",
        View {
            rev: 1,
            page: Context::Flight,
            pinned: true,
            pin: Some(Context::Flight),
            auto: Context::Landed,
            game: Connection::NotConnected,
            traveling: false,
            missile: None,
            critical: Vec::new(),
            volatile: None,
            content: build(None, layouts.get(Context::Flight)),
        },
    );
    out
}

/// Whether the frame's ship is in quantum travel, as the session tells the device.
fn traveling(frame: &TelemetryStreamResponse) -> bool {
    let vehicle = Snapshot::from_frame(frame).vehicle;
    vehicle.and_then(|v| v.quantum) == Some(QuantumState::Traveling)
}

#[test]
fn pages_match_the_web_fixture() {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../web/src/fixtures/pages.json");
    let fresh = serde_json::to_string_pretty(&pages()).unwrap() + "\n";
    if std::env::var_os("DOREENOS_UPDATE_FIXTURE").is_some() {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, &fresh).unwrap();
        return;
    }
    let saved = std::fs::read_to_string(&path)
        .unwrap_or_else(|_| panic!("{} is missing; see this file's header", path.display()))
        // A Windows checkout may turn the line ends into CRLF.
        .replace("\r\n", "\n");
    assert!(
        saved == fresh,
        "pages changed; if that was meant, regenerate the fixture (see this file's header)"
    );
}
