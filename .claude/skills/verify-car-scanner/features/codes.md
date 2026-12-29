# Fault codes

The Codes tab reads the OBD fault codes and emissions self-tests of every ECU that answers, and the conditions saved with the first code. It clears them only after the user confirmed.

## Sub-features

- `codes-read` lists stored and pending codes with a description.
- `codes-freeze-frame` shows the conditions when a code was set.
- `codes-readiness` shows the check-engine light and the self-tests.
- `codes-clear-cancel` leaves everything as it was.
- `codes-clear` erases the codes and resets the self-tests.

## How to get to it (user POV)

- `Read` and `Clear codes` on the `Codes` tab, during a session.
- Sending `04` in the Console clears them too: see [Console](./console.md).

## Driving it with drive.py

Preconditions:

- Baseline, connected, codes not cleared since.

- **Read.** Run `drive tab Codes`, `drive tap Read` and `drive wait 'Stored \(confirmed\) \(2\)' --timeout 30`. `drive ui` lists `P0301`, `P0171` and, under `Pending (1)`, `P0420`.
- **Freeze frame.** `drive ui 'Engine conditions'` prints `Engine conditions saved when P0301 was set`.
- **Self-tests.** Run `drive scroll-to 'Check-engine light ON.*'`.
- **Cancel.** Run `drive scroll-to 'Clear codes' --up`, `drive tap 'Clear codes'`, `drive wait 'Clear fault codes\?'`, `drive shot codes-dialog`, `drive tap Cancel` and `drive gone 'Clear fault codes\?'`. Then `drive tap Read`: `drive wait 'Stored \(confirmed\) \(2\)'` still succeeds.
- **Clear.** Run `drive tap 'Clear codes'` and `drive tap Clear`. `drive wait 'Fault codes cleared\..*' --timeout 30` succeeds.
- **Read again from the car.** Run `drive tap Read`, `drive gone 'Fault codes cleared\..*'` and `drive wait 'Stored \(confirmed\) \(0\)'`. `drive wait 'Pending \(0\)'` succeeds too.
- **Self-tests start again.** Run `drive scroll-to 'Not ready: \d of 7 monitors incomplete'`.
- **Proof.** `drive shot codes-read`, `drive shot codes-dialog` and `drive shot codes-cleared`.

## Gotchas

- `Clear codes` is the button on the tab and `Clear` the one in the dialog. Patterns match whole texts, so `Clear` can't hit the wrong one.
- The app reads the codes again by itself after clearing. The message `Fault codes cleared…` goes away with the next `Read`: wait for that, or you look at the old result.
- The demo car finishes its self-tests one after another once they are reset: 6 incomplete at first, 4 a few minutes later.
- `Permanent codes: they couldn't be read` is normal for the demo car, an older model.
- Clear only on a demo car. Here there is nothing else, but the same steps on a phone with an adapter erase a real car's data.
