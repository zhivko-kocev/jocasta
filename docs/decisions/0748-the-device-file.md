# 0748 The device file

- Status: v1 (decided 2026-12-01)
- Kind: product, seam, file format, security
- Phase/slice: 0.3 program, part seven
- Date: 2026-12-01
- Amends: 0430 and 0680 (off Windows the three secrets live in the platform's secret store), 0728 (the device file joins the inventory's hashed set)

## Question
Jocasta runs on a machine that may offer more than an operating system: a keyring, a way to tell whether he is at the desk, an attention queue, a bench of windows, compressed swap, a local model, a phone. ultron is one such machine; a bare Linux, macOS or Windows is another. How does Jocasta learn what the machine offers without naming any platform in its code, and without running a program nobody approved?

## Facts
- Off Windows there is no secret store today: `read_credential` finds nothing and `write_credential` refuses (`src/shared/credentials.rs`), so on Linux the calendar's address, the Gmail app password and the Jira token come only from `JOCASTA_CALENDAR_ICAL_SECRET`, `JOCASTA_GMAIL_APP_PASSWORD` and `JOCASTA_JIRA_TOKEN` (0301, 0680), and `jocasta setup` asks for none of them (`default_secret_store` and `default_calendar_store` in `src/setup/setup.rs` are `None` off Windows).
- ultron already writes one file into Jocasta's config folder, `~/.jocasta/agent/palette.json`, atomically (0698); the approved plan's step 42 has `ultron apply` write the device file beside it, and step 44 gives ultron `ultron secret get | set | rm | list NAME` over `secret-tool`.
- The inventory (0728, `src/frontier/server/inventory.rs`) hashes every file omp would load and holds a launch on a new or changed one until his Allow; its scope already carries Jocasta's config folder (`Scope::config_dir`).
- `jocasta diagnose` prints the inventory's line, then the fence's (0730, `src/setup/diagnose.rs`).
- Later steps of the plan read devices from this file: presence for the night shift (step 28), attention classes (step 28, ultron step 43), the bench (step 30), swap for freezing (step 13), the local model (step 31).

## Options
| Option | Pros | Cons |
|---|---|---|
| A. One file the platform writes, naming each device and the argv that serves it; Jocasta runs only that argv | Jocasta names no platform; a machine without the file is a plain one; one place to approve | A program the file names runs as him; the file needs the inventory's hold |
| B. Jocasta probes for known tools (`secret-tool`, `hyprctl`, `ultron`) | No file to write | Platform names in Jocasta's code (against 0684's kernel line); every new machine is a code change |
| C. Environment variables per device | No file | Leaks into every child; no single place to approve; no version |

## Recommendation
A.

## Choice
The approved plan of 2026-12-01, step 18: the device file.

- **The file.** `~/.jocasta/agent/platform.json`, written by the platform, never by Jocasta: `{"version": 1, "platform": "<name>", "platformVersion": "<v>", "devices": {"presence": {"command": [argv], "field": "presence"}, "attention": {"command": [argv], "classes": [..]}, "secrets": {"command": [argv]}, "bench": {"command": [argv]}, "cell": {"tool": "bwrap"}, "scope": {"tool": "systemd-run"}, "swap": {"compressed": true}, "localModel": {"endpoint": "<url>"}, "phone": {"command": [argv]}}}`. Unknown keys, at any level, are ignored. A device that is absent, or whose entry does not parse (a `command` that is not a non-empty list of strings), is "not possible here"; the others still count. A `version` other than 1, a missing `platform` or a file that is not JSON makes the whole file "none", and the log says why.
- **Reading.** `src/shared/platform.rs` reads the file at the service's start (the log gets the diagnose line) and again whenever its modification time or length changes; every caller asks `platform::current()`.
- **Running.** Jocasta runs only the argv the file holds, with the device's own words appended, never through a shell, and names no platform in code: the platform's name appears only as the file gives it.
- **The inventory.** The file joins the inventory's hashed set: a new or changed one holds every launch until his Allow (`Jocasta would run devices from a changed file: <path>`), as a changed omp extension does.
- **`jocasta diagnose`** prints, after the fence's line, `platform: <name> <v> (<devices>)` (the devices in the file's order, `no devices` when there are none) or `platform: none (devices are not possible here)`.
- **Secrets off Windows** (`src/shared/credentials.rs`). With the `secrets` device, a read of `jocasta/calendar-ical`, `jocasta/gmail-app-password` or `jocasta/jira-token` runs `<command> get <name>` (5 s at most; exit 1 means none; any other end means none and is logged); `jocasta setup` stores with `<command> set <name>`, the secret on stdin; `jocasta uninstall` removes with `<command> rm <name>` (the word ultron's `secret` command gives, step 44). Setup offers to store them only when the device exists, and says `saved in <platform>'s secret store as <name>`. The three environment variables stay the fallback. Windows keeps Credential Manager (0430).
- **Presence.** `platform::presence()` runs the presence device's argv (5 s at most), reads the JSON object it prints and takes the string at `field` (default `presence`): `here`, `focus` or `away`. The answer, a failure included, is kept 30 s. With no device, a failed run or any other word the answer is unknown (`None`): a caller that needs presence treats unknown as "not possible here", never as away. The call blocks; a caller on the service's runtime runs it off the runtime's threads.

## Reason
His words of 2026-12-01: "do everything even the later one", and on labels, a model in charge and lightness, "you combine all the good stuff". The plan places the machine beside the kernel ("ultron as the machine it runs on"); the device file is that seam, written by the machine and read by the kernel, so Jocasta stays free of any platform's name (0684) and a plain machine loses nothing.

## Consequences
- New file format `~/.jocasta/agent/platform.json` version 1: a row in `tests/seams.rs` (asserted live through `jocasta diagnose`), a paragraph in plan appendix I, an entry in `docs/abi.md` (files and formats), `docs/manual.md` and `README.md`.
- A platform that writes the file the same bytes again asks nothing; a changed device list asks once.
- A read of a secret on Linux with the device runs a program (up to 5 s); the service reads the three secrets at start and when a brief is exported.
- Devices other than `secrets` and `presence` are read and printed but used by later records (13, 28, 30, 31 of the plan).
- Tests: parsing with unknown keys and missing or bad devices, the re-read on a changed file, the diagnose line, secrets get, set and rm through a stub device (exit 1, another exit, a timeout), the presence cache, and the inventory's hold on a new and a changed device file.
