# Console

The Console sends raw adapter and OBD commands and shows the reply as it came. It asks before a command that changes the car, or that it doesn't know, and refuses one that would break the session.

## Sub-features

- `console-send` sends a typed command and shows the raw reply.
- `console-chips` sends a common command with one tap.
- `console-write-cancel` asks before a command that changes the car, and sends nothing on Cancel.
- `console-write` sends it once confirmed.
- `console-refused` refuses commands the session depends on, with a reason.

## How to get to it (user POV)

- Type in the field of the `Console` tab, during a session, and tap `Send`.
- Type and press Enter on the keyboard.
- Tap a chip above the field: `ATRV`, `ATDP`, `ATI`, `0100`, `0101`, `0902`.

## Driving it with drive.py

Preconditions:

- Baseline, connected, codes not cleared since.

- **Send.** Run `drive tab Console`, `drive type 010C`, `drive tap Send` and `drive wait '7E8.*41 ?0C.*'`.
- **Enter key.** Run `drive type 'AT RV'` and `drive adb shell input keyevent KEYCODE_ENTER`. `drive wait '> AT RV'` succeeds.
- **Chip.** Run `drive tap ATRV`. `drive wait '\d+\.\d+V'` prints a voltage.
- **A write, cancelled.** Run `drive type 04`, `drive tap Send`, `drive wait 'Send this command\?'`, `drive shot console-dialog`, `drive tap Cancel` and `drive gone 'Send this command\?'`. `drive ui '^> 04'` prints nothing: it wasn't sent.
- **The car is unchanged.** Run `drive type 03`, `drive tap Send`. The reply under `> 03` starts with `7E8` and isn't `7E8024300`, which means no codes.
- **A write, confirmed.** Run `drive type 04`, `drive tap Send`, `drive wait 'Send this command\?'` and `drive tap Send`. `drive wait '> 04'` and `drive wait 7E80144` succeed.
- **Refused.** Run `drive type ATZ` and `drive tap Send`. `drive wait 'ATZ changes adapter settings.*'` succeeds, and the session goes on.
- **Proof.** `drive shot console-dialog` and `drive shot console-refused`.

## Gotchas

- After Cancel the command stays in the field, so `drive ui 04` finds it. Look for the line that starts with `> `.
- The dialog's button is called `Send` like the one behind it. While the dialog is open only its texts can be read, so `drive tap Send` hits the right one. Wait for the dialog first.
- Any new command that changes the car must ask. A write sent without the dialog is a security issue here (`SECURITY.md`), not a detail.
