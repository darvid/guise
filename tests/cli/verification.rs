use super::*;
use serde_json::Value;

fn fixture() -> Home {
    let h = Home::new();
    h.config(
        r#"
default='work'
[settings]
resolver='path'
[profiles.work]
tools=['aws','gcloud','claude','git']
default_environment='staging'
[profiles.work.env]
APP_ENV='parent-private-value'
[profiles.work.environments.staging.aws]
profile='dev'
account='111111111111'
[profiles.work.environments.staging.gcloud]
project='studio-stage'
[profiles.work.environments.production]
explicit_only=true
[profiles.work.environments.production.env]
APP_ENV='production-private-value'
[profiles.work.environments.production.aws]
isolated=true
profile='ops'
account='222222222222'
"#,
    );
    h.ok(&["init"]);
    h
}

fn json(h: &Home, args: &[&str], code: i32) -> Value {
    let out = h.cmd(GUISE).args(args).arg("--json").output().unwrap();
    assert_eq!(out.status.code(), Some(code), "{args:?}: {out:?}");
    assert!(out.stderr.is_empty(), "{out:?}");
    let raw = String::from_utf8(out.stdout).unwrap();
    for forbidden in ["private-value", "probe-secret", "\u{1b}"] {
        assert!(!raw.contains(forbidden));
    }
    let value: Value = serde_json::from_str(&raw).unwrap();
    assert_eq!(value["schema_version"], 1);
    if args[0] == "verify" {
        assert_eq!(value["ok"], code == 0);
    }
    value
}

#[test]
fn inspection_is_read_only_redacted_and_does_not_probe_accounts() {
    let h = fixture();
    for id in ["aws", "gcloud", "claude", "git"] {
        h.script(id, "touch invoked; exit 1");
    }
    let path = h.path(".config/guise/config.toml");
    let before = fs::read(&path).unwrap();
    let base = json(&h, &["show", "work"], 0);
    assert_eq!(base["default_environment"], "staging");
    let show = json(&h, &["show", ":production"], 0);
    assert_eq!(show["explicit_only"], true);
    assert_eq!(show["tools"]["aws"]["storage"], "isolated");
    assert_eq!(show["tools"]["aws"]["settings"]["profile"], "ops");
    let diff = json(&h, &["diff", ":production"], 0);
    assert_eq!(diff["from"], "work:staging");
    assert!(
        diff["changes"]
            .as_array()
            .unwrap()
            .iter()
            .any(|c| c["key"] == "env.APP_ENV" && c["redacted"] == true)
    );
    let doctor = json(&h, &["doctor"], 0);
    assert_eq!(doctor["authentication_checked"], false);
    assert!(
        doctor["warnings"]
            .as_array()
            .unwrap()
            .iter()
            .any(|v| v.as_str().unwrap().contains("PATH"))
    );
    assert!(!h.path("invoked").exists());
    assert_eq!(before, fs::read(path).unwrap());
    assert_eq!(
        h.ok(&["__complete", "--", "verify", "work:production", "aw"]),
        "aws\n"
    );
}

#[test]
fn verify_is_scoped_and_never_overrides_a_configured_expectation() {
    let h = fixture();
    h.script("gcloud", "touch invoked; exit 1");
    h.script(
        "aws",
        r#"test "$1 $2" = 'sts get-caller-identity' || exit 1
test "$GUISE_SESSION_OVERRIDE" = work:production || exit 1
test "$AWS_PROFILE" = ops || exit 1
test "${HOME%/}" = "${AWS_CONFIG_FILE%/config}/cli-home" || exit 1
echo probe-secret >&2
echo 222222222222"#,
    );
    let target = "work:production";
    let result = json(&h, &["verify", target, "aws"], 0);
    assert_eq!(result["tools"]["aws"]["verification"], "matched");
    assert_eq!(result["tools"].as_object().unwrap().len(), 1);
    assert!(!h.path("invoked").exists());
    let result = json(
        &h,
        &["verify", target, "aws", "--account", "111111111111"],
        4,
    );
    assert_eq!(result["tools"]["aws"]["reason"], "account_mismatch");
    h.script("aws", "echo 111111111111");
    json(
        &h,
        &["verify", target, "aws", "--account", "111111111111"],
        4,
    );
    let status = json(&h, &["status", target, "--verify"], 0);
    assert_eq!(status["target"], target);
    assert_eq!(
        status["details"]["tools"]["aws"]["verification"],
        "mismatch"
    );
    assert_eq!(json(&h, &["verify", target], 4)["verification"], "mismatch");
    assert_eq!(h.ok(&["current"]), "work:staging\n");
    h.script("aws", "echo probe-secret; exit 1");
    assert_eq!(
        json(&h, &["verify", target, "aws"], 6)["verification"],
        "unknown"
    );
    json(&h, &["verify", target, "aws", "--project", "other"], 1);
    json(&h, &["verify", "work:missing", "aws"], 1);
    json(&h, &["verify", target, "kubectl"], 1);
}

