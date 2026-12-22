# Interpret the evidence

Prefer `guise verify TARGET TOOL --json`. Without TOOL every enabled
tool is checked, including tools that cannot report a login. A
provider probe can access the network. Avoid broad probes by default.

Compare against a trusted account expectation supplied independently
by the user or configured in Guise. An explicit assertion adds a
requirement; it cannot override a conflicting configured expectation.

```bash
guise verify work:staging aws --account 111111111111 --json
```

Check the exit code **and** the schema 1 JSON. Read
`tools.<id>.verification` and optional `reason`. Do not log raw JSON.

| Exit | State | Decision |
| --- | --- | --- |
| 0 | matched | Check resource scope and user authorization next |
| 1 | request/config error | Stop; inspect setup |
| 2 | argument error | Check installed CLI help |
| 3 | authenticated | Ask for an independent expected account |
| 4 | mismatch | Stop; report the discrepancy without secrets |
| 5 | unauthenticated | Ask the user to authenticate |
| 6 | unknown | Stop; the probe did not establish identity |
| 7 | unsupported | Require separate trusted provider evidence |

Stop on invalid JSON, unexpected schema, target or tool, absent proof,
or any other failure. Do not retry under another account. A provider
readiness check (Pi) or sign-in flag (Codex) cannot identify a user.
Git author settings are not remote authentication. If an adapter cannot
prove the required identity, ask the user for independent verification
before proceeding with authenticated work.

`guise status work:staging --verify --json` is diagnostic, not a gate.
Its exit status alone cannot establish a match. For a tool-specific
probe prefer `verify` to avoid contacting unrelated providers.
