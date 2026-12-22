use super::*;

const CLOUDS: &str = r#"
default = 'work'
[profiles.work]
tools=['claude','gcloud','aws','kubectl']
default_environment='staging'
[profiles.work.env]
APP_ENV='base'
[profiles.work.aws]
region='us-east-1'
[profiles.work.environments.staging.env]
APP_ENV='stage'
[profiles.work.environments.staging.gcloud]
project='stage-project'
account='stage@example.invalid'
zone='us-east1-b'
region='us-east1'
impersonate='deploy@example.invalid'
[profiles.work.environments.staging.aws]
profile='engineering'
[profiles.work.environments.staging.kubectl]
context='stage'
namespace='web'
[profiles.work.environments.prod]
explicit_only=true
color='red'
[profiles.work.environments.prod.gcloud]
isolated=true
project='prod-project'
[profiles.work.environments.prod.aws]
profile='operations'
account='222222222222'
"#;
fn clouds() -> Home {
    let h = Home::new();
    h.config(CLOUDS);
    h.ok(&["init"]);
    h
}

#[test]
fn all_adapters_can_change_owner_without_moving_parent_directories() {
    let h = Home::new();
    let ids = "claude,codex,gcloud,github,git,aws,vercel,pi,gemini,kubectl";
    h.ok(&["create", "studio", "--tools", ids]);
    h.ok(&["environment", "create", "studio:test"]);
    let snapshot = |target: &str| {
        let output = success(
            h.cmd(GUISE)
                .env("GUISE_SESSION_OVERRIDE", target)
                .env("GUISE_AUTH_PROBE", "1")
                .args(["status", "--json"])
                .output()
                .unwrap(),
        );
        serde_json::from_str::<serde_json::Value>(&output).unwrap()["details"]["tools"].clone()
    };
    let original = snapshot("studio");
    let inherited = snapshot("studio:test");
    h.ok(&["isolate", "studio:test", ids]);
    let isolated = snapshot("studio:test");
    for id in ids.split(',') {
        assert_eq!(original[id]["directory"], inherited[id]["directory"]);
        assert_eq!(isolated[id]["storage"], "isolated");
        assert_ne!(original[id]["directory"], isolated[id]["directory"]);
        assert_eq!(isolated[id]["exists"], true);
    }
    h.ok(&["inherit", "studio:test", ids]);
    assert_eq!(original, snapshot("studio"));
    assert_eq!(inherited, snapshot("studio:test"));
}

#[test]
fn environment_only_tools_respect_renamed_storage_and_private_paths() {
    let h = Home::new();
    h.config("profiles={studio={storage_id='original',tools=['claude']}}");
    for name in ["studio:staging", "studio:prod"] {
        h.ok(&["environment", "create", name, "--tools", "gcloud"]);
        h.ok(&["set", name, "gcloud.project", "example"]);
    }
    assert!(!h.path(".config/gcloud-original").exists());
    assert!(h.path(".config/gcloud-original.staging").is_dir());
    assert!(h.path(".config/gcloud-original.prod").is_dir());
    h.fails(&["inherit", "studio:prod", "gcloud"]);
    h.ok(&["add", "studio", "gcloud"]);
    assert!(
        h.ok(&["show", "studio:prod"])
            .contains("gcloud-original.prod")
    );
    h.ok(&["inherit", "studio:prod", "gcloud"]);
    assert!(
        !h.ok(&["show", "studio:prod"])
            .contains("gcloud-original.prod")
    );
    let file = h.path(".config/gcloud-original.staging/credentials.db");
    symlink(h.path(".config/gcloud-original/credentials.db"), file).unwrap();
    h.fails(&["exec", "studio:staging", "--", "true"]);
}

