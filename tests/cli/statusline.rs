use super::{GUISE, Home};
use serde_json::{Value, json};
use std::{fs, os::unix::fs::symlink, path::Path};

const SHARE: &[&str] = &["share", "work", "claude", "statusline"];
const UNSHARE: &[&str] = &["unshare", "work", "claude", "statusline"];

fn setup() -> Home {
    let h = Home::new();
    h.ok(&["create", "work", "--tools", "claude"]);
    fs::create_dir(h.path(".claude")).unwrap();
    h
}

fn read(file: &Path) -> Value {
    serde_json::from_slice(&fs::read(file).unwrap()).unwrap()
}

#[test]
fn syncs_only_statusline_and_removes_only_the_owned_value() {
    let h = setup();
    let source = h.path(".claude/settings.json");
    let local = h.path(".claude-work/settings.json");
    let original = json!({"theme":"dark", "permissions":{"allow":["Read"]}});
    fs::write(&local, original.to_string()).unwrap();
    let mut shared = json!({"env":{"UNRELATED":"ignored"}, "statusLine":{"type":"command","command":"~/.claude/status.sh","padding":0}});
    fs::write(&source, shared.to_string()).unwrap();
    assert!(
        h.ok(&["__complete", "--", "share", "work", "claude", "stat"])
            .contains("statusline")
    );
    h.ok(SHARE);
    let mut expected = original.clone();
    expected["statusLine"] = shared["statusLine"].clone();
    assert_eq!(read(&local), expected);
    assert!(!local.is_symlink());
    assert!(h.ok(&["share"]).contains("statusline    shared"));
    assert_eq!(h.ok(SHARE), "✓ Already up to date\n");
    assert!(
        !fs::read_to_string(h.path(".claude-work/.guise-shared-statusline"))
            .unwrap()
            .contains("status.sh")
    );
    shared["statusLine"]["padding"] = json!(2);
    fs::write(&source, shared.to_string()).unwrap();
    assert!(h.ok(&["doctor"]).contains("outdated"));
    assert_eq!(read(&local), expected);
    h.ok(&["init"]);
    assert_eq!(read(&local)["statusLine"], shared["statusLine"]);
    assert_eq!(h.ok(&["init"]), "✓ Already up to date\n");
    fs::remove_file(source).unwrap();
    h.ok(UNSHARE);
    assert_eq!(read(&local), original);
    assert_eq!(h.ok(UNSHARE), "✓ Already up to date\n");
}

#[test]
fn protects_manual_values_and_links_and_never_runs_the_command() {
    let h = setup();
    let source = h.path(".claude/settings.json");
    let local = h.path(".claude-work/settings.json");
    let shared = r#"{"statusLine":{"type":"command","command":"touch should-not-run"}}"#;
    fs::write(&source, shared).unwrap();
    symlink(&source, &local).unwrap();
    h.fails(SHARE);
    assert!(local.is_symlink());
    fs::remove_file(&local).unwrap();
    fs::write(&local, shared).unwrap();
    h.fails(SHARE);
    h.ok(UNSHARE);
    assert_eq!(fs::read_to_string(&local).unwrap(), shared);
    fs::remove_file(&local).unwrap();
    h.ok(SHARE);
    h.ok(UNSHARE);
    assert!(!local.exists());
    h.ok(SHARE);
    let edited = r#"{"statusLine":{"type":"command","command":"my-local-command"}}"#;
    fs::write(&local, edited).unwrap();
    h.fails(&["init"]);
    h.ok(UNSHARE);
    assert_eq!(fs::read_to_string(&local).unwrap(), edited);
    assert_eq!(fs::read_to_string(&source).unwrap(), shared);
    assert!(!h.path("should-not-run").exists());
}

#[test]
fn invalid_settings_never_enable_sharing_or_leak_contents() {
    let h = setup();
    let source = h.path(".claude/settings.json");
    let local = h.path(".claude-work/settings.json");
    let cfg = h.path(".config/guise/config.toml");
    let before = fs::read(&cfg).unwrap();
    h.fails(SHARE);
    for invalid in [
        "{broken",
        "{}",
        r#"{"statusLine":{"type":"command","command":" "}}"#,
        r#"{"statusLine":{"type":"command","command":"example","env":{"token":"private-fixture"}}}"#,
    ] {
        fs::write(&source, invalid).unwrap();
        let out = h.cmd(GUISE).args(SHARE).output().unwrap();
        assert!(!out.status.success());
        assert!(!String::from_utf8_lossy(&out.stderr).contains("private-fixture"));
        assert!(!local.exists());
    }
    fs::write(
        &source,
        r#"{"statusLine":{"type":"command","command":"example"}}"#,
    )
    .unwrap();
    fs::write(&local, "broken").unwrap();
    h.fails(SHARE);
    assert_eq!(fs::read_to_string(&local).unwrap(), "broken");
    assert_eq!(fs::read(cfg).unwrap(), before);
}
