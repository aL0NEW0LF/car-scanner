# OBDb test data

Vehicle signal definitions and test cases from the OBDb (https://github.com/OBDb), by OBDb
contributors, licensed under CC BY-SA 4.0 (https://creativecommons.org/licenses/by-sa/4.0/).
Unlike the rest of this repository, the files in this folder are under that license.

They check that this library decodes replies the way the OBDb defines them, and sends requests to modules
where it says they are.

`seat-ibiza/` comes from https://github.com/OBDb/Seat-Ibiza at commit
`4188a889ab090e52869456e46a2322c25d1f516b`:

- `default-excerpt.json` is adapted from `signalsets/v3/default.json`: only 8 of its commands are
  kept, otherwise unchanged.
- `test_cases/<year>-<command>.yaml` are unmodified copies of
  `tests/test_cases/<year>/commands/<command>.yaml`, renamed.

The other folders hold the same from these repositories, one or two commands each, without the parts of the
file besides `commands`:

| Folder | Repository | Commit |
| --- | --- | --- |
| `bmw-x5/` | https://github.com/OBDb/BMW-X5 | `af5832f581508c4bb0ee41d851ae72f1666f4c4c` |
| `chevrolet-silverado-1500/` | https://github.com/OBDb/Chevrolet-Silverado-1500 | `40316017de03add5e1f76b2acd084f7560437145` |
| `honda-civic/` | https://github.com/OBDb/Honda-Civic | `bc290f329f5872e3d6556e87097be669aeb7cfaa` |
| `polestar-2/` | https://github.com/OBDb/Polestar-2 | `4276b15c8357be56c0e9af6be4978596f273fc17` |
| `toyota-camry/` | https://github.com/OBDb/Toyota-Camry | `d62c027677afce4a80912cd979b8ce90071e00f6` |
| `volkswagen-id4/` | https://github.com/OBDb/Volkswagen-ID.4 | `a1d99362b72de548b7ed9a478730cd3910a87dd3` |
