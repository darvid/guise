# Provider checks

Only run probes relevant to the approved task. Examples assume trusted
configurations and independently established expected values.

## Google Cloud

```bash
guise verify work:staging gcloud --redacted --json
```

Configure both account and project locally for this check. Setting
`gcloud.account` also selects the CLI login. A project
alone does not identify a principal. Check impersonation settings
separately. Neither the login nor ADC file presence proves the ADC
identity used by an SDK, Terraform or a service. Stop if the requested
workflow depends on a principal you cannot verify. Never switch with
`gcloud config set` or export a credential path.

## AWS

```bash
guise verify work:staging aws --redacted --json
```

A native profile selects credentials. The assertion checks the AWS
account returned by STS, not the exact role. When role matters, inspect
the scoped STS identity with the same target and compare the ARN to a
trusted expectation before acting. Check region and resource separately.
SDKs may use different caches or credential chains. Do not change AWS
config or add a conflicting profile flag.

## Kubernetes

```bash
guise verify work:staging kubectl --redacted --json
```

This checks the API server's observed username, not the cluster. Check
the server, context and namespace separately against trusted values.
Names can repeat across clusters. Never run `kubectl config use-context`
or print raw kubeconfig. Credential plugins can execute code.

## Git, GitHub and Vercel

- For GitHub run
  `guise verify work:staging github --redacted --json`.
  Confirm the configured host and intended repository. For a Git push,
  check the remote separately without logging credentials. Git author,
  signing identity, SSH agent and GitHub API identity are distinct.
- For Vercel run
  `guise verify work:staging vercel --redacted --json`.
  The local expectation is a Vercel username, not an email or team.
  Check project, team and deployment environment independently. A
  checkout's project link can still affect the destination.
- Authentication is not approval to push, publish, merge or deploy.