#[test]
fn github_probes_use_the_target_not_the_callers_session() {
    let h = fixture();
    h.ok(&["add", "work:staging", "github"]);
    h.ok(&["set", "work:staging", "github.account", "Team-Reader"]);
    h.script(
        "gh",
        r#"test "$GUISE_SESSION_OVERRIDE" = work:staging || exit 1
test -z "$GUISE_SESSION_DISABLED" || exit 1
test "$GUISE_ACTIVE_TARGET" = work:staging || exit 1
test "$1" = api || exit 1
echo team-reader"#,
    );
    let output = success(
        h.cmd(GUISE)
            .env("GUISE_SESSION_OVERRIDE", "work:production")
            .env("GUISE_SESSION_DISABLED", "1")
            .args(["verify", "work", "github", "--json"])
            .output()
            .unwrap(),
    );
    let checked: Value = serde_json::from_str(&output).unwrap();
    assert_eq!(checked["target"], "work:staging");
    assert_eq!(checked["tools"]["github"]["verification"], "matched");
    h.script("gh", "echo other-account");
    assert_eq!(
        json(&h, &["verify", "work", "github"], 4)["verification"],
        "mismatch"
    );
}

#[test]
fn invalid_machine_requests_do_not_leak_configuration() {
    let h = fixture();
    h.config("malformed = 'private-value");
    for args in [
        &["doctor"][..],
        &["verify", "work", "aws"],
        &["diff", "work"],
        &["show", "work"],
        &["status", "work"],
    ] {
        assert_eq!(json(&h, args, 1)["error"]["code"], "invalid_request");
    }
}

#[test]
fn gcloud_requires_independent_login_and_effective_project_evidence() {
    let h = fixture();
    h.script(
        "gcloud",
        r#"case "$1 $2" in
'auth list') echo '[{"status":"ACTIVE","account":"dev@example.invalid"}]';;
'config get-value') echo "$CLOUDSDK_CORE_PROJECT";;
*) exit 1;; esac"#,
    );
    let check = [
        "verify",
        "work:staging",
        "gcloud",
        "--account",
        "dev@example.invalid",
    ];
    let result = json(&h, &check, 0);
    assert!(!result.to_string().contains("studio-stage"));
    let local = json(&h, &[&check[..], &["--show-identity"]].concat(), 0);
    assert_eq!(local["tools"]["gcloud"]["project"], "studio-stage");
    assert_eq!(result["tools"]["gcloud"]["adc_present"], false);
    assert_eq!(json(&h, &check[..3], 3)["verification"], "authenticated");
    json(&h, &[&check[..], &["--project", "other"]].concat(), 4);
    h.script("gcloud",r#"if [ "$1" = auth ]; then echo '[{"status":"ACTIVE","account":"dev@example.invalid"}]'; else echo studio-prod; fi"#);
    assert_eq!(
        json(&h, &check, 4)["tools"]["gcloud"]["reason"],
        "project_mismatch"
    );
    h.script("gcloud", "echo '[]'");
    assert_eq!(json(&h, &check, 5)["verification"], "unauthenticated");
    h.script("gcloud", r#"echo '[{"status":"ACTIVE"}]'"#);
    json(&h, &check, 6);
    h.script("gcloud",r#"echo '[{"status":"ACTIVE","account":"dev@example.invalid"},{"status":"ACTIVE","account":"other@example.invalid"}]'"#);
    json(&h, &check, 6);
    h.script("git", "exit 1");
    assert_eq!(
        json(&h, &["verify", "work", "git"], 7)["verification"],
        "unsupported"
    );
}

#[test]
fn parent_vercel_dispatch_and_verification_share_private_settings() {
    let h = fixture();
    h.ok(&["add", "work", "vercel"]);
    h.ok(&["set", "work:", "vercel.account", "parent-login"]);
    h.ok(&["set", "work:staging", "vercel.account", "stage-login"]);
    h.script(
        "vercel",
        r#"
test "$1" = --global-config && test "$2" = "${HOME%/}/.config/vercel-work" || exit 1
test "$3" = whoami || exit 1
case "$GUISE_ACTIVE_TARGET" in
work:) echo parent-login;;
work:staging) echo unexpected-login;;
*) exit 1;;
esac"#,
    );
    assert_eq!(
        h.ok(&["exec", "work:", "--", "vercel", "whoami"]),
        "parent-login\n"
    );
    assert_eq!(
        h.ok(&["exec", "work", "--", "vercel", "whoami"]),
        "unexpected-login\n"
    );
    let check = json(&h, &["verify", "work:", "vercel", "--redacted"], 0);
    assert_eq!(check["target"], "work:");
    assert!(!check.to_string().contains("-login"));
    let mismatch = json(&h, &["verify", "work", "vercel"], 4);
    assert_eq!(mismatch["tools"]["vercel"]["reason"], "account_mismatch");
    assert!(!mismatch.to_string().contains("-login"));
    for args in [
        &["status", "work:staging", "--verify"][..],
        &["show", "work:staging"],
        &["diff", "work:", "work:staging"],
        &["verify", "work:", "vercel"],
    ] {
        assert!(!h.ok(args).contains("-login"));
        assert!(!json(&h, args, 0).to_string().contains("-login"));
    }
    h.fails(&["set", "work:", "vercel.account", "--prompt"]);
    h.fails(&["verify", "work:", "vercel", "--redacted", "--show-identity"]);
    assert!(
        h.ok(&["verify", "work:", "vercel", "--show-identity"])
            .contains("parent-login")
    );
}
