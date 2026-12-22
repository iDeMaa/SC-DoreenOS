# DoreenOS

A second screen for Star Citizen. DoreenOS runs on your PC, reads the game's official telemetry, and
shows the page that fits what you are doing (flight, approach, landed, quantum, on foot, EVA, combat
and more) on your phone, another device or the PC itself. Buttons on the page press the matching game
action.

> **This project is unofficial and independent. It is neither endorsed nor supported by Roberts Space
> Industries or Cloud Imperium Games.** The official site is
> [robertsspaceindustries.com](https://robertsspaceindustries.com).

<img src="web/src/made-by-the-community.png" width="96" alt="Star Citizen: Made by the Community">

DoreenOS is free, without ads or paid features. It uses only the official telemetry API and never touches
game memory or game files.

## What to know before you install

- **What it does:** shows your own game data on a device you paired, and sends a game action only when you
  press a button. Pages can change by themselves. Game actions never do.
- **Your data stays on your local network.** It goes from your PC to the devices you paired, over an
  encrypted connection, and nowhere else. See [PRIVACY.md](PRIVACY.md).
- **Limits:** Windows only, for the PC part. It shows only what the game's telemetry offers, and a game
  update can break it. The device has to be on the same network as the PC.
- **The installer isn't signed,** so Windows SmartScreen may warn you.
- **Help and privacy questions:** [open an issue](https://github.com/iDeMaa/SC-DoreenOS/issues). Never post your telemetry passphrase.

## Install

1. Download the newest `DoreenOS_..._x64-setup.exe` from the
   [Releases page](https://github.com/iDeMaa/SC-DoreenOS/releases/latest) and run it. If SmartScreen warns, choose **More info › Run anyway**.
2. In Star Citizen, turn on telemetry in the options and copy its passphrase.
3. DoreenOS opens **Game link** the first time. Paste the passphrase and save.
4. To start DoreenOS with Windows, tick **Start with Windows** in the tray menu.

Leave the game's **Local Services Access** on **Local Only**. DoreenOS doesn't need more.

## Use it on another device

1. Tray menu › **Pair new device**.
2. On the device, scan the QR code (or open the address shown) and type the 6-digit code.
3. Add the page to the home screen to use it as an app.

Paired devices and the game link are managed only on the PC (tray menu). Use DoreenOS on a network you
trust, such as your home network.

## Updates

A minute after it starts, and then once a day, DoreenOS asks GitHub for the newest release of this repository.
The request holds only the program's name: no telemetry, no version, nothing about you or your devices. It never
downloads or installs anything by itself. Turn it off with **Check for updates** in the tray menu.

## Build from source

Needs Rust (stable), Node.js 22, `protoc`, and the Tauri CLI (`cargo install tauri-cli --version "^2" --locked`).
The Star Citizen SDK is fetched from CIG's GitHub at tag `sc-5.0.4`.

```
cd web
npm ci
npm run build
cd ..
cargo test --workspace
cd crates/doreenos-host
cargo tauri build
```

The installer lands in `target/release/bundle/nsis/`. Run without installing:
`cargo run -p doreenos-host` (add `-- --mock` for a fake game).

Layouts can be changed without rebuilding: copy a file from `crates/doreenos-core/layouts/` to
`%APPDATA%\DoreenOS\layouts\` and edit it; DoreenOS reloads it within a second.

## Making a release

The update notice comes from the GitHub release itself: the tag is the version (`v0.3.1`), and each line of the
release notes that starts with `- ` shows under "What's new". Drafts and pre-releases are skipped. The repository
is `REPOSITORY` in `crates/doreenos-host/src/updates.rs`.

## Licences

- **DoreenOS's own code** is under the [MIT licence](LICENSE).
- **The Star Citizen SDK** it is built on is under the
  [Star Citizen Developer Terms and Licence](LICENSES/Star-Citizen-SDK.txt). DoreenOS uses it without
  changes. Anything you build with it must stay free, non-commercial and for Star Citizen only.
- **The ship maker logos and the Made by the Community logo** come from the official Star Citizen Fankit
  and belong to Cloud Imperium. The maker logos are shown cropped and in one colour. The MIT licence doesn't
  cover any of these logos. To reuse them, get the
  [fankit](https://robertsspaceindustries.com/fankit) and accept its agreement yourself.
- **Libraries and fonts** are listed in [THIRD_PARTY_NOTICES.txt](THIRD_PARTY_NOTICES.txt).

This site is not endorsed by or affiliated with the Cloud Imperium or Roberts Space Industries group of
companies. All game content and materials are copyright Cloud Imperium Rights LLC and Cloud Imperium Rights
Ltd.. Star Citizen®, Squadron 42®, Roberts Space Industries®, and Cloud Imperium® are registered trademarks
of Cloud Imperium Rights LLC. All rights reserved.
