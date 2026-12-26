# Privacy

**Your game data stays on your local network.** DoreenOS has no account, no server, no ads and no usage
tracking. The people who make DoreenOS never receive your data.

## Where your data goes

| From | To | What |
| --- | --- | --- |
| Star Citizen | DoreenOS, on the same PC | Telemetry from the game's official local service |
| DoreenOS | Devices you paired, on your local network | What the pages show, encrypted (HTTPS) |
| A paired device | DoreenOS | Your button presses, settings and pairing code |

DoreenOS accepts connections only from local network addresses, and shows game data only to devices you
paired with a code. You can remove a device at any time under **Devices** in the DoreenOS window on the PC.

## The one internet request

A minute after it starts, and then once a day, DoreenOS asks GitHub for the newest version. The request holds
only the program's name, DoreenOS: no version, telemetry, player name or device name. GitHub sees your internet address, as with any website, and
[its own privacy statement](https://docs.github.com/en/site-policy/privacy-policies/github-general-privacy-statement)
applies. Turn it off with **Check for updates** under **Settings** in the DoreenOS window on the PC.

## What is kept, and for how long

| What | Where | How long |
| --- | --- | --- |
| Settings | `%APPDATA%\DoreenOS` on the PC | Until you delete them |
| Your own checklists | `%APPDATA%\DoreenOS` on the PC | Until you press **Reset to original** on the Checklists page, or delete them |
| Logbook: sessions, flights, landings, jumps, your last ship | `%APPDATA%\DoreenOS` on the PC | Until you press **CLEAR LOG**. You can have the travel log's entries removed after 1, 7 or 30 days |
| Volatile cargo timer: when you started it | `%APPDATA%\DoreenOS` on the PC | Until you stop it, or the game has been closed for more than 15 minutes |
| VR panel, if you turn it on: its place, your fingertip positions, a technical log (with the title of the window that is active after a press), and its browser's files | `%APPDATA%\DoreenOS\vr` on the PC | Until you delete them. The log starts over when it reaches 1 MB |
| Game passphrase, paired devices, certificate key | Windows Credential Manager on the PC | Until you delete them |
| Display settings, ticks, marks, last known values | The paired device's browser | Until you press **CLEAR** under Settings › Data, or clear the browser's site data |

## Delete everything

1. In the DoreenOS settings, open **Data** and press **CLEAR** on each device.
2. Close DoreenOS and uninstall it.
3. Delete the folder `%APPDATA%\DoreenOS`.
4. In Windows Credential Manager, remove the entries for DoreenOS.
5. Remove the DoreenOS certificate from each device where you installed it.

## Questions

[Open an issue](https://github.com/iDeMaa/SC-DoreenOS/issues) on GitHub. Issues are public, so don't post your passphrase or anything private.
