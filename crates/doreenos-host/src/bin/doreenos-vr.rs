//! The VR panel, as a program of its own: a problem in SteamVR or the headset can't take DoreenOS
//! down with it. It is in this package because the installer takes every program of it along.
//! DoreenOS starts it (`vr.rs`); see the `doreenos-vr` crate for what it does.

fn main() -> anyhow::Result<()> {
    doreenos_vr::run()
}
