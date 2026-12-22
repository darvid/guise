# Resolve the environment

A target is a profile and, optionally, a named environment. Check the
current directory with `guise current --json`. The `profile` field is
the selected target, or null. `guise list --json` lists target names.

- `work` can select its default environment for execution. In contrast,
  `guise show work --json` inspects the parent itself.
- `work:` bypasses the default. Use this spelling when the parent is
  the intended target. Avoid relative names like `:staging` in scripts.
- `explicit_only` prevents automatic selection, not access. Never use
  `exec` to circumvent the user's restrictions.

Compare configured overrides without contacting cloud providers:

```bash
guise diff work:staging work:production --json
```

An empty diff is not an identity check. Inherited storage means
logins, logout and persistent changes can affect other targets. The
same files can select different accounts. Isolated storage is not a
sandbox; external helpers and keychains may still be shared.

Use the executable name directly after `--`. Absolute paths, wrappers,
SDKs and mise tasks can bypass Guise's tool-specific dispatch. If an
approved task requires an adapter, check that it uses `guise exec`
inside the task. Do not change task files without authorization.
