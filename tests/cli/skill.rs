use super::*;
use serde_json::Value;

const SKILL: &str = include_str!("../../skills/guise/SKILL.md");
const REFERENCES: [(&str, &str); 4] = [
    (
        "environments",
        include_str!("../../skills/guise/references/environments.md"),
    ),
    (
        "cloud-providers",
        include_str!("../../skills/guise/references/cloud-providers.md"),
    ),
    (
        "identity-verification",
        include_str!("../../skills/guise/references/identity-verification.md"),
    ),
    (
        "troubleshooting",
        include_str!("../../skills/guise/references/troubleshooting.md"),
    ),
];

#[test]
fn skill_is_portable_and_references_are_complete() {
    let (header, body) = SKILL
        .strip_prefix("---\nname: guise\ndescription: >-\n")
        .unwrap()
        .split_once("\n---\n")
        .unwrap();
    assert!(header.lines().all(|line| line.starts_with("  ")));
    assert!((1..=1024).contains(&header.trim().len()));
    assert!(body.starts_with("\n# "));
    assert_eq!(body.matches("](references/").count(), REFERENCES.len());
    for (name, content) in REFERENCES {
        assert!(body.contains(&format!("](references/{name}.md)")));
        assert!(content.starts_with("# "));
    }
}

// Replay the skill's actual examples without a shell or host credentials.
// Review additions to the command allowlist before they can run in CI.
#[test]
fn skill_examples_use_the_approved_target_and_leave_the_shell_alone() {
    let h = Home::new();
    h.config(
        r#"default='personal'
[settings]
resolver='path'
[profiles.personal]
tools=[]
[profiles.work]
tools=['aws','gcloud','kubectl']
[profiles.work.environments.staging.aws]
account='111111111111'
[profiles.work.environments.staging.gcloud]
account='dev@example.invalid'
project='studio-stage'
[profiles.work.environments.staging.kubectl]
account='stage-reader'
context='stage'
[profiles.work.environments.production]
explicit_only=true"#,
    );
    h.ok(&["init"]);
    fs::write(h.path(".kube-work/config"), "").unwrap();
    h.script(
        "aws",
        r#"test "$GUISE_ACTIVE_TARGET" = work:staging || exit 1
case "$*" in
'--version') echo 'aws-cli';;
'sts get-caller-identity --query Account --output text --no-cli-pager') echo 111111111111;;
*) exit 1;; esac"#,
    );
    h.script(
        "gcloud",
        r#"test "$GUISE_ACTIVE_TARGET" = work:staging || exit 1
case "$1 $2" in
'auth list') echo '[{"account":"dev@example.invalid","status":"ACTIVE"}]';;
'config get-value') echo studio-stage;;
*) exit 1;; esac"#,
    );
    h.script(
        "kubectl",
        r#"test "$GUISE_ACTIVE_TARGET" = work:staging || exit 1; echo stage-reader"#,
    );
    let mut count = 0;
    for doc in std::iter::once(SKILL).chain(REFERENCES.iter().map(|(_, s)| *s)) {
        let doc = doc.replace("\\\n  ", " ");
        for block in doc.split("```bash\n").skip(1) {
            let (script, _) = block.split_once("```").unwrap();
            for line in script.trim().lines() {
                let words: Vec<_> = line.split_whitespace().collect();
                let ["guise", args @ ..] = words.as_slice() else {
                    panic!("unexpected command: {line}")
                };
                match args {
                    ["verify", "--help"]
                    | ["current", "--json"]
                    | ["show", "work:staging", "--json"]
                    | ["diff", "work:staging", "work:production", "--json"] => {
                        h.ok(args);
                    }
                    [
                        "verify",
                        "work:staging",
                        "aws" | "gcloud" | "kubectl",
                        "--redacted",
                        "--json",
                    ] => {
                        let result: Value = serde_json::from_str(&h.ok(args)).unwrap();
                        assert_eq!(result["target"], "work:staging");
                        assert_eq!(result["ok"], true);
                    }
                    ["exec", "work:staging", "--", "aws", "--version"] => {
                        assert_eq!(h.ok(args), "aws-cli\n")
                    }
                    _ => panic!("review skill command: {line}"),
                }
                count += 1;
            }
        }
    }
    assert_eq!(count, 10);
    assert_eq!(h.ok(&["current"]), "personal\n");
}