#[test]
fn defaults_shorthand_and_explicit_only_are_consistent() {
    let h = clouds();
    assert_eq!(h.ok(&["current"]), "work:staging\n");
    let run = |n| {
        h.ok(&["exec",n,"--","sh","-c",r#"echo "$GUISE_ACTIVE_TARGET/$GUISE_ACTIVE_PROFILE/$GUISE_ACTIVE_ENVIRONMENT/$APP_ENV"; guise current"#])
    };
    assert_eq!(run("work:"), "work:/work//base\nwork:\n");
    assert_eq!(run(":prod"), "work:prod/work/prod/base\nwork:prod\n");
    assert_eq!(
        run("work"),
        "work:staging/work/staging/stage\nwork:staging\n"
    );
    h.fails(&["bind", "work:prod"]);
    h.fails(&["set", "work", "default_environment", "prod"]);
    h.fails(&["exec", ":unknown", "--", "true"]);
    fs::write(h.path("guise.toml"), "profile='work:prod'").unwrap();
    h.fails(&["trust"]);
    fs::write(h.path("guise.toml"), "profile='work:staging'").unwrap();
    h.ok(&["trust"]);
    h.ok(&["set", "work", "default_environment", "staging"]);
    h.ok(&["unset", "work", "default_environment"]);
    h.ok(&["set", "work:staging", "explicit_only", "true"]);
    h.fails(&["current"]);
    h.ok(&["exec", "work:staging", "--", "true"]);
}

#[test]
fn concurrent_cloud_targets_use_only_their_own_overrides() {
    let h = clouds();
    h.script("gcloud",r#"echo "${CLOUDSDK_CONFIG##*/}:$CLOUDSDK_ACTIVE_CONFIG_NAME:$CLOUDSDK_CORE_PROJECT:$CLOUDSDK_CORE_ACCOUNT:$CLOUDSDK_COMPUTE_REGION:$CLOUDSDK_COMPUTE_ZONE:$CLOUDSDK_AUTH_IMPERSONATE_SERVICE_ACCOUNT:${CLAUDE_CONFIG_DIR##*/}""#);
    h.script(
        "aws",
        r#"echo "$AWS_PROFILE:$AWS_REGION:$AWS_CONFIG_FILE:$HOME""#,
    );
    h.script("kubectl", r#"echo "$*""#);
    let run = |n| {
        success(
            h.cmd(GUISE)
                .env("CLOUDSDK_CORE_ACCOUNT", "foreign")
                .env("CLOUDSDK_COMPUTE_REGION", "foreign")
                .args(["exec", n, "--", "gcloud"])
                .output()
                .unwrap(),
        )
    };
    std::thread::scope(|s| {
        s.spawn(||assert_eq!(run(":staging"),"gcloud-work:work:stage-project:stage@example.invalid:us-east1:us-east1-b:deploy@example.invalid:.claude-work\n"));
        s.spawn(|| {
            assert_eq!(
                run(":prod"),
                "gcloud-work.prod:work-prod:prod-project:::::.claude-work\n"
            )
        });
    });
    let aws = |n| h.ok(&["exec", n, "--", "aws"]);
    assert!(aws(":prod").starts_with("operations:us-east-1:"));
    assert!(aws(":staging").starts_with("engineering:us-east-1:"));
    assert!(aws(":prod").contains("/.aws-work/config:"));
    h.ok(&["isolate", ":prod", "aws"]);
    assert!(aws(":prod").contains("/.aws-work.prod/config:"));
    assert!(aws(":prod").ends_with("/.aws-work.prod/cli-home\n"));
    h.ok(&["inherit", ":prod", "aws"]);
    assert!(aws(":prod").ends_with("/.aws-work/cli-home\n"));
    assert!(h.path(".aws-work.prod").exists());
    let args = h.ok(&["exec", ":staging", "--", "kubectl", "get", "pods"]);
    assert!(args.contains("--context stage --namespace web"));
    h.fails(&["exec", ":staging", "--", "kubectl", "--context", "prod"]);
    h.ok(&["exec", ":prod", "--", "sh", "-c", "gcloud"]);
}

#[test]
fn environment_edits_preserve_storage_references_and_parent_state() {
    let h = Home::new();
    h.ok(&["create", "work", "--tools", "claude,gcloud"]);
    h.ok(&["environment", "create", "work:test"]);
    h.ok(&["set", "work:test", "gcloud.project", "test"]);
    h.ok(&["set", "work:test", "env.STAGE", "redacted-value"]);
    h.ok(&["set", "work", "default_environment", "test"]);
    h.ok(&["bind", "work:test"]);
    h.ok(&["isolate", ":test", "gcloud"]);
    h.ok(&["add", ":test", "codex"]);
    h.ok(&["remove", ":test", "claude"]);
    h.fails(&["exec", ":test", "--", "claude"]);
    h.ok(&["add", ":test", "claude"]);
    h.ok(&["environment", "rename", "work:test", "qa"]);
    h.ok(&["rename", "work", "studio"]);
    assert_eq!(h.ok(&["current"]), "studio:qa\n");
    let show = h.ok(&["show", ":qa"]);
    for s in [
        ".claude-work",
        "gcloud-work.test",
        ".codex-work.test",
        "project=test",
    ] {
        assert!(show.contains(s), "{show}");
    }
    h.fails(&["environment", "create", "studio:test"]);
    h.fails(&["delete", "studio"]);
    let diff = h.ok(&["diff", "studio:"]);
    assert!(diff.contains("env.STAGE") && !diff.contains("redacted-value"));
    h.ok(&["inherit", ":qa", "gcloud"]);
    let show = h.ok(&["show", ":qa"]);
    assert!(show.contains("project=test") && !show.contains("gcloud-work.test"));
    h.ok(&["environment", "delete", ":qa"]);
    assert!(h.ok(&["bindings"]).trim().is_empty());
    for dir in [
        ".claude-work",
        ".config/gcloud-work.test",
        ".codex-work.test",
    ] {
        assert!(h.path(dir).is_dir());
    }
}

#[test]
fn inherited_data_is_not_purged_or_reconfigured() {
    let h = clouds();
    h.fails(&["set", ":prod", "claude.config_dir", "~/other"]);
    h.fails(&["share", ":prod", "claude", "instructions"]);
    h.fails(&["set", ":prod", "env.AWS_PROFILE", "other"]);
    h.fails(&["set", ":prod", "aws.account", "1"]);
    h.fails(&["environment", "create", "work:../invalid"]);
    h.fails(&["environment", "rename", "work:prod", "staging"]);
    h.fails(&["environment", "delete", "work"]);
    h.ok(&["environment", "delete", "work:staging", "--purge"]);
    assert_eq!(h.ok(&["current"]), "work\n");
    assert!(h.path(".claude-work").is_dir());
    assert!(h.path(".config/gcloud-work").is_dir());
    assert!(h.path(".aws-work").is_dir());
}

#[test]
fn inherited_and_isolated_adc_and_account_diagnostics() {
    let h = clouds();
    fs::create_dir(h.path(".config/gcloud")).unwrap();
    for root in ["gcloud", "gcloud-work"] {
        fs::write(
            h.path(&format!(
                ".config/{root}/application_default_credentials.json"
            )),
            "{}",
        )
        .unwrap();
    }
    h.script("gcloud", r#"echo "$*:$GOOGLE_APPLICATION_CREDENTIALS""#);
    assert!(
        h.ok(&["exec", ":staging", "--", "gcloud"])
            .contains("gcloud-work/application_default_credentials.json")
    );
    h.fails(&["exec", ":prod", "--", "gcloud"]);
    assert_eq!(
        h.ok(&["login", ":prod", "gcloud", "--adc"]),
        "auth application-default login:\n"
    );
    h.script("aws", "echo 111111111111");
    h.script(
        "gcloud",
        r#"echo '[{"status":"ACTIVE","account":"dev@example.invalid"}]'"#,
    );
    let status = success(
        h.cmd(GUISE)
            .env("GUISE_SESSION_OVERRIDE", "work:prod")
            .args(["status", "--verify", "--json"])
            .output()
            .unwrap(),
    );
    let json: serde_json::Value = serde_json::from_str(&status).unwrap();
    let tools = &json["details"]["tools"];
    assert_eq!(tools["gcloud"]["storage"], "isolated");
    assert_eq!(tools["gcloud"]["email"], "dev@example.invalid");
    assert_eq!(tools["aws"]["storage"], "inherited");
    assert_eq!(tools["aws"]["account_mismatch"], true);
}

#[test]
fn dynamic_completions_and_shell_hooks_follow_targets() {
    let h = clouds();
    assert_eq!(h.ok(&["__complete", "--", "use", ":p"]), ":prod\n");
    assert_eq!(
        h.ok(&["__complete", "--", "set", ":prod", "gcloud.p"]),
        "gcloud.project\n"
    );
    assert_eq!(h.ok(&["__complete", "--", "bind", "work:p"]), "");
    for shell in ["bash", "fish", "zsh"] {
        let path = Command::new("sh")
            .args(["-c", &format!("command -v {shell}")])
            .output()
            .unwrap();
        if !path.status.success() {
            continue;
        }
        let h = clouds();
        let mut cmd = h.cmd(String::from_utf8(path.stdout).unwrap().trim());
        let activation = match shell {
            "fish" => {
                cmd.arg("--no-config");
                "guise activate fish | source"
            }
            "zsh" => {
                cmd.arg("-f");
                "eval \"$(guise activate zsh)\""
            }
            _ => "eval \"$(guise activate bash)\"",
        };
        let script = format!(
            r#"{activation}
guise use :prod
echo "$GUISE_ACTIVE_TARGET/$AWS_PROFILE/$CLOUDSDK_CORE_PROJECT"
guise environment rename work:prod live
guise rename work studio
echo "$GUISE_ACTIVE_TARGET/$CLOUDSDK_ACTIVE_CONFIG_NAME"
guise environment delete studio:live
echo "$GUISE_ACTIVE_TARGET/$AWS_PROFILE/$CLOUDSDK_CORE_PROJECT"
guise use studio:
echo "$GUISE_ACTIVE_PROFILE/$GUISE_ACTIVE_ENVIRONMENT/$APP_ENV"
guise off
echo "off:$GUISE_ACTIVE_TARGET/$APP_ENV/$CLOUDSDK_COMPUTE_REGION""#
        );
        let out = success(cmd.args(["-c", &script]).output().unwrap());
        for expected in [
            "work:prod/operations/prod-project",
            "studio:live/work-prod",
            "studio:staging/engineering/stage-project",
            "studio//base",
            "off://",
        ] {
            assert!(out.contains(expected), "{shell} {out}");
        }
    }
}
