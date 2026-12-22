//! A scripted flight for `--mock`: pad to pad in about a minute, no game needed.
//! Values move from frame to frame so the pages have something to show.

use doreenos_core::frames::{AnnunciatorState, FrameBuilder};
use sc_telemetry_proto::v1::{ActorOperatorMode, QuantumTravelState, TelemetryStreamResponse};

const FPS: f32 = 20.0;

fn ship() -> FrameBuilder {
    FrameBuilder::in_ship("Cutlass Black", "Drake Interplanetary").location(
        "Stanton",
        "Port Tressler",
        "MicroTech",
        true,
    )
}

/// `seconds` of frames; `make` gets the progress through the step, from 0 to 1.
fn step(seconds: f32, make: impl Fn(f32) -> FrameBuilder) -> Vec<TelemetryStreamResponse> {
    let count = (seconds * FPS) as usize;
    (0..count)
        .map(|i| make(i as f32 / count.max(1) as f32).build())
        .collect()
}

fn lerp(from: f32, to: f32, t: f32) -> f32 {
    from + (to - from) * t
}

/// A flight from pad to pad, as frames played at 20 per second.
pub fn script() -> Vec<TelemetryStreamResponse> {
    [
        // Pre-flight: engines off, doors open, then closed.
        step(4.0, |t| {
            ship()
                .landed()
                .power(false, false, false)
                .doors(t < 0.5, t >= 0.5)
                .fuel(0.86, 0.92)
                .health(0.94, 0.0)
        }),
        // Engines on, lifting off.
        step(4.0, |t| {
            ship()
                .flying(lerp(2.0, 40.0, t), lerp(1.0, 60.0, t))
                .vertical(lerp(2.0, 12.0, t), 118.0)
                .gear(true)
                .lights(true)
                .fuel(0.86, 0.92)
                .health(0.94, lerp(0.2, 1.0, t))
        }),
        // Cruise out of the station's zone.
        step(6.0, |t| {
            ship()
                .location("Stanton", "Port Tressler", "MicroTech", false)
                .flying(lerp(120.0, 260.0, t), lerp(400.0, 4000.0, t))
                .vertical(lerp(30.0, 5.0, t), 121.0)
                .fuel(lerp(0.86, 0.8, t), 0.92)
                .health(0.94, 1.0)
        }),
        // A short mining-mode blip that must not switch pages.
        step(0.2, |_| {
            ship()
                .flying(260.0, 4000.0)
                .operator_mode(ActorOperatorMode::Mining)
                .fuel(0.8, 0.92)
                .health(0.94, 1.0)
        }),
        // Quantum: aligning while spooling, then travelling, then cooldown.
        step(4.0, |t| {
            ship()
                .location("Stanton", "Stanton", "UEE", false)
                .flying(200.0, 9000.0)
                .nav_mode(true, t > 0.3)
                .quantum(QuantumTravelState::Aligning, t, (t * 1.4).min(1.0))
                .jump("ArcCorp", None)
                .fuel(0.8, 0.92)
                .health(0.94, 1.0)
        }),
        step(8.0, |t| {
            let left = 13.6e9 * f64::from(1.0 - t);
            ship()
                .location("Stanton", "Stanton", "UEE", false)
                .flying(170_000_000.0, 9000.0)
                .nav_mode(true, true)
                .quantum(QuantumTravelState::Traveling, 1.0, 1.0)
                .jump("ArcCorp", Some((left, 80.0 * (1.0 - t))))
                .fuel(0.8, lerp(0.92, 0.64, t))
                .health(0.94, 1.0)
        }),
        step(4.0, |_| {
            ship()
                .location("Stanton", "ArcCorp", "ArcCorp", false)
                .flying(180.0, 20000.0)
                .nav_mode(true, true)
                .quantum(QuantumTravelState::Cooldown, 0.0, 0.0)
                .jump("ArcCorp", None)
                .fuel(0.8, 0.64)
                .health(0.94, 1.0)
        }),
        // Descent to Area18, then approach with a proximity caution.
        step(4.0, |t| {
            ship()
                .location("Stanton", "Area18", "ArcCorp", false)
                .flying(lerp(250.0, 90.0, t), lerp(3000.0, 400.0, t))
                .vertical(-40.0, 302.0)
                .fuel(lerp(0.8, 0.75, t), 0.64)
                .health(0.94, 1.0)
        }),
        step(8.0, |t| {
            let lamp = if t > 0.6 {
                AnnunciatorState::MinorFlashing
            } else {
                AnnunciatorState::Nominal
            };
            ship()
                .location("Stanton", "Area18", "ArcCorp", true)
                .flying(lerp(60.0, 3.0, t), lerp(150.0, 2.0, t))
                .vertical(lerp(-12.0, -1.2, t), 302.0)
                .gear(t > 0.25)
                .lights(true)
                .prox_lamp(lamp)
                .fuel(lerp(0.75, 0.71, t), 0.64)
                .health(0.94, 1.0)
        }),
        // Landed, engines on: shutdown checklist.
        step(5.0, |t| {
            ship()
                .location("Stanton", "Area18", "ArcCorp", true)
                .landed()
                .lights(t < 0.5)
                .power(true, true, t < 0.3)
                .fuel(0.71, 0.64)
                .health(0.94, 1.0)
        }),
        step(3.0, |_| {
            FrameBuilder::on_foot().location("Stanton", "Area18", "ArcCorp", true)
        }),
    ]
    .concat()
}
