# Recover without changing identities

- If Guise or the required commands are unavailable, ask the user to
  install or upgrade. Do not silently substitute native commands or
  change tool versions. Check capabilities rather than guessing based
  on a version string.
- If `exec profile:` fails with "unknown profile", compare
  `guise --version` and `command guise --version` in the same shell.
  An old activation hook can pin a different binary. Ask the user to
  reload the intended hook. Never drop the colon to retry: that can
  select a default environment.
- If a project requires trust, stop. Ask the user to review the file,
  its location and the intended profile. Do not bypass the project
  check with an explicit target.
- For missing shims, stale selection or resolver problems, inspect
  `guise doctor --json` if allowed. This may run mise for resolution.
  It does not verify authentication. Report only relevant warnings.
- If a login is missing, expired or unexpected, tell the user which
  target and tool need attention. Do not log in, log out, refresh,
  edit profiles, change sharing, or inspect credential files.
- On permission denial, stop. Report the operation and resource, with
  account details redacted. Do not escalate privileges or try another
  target. Ask whether the intended access or scope needs correction.
