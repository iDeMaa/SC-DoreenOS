# DoreenOS

A second screen for Star Citizen. DoreenOS runs on your PC, reads the game's official telemetry, and
shows the page that fits what you are doing (flight, approach, landed, quantum, mining, on foot, EVA,
combat and more) on your phone, another device or the PC itself. Buttons on the page press the matching game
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
3. Start DoreenOS. Its window opens on **Home**. Paste the passphrase and choose **Link the game**.
4. To start DoreenOS with Windows, choose it on **Home** the first time, or later under **Settings**.
   Started with Windows, it waits in the tray without opening its window.

Leave the game's **Local Services Access** on **Local Only**. DoreenOS doesn't need more.

## Use it on another device

1. In the DoreenOS window, open **Pair a device**. It's also in the panel that opens when you click the tray icon.
2. On the device, scan the first QR code and install the certificate. A device needs this only once.
3. Choose **Next: Pair** on the PC and scan the second QR code, or open the address shown and type the 6-digit code.
4. Add the page to the home screen to use it as an app.

DoreenOS finds your PC's network address by itself. If the router gives the PC another one, DoreenOS moves along and tells
you. Devices only know the old address, so open the new one on each device and pair it again. To avoid that, reserve the
PC's address in your router.

Paired devices and the game link are managed only in the DoreenOS window on the PC. Use DoreenOS on a network you
trust, such as your home network.

## Pick a page per device

Each device has its own page. Tap the page name, or swipe, to pick one: it stays on that device until you choose another
page or **AUTO**, also when you leave your seat. Other devices keep their own page. Only Offline, Not in game and Downed
cover it, for as long as they last. Swiping to the page AUTO would show turns **AUTO** back on. After DoreenOS restarts, every device is on **AUTO** again.

## In VR

DoreenOS can show its pages on a panel in your cockpit, which you touch with your bare fingers. It's off until you turn
on **VR panel** under **Settings** in the DoreenOS window. While it's off, nothing of it runs.

- **Needs:** SteamVR and a headset with hand tracking. It was made with a Quest 3 and Virtual Desktop. There, set the OpenXR
  runtime to **SteamVR**, and turn on hand tracking and **Forward tracking data to PC**.
- **Press** by putting your fingertip through the panel. A finger that comes from behind presses nothing.
- **Move** it by pinching its border, and **resize** it by pinching the border with both hands. It stays where you leave it.
- **Hide** it with its button. **Ctrl+Alt+F10** shows or hides it, and **Ctrl+Alt+F11** brings it back to you.
- **Fingertips** lets you move the dots to where you feel your fingertips. You do it once per hand, if at all.

The panel never takes the keyboard or mouse from the game, never starts SteamVR, and doesn't touch the game itself. It
needs no pairing.

## Mining

The Mining page opens when you turn on mining mode in a ship. It shows your speed and height for holding position, and the
buttons for the laser type and the three modules. Start the **volatile cargo timer** when you pick up volatile ore: all your
devices show the same time, also on the other pages. It keeps running when you restart DoreenOS, and ends when you stop it
or when the game has been closed for more than 15 minutes. It only counts up: the game doesn't say what you carry or
when it becomes dangerous.

## Make the checklists yours

Open **Checklists** in the DoreenOS window to add, reword, move, hide or delete steps. A change shows on your devices
at once. Steps the game ticks for you can be moved and hidden, but not reworded or deleted. **Reset to original** brings
the first list back. Your version is kept in `%APPDATA%\DoreenOS\checklists.toml`.

## Updates

A minute after it starts, and then once a day, DoreenOS asks GitHub for the newest release of this repository.
The request holds only the program's name: no telemetry, no version, nothing about you or your devices. It never
downloads or installs anything by itself. Turn it off with **Check for updates** under **Settings** in the DoreenOS window.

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
`cargo build -p doreenos-host`, then `cargo run -p doreenos-host` (add `-- --mock` for a fake game). The first command
also builds the VR panel's program, which `cargo run` leaves out.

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
