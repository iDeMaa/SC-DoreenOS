use super::*;

#[test]
fn enter_times_match_the_table() {
    let cases = [
        (Context::Offline, 0),
        (Context::NotInGame, 0),
        (Context::Downed, 0),
        (Context::OnFoot, 500),
        (Context::Eva, 500),
        (Context::Quantum, 0),
        (Context::Turret, 300),
        (Context::Combat, 0),
        (Context::Missiles, 0),
        (Context::Mining, 300),
        (Context::Salvage, 300),
        (Context::Scanning, 300),
        (Context::Refuel, 300),
        (Context::Crew, 300),
        (Context::Landed, 1000),
        (Context::Approach, 0),
        (Context::Flight, 0),
    ];

    for (context, millis) in cases {
        assert_eq!(
            context.enter_time(),
            Duration::from_millis(millis),
            "enter time of {context:?}"
        );
    }
}
