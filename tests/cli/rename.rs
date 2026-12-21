use super::{Home, success};
use std::{fs, process::Command};

#[test]
fn rename_preserves_state_and_updates_only_global_references() {
    let h = Home::new();
    h.config(
        r#"default = "old_name"
[profiles.old_name]
description = "old_name"
tools = ["claude", "codex", "gcloud"]
[profiles.old_name.env]
APP_ENV = "old_name"
[profiles.old_name.gcloud]
project = "demo"
[profiles.old_name.claude]
share_rules = true
[profiles.other]
tools = []
[bindings]
"~/one" = "old_name"
"~/two" = "old_name"
"~/three" = "other""#,
    );
    fs::create_dir_all(h.path(".claude/rules")).unwrap();
    h.ok(&["init"]);
    let auth = h.path(".codex-old_name/auth.json");
    fs::write(&auth, "{}").unwrap();
    h.ok(&["rename", "old_name", "team"]);
    assert_eq!(h.ok(&["current"]), "team\n");
    let bindings = h.ok(&["bindings"]);
    assert_eq!(bindings.matches("→ team").count(), 2);
    assert!(bindings.contains("→ other"));
    assert!(h.ok(&["show", "team"]).contains("old_name"));
    assert_eq!(h.ok(&["__complete", "--", "rename", "te"]), "team\n");
    h.ok(&["rename", "team", "client"]);
    h.ok(&["init"]);
    let inspect = r#"echo "$GUISE_ACTIVE_PROFILE:$APP_ENV:$CLOUDSDK_ACTIVE_CONFIG_NAME:$CLOUDSDK_CORE_PROJECT:${CODEX_HOME##*/}:${CLAUDE_CONFIG_DIR##*/}""#;
    assert_eq!(
        h.ok(&["exec", "client", "--", "sh", "-c", inspect]),
        "client:old_name:old-name:demo:.codex-old_name:.claude-old_name\n"
    );
    assert!(h.path(".claude-old_name/rules").is_symlink());
    assert!(!h.path(".codex-client").exists());
    assert_eq!(fs::read_to_string(auth).unwrap(), "{}");
    h.ok(&["rename", "client", "old_name"]);
    assert!(
        !fs::read_to_string(h.path(".config/guise/config.toml"))
            .unwrap()
            .contains("storage_id")
    );
}

#[test]
fn rename_handles_inline_profiles_and_rejects_collisions_atomically() {
    let h = Home::new();
    h.config("profiles = { work = { tools = ['claude'] }, personal = { tools = [] } }\nbindings = { '~' = 'work' }");
    fs::write(h.path("guise.toml"), "profile='work'").unwrap();
    h.ok(&["trust"]);
    h.ok(&["rename", "work", "team"]);
    h.fails(&["current"]);
    assert_eq!(
        fs::read_to_string(h.path("guise.toml")).unwrap(),
        "profile='work'"
    );
    let file = h.path(".config/guise/config.toml");
    let before = fs::read(&file).unwrap();
    for args in [
        ["rename", "team", "team"],
        ["rename", "team", "personal"],
        ["rename", "missing", "new"],
        ["rename", "team", "../unsafe"],
        ["rename", "personal", "work"],
    ] {
        h.fails(&args);
    }
    h.fails(&["create", "work"]);
    assert_eq!(fs::read(file).unwrap(), before);
    assert!(!h.path(".claude-work").exists());
    h.config("[profiles.test]\nstorage_id='../unsafe'");
    h.fails(&["init"]);
}

#[test]
fn rename_follows_active_selection_without_pinning_automatic_shells() {
    for shell in ["bash", "zsh", "fish"] {
        let path = Command::new("sh")
            .args(["-c", &format!("command -v {shell}")])
            .output()
            .unwrap();
        if !path.status.success() {
            continue;
        }
        let h = Home::new();
        h.profiles();
        let path = String::from_utf8(path.stdout).unwrap();
        let mut cmd = h.cmd(path.trim());
        let activation = match shell {
            "fish" => {
                cmd.arg("--no-config");
                "guise activate fish | source".to_owned()
            }
            "zsh" => {
                cmd.arg("-f");
                "eval \"$(guise activate zsh)\"".to_owned()
            }
            _ => "eval \"$(guise activate bash)\"".to_owned(),
        };
        let script = format!(
            r#"{activation}
cd work
guise rename work team
echo "$GUISE_ACTIVE_PROFILE:$GUISE_SESSION_OVERRIDE:$CLOUDSDK_ACTIVE_CONFIG_NAME"
guise use personal
guise rename personal home
echo "$GUISE_ACTIVE_PROFILE:$GUISE_SESSION_OVERRIDE:$CLOUDSDK_ACTIVE_CONFIG_NAME"
guise auto
guise current"#
        );
        let out = success(cmd.args(["-c", &script]).output().unwrap());
        assert_eq!(
            out,
            "✓ Renamed work → team\nteam::work\n✓ Renamed personal → home\nhome:home:personal\nteam\n",
            "{shell}"
        );
    }
}
