use super::*;

#[test]
fn aliases_select_the_same_storage_settings_and_probes() {
    let h = Home::new();
    h.ok(&["create", "gh", "--tools", "vc,vercel,git"]);
    h.ok(&["add", "gh", "gh"]);
    h.fails(&["add", "gh", "github"]);
    h.ok(&["set", "gh", "gh.account", "team-reader"]);
    h.script(
        "gh",
        r#"case "$1" in
    auth) echo "$GH_CONFIG_DIR";;
    api) echo team-reader;;
    *) exit 1;;
esac"#,
    );
    h.script("vc", "echo alias");
    h.script("vercel", "echo primary");
    h.ok(&["bind", "gh"]);
    let login = h.ok(&["login", "gh", "gh"]);
    assert!(login.trim().ends_with("/gh-gh"));
    assert_eq!(login, h.ok(&["login", "github"]));
    assert_eq!(login, h.ok(&["login", "gh"]));
    assert_eq!(h.ok(&["which", "github"]), h.ok(&["which", "gh"]));
    assert!(h.ok(&["which", "vc"]).trim().ends_with("/bin/vc"));
    assert_eq!(h.ok(&["exec", "gh", "--", "vc"]), "alias\n");
    let verified: serde_json::Value =
        serde_json::from_str(&h.ok(&["verify", "gh", "gh", "--json"])).unwrap();
    assert_eq!(verified["tools"]["github"]["verification"], "matched");
    assert!(verified["tools"].get("gh").is_none());
    let config = || {
        fs::read_to_string(h.path(".config/guise/config.toml"))
            .unwrap()
            .parse::<toml::Table>()
            .unwrap()
    };
    let p = &config()["profiles"]["gh"];
    assert_eq!(p["github"]["account"].as_str(), Some("team-reader"));
    assert_eq!(
        p["tools"]
            .as_array()
            .unwrap()
            .iter()
            .map(|t| t.as_str().unwrap())
            .collect::<Vec<_>>(),
        ["vercel", "git", "github"]
    );
    h.ok(&["unset", "gh", "gh.account"]);
    h.ok(&["remove", "gh", "gh"]);
    h.ok(&["remove", "gh", "vc"]);
    assert_eq!(
        config()["profiles"]["gh"]["tools"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
}

#[test]
fn aliases_work_in_environment_lists_and_completions() {
    let h = Home::new();
    h.ok(&["create", "work", "--tools", "gh,github"]);
    h.ok(&["environment", "create", "work:test", "--tools", "vercel,vc"]);
    let complete = |words: &[&str]| h.ok(&[&["__complete", "--"][..], words].concat());
    for command in ["login", "verify", "remove"] {
        assert_eq!(complete(&[command, "work", "g"]), "gh\ngithub\n");
    }
    assert_eq!(complete(&["add", "work", "v"]), "vc\nvercel\n");
    assert_eq!(complete(&["set", "work", "gh.a"]), "gh.account\n");
    assert_eq!(
        complete(&["create", "new", "--tools=gh,git"]),
        "--tools=gh,git\n"
    );
    assert_eq!(complete(&["create", "new", "--tools", "vercel,v"]), "");
    assert_eq!(complete(&["isolate", "work:test", "gh", "g"]), "");
    h.ok(&["add", "work", "git"]);
    assert_eq!(complete(&["isolate", "work:test", "git,gh"]), "git,gh\n");
    assert_eq!(complete(&["isolate", "work:test", "gh,g"]), "gh,git\n");
    h.ok(&["isolate", "work:test", "github,gh"]);
    h.ok(&["inherit", "work:test", "gh"]);
    h.ok(&["remove", "work:test", "gh"]);
    h.ok(&["add", "work:test", "gh"]);
}

#[test]
fn disabled_commands_explain_recovery_without_running_native_tools() {
    let h = Home::new();
    h.ok(&["create", "other", "--tools", "gh"]);
    h.ok(&["create", "work"]);
    h.ok(&["environment", "create", "work:test"]);
    h.ok(&["set", "work", "default_environment", "test"]);
    h.ok(&["bind", "work"]);
    h.script("gh", "touch ran");
    let error = |out: Output| {
        assert!(!out.status.success());
        String::from_utf8(out.stderr).unwrap()
    };
    let fail = |args: &[&str]| error(h.cmd(GUISE).args(args).output().unwrap());
    for message in [
        error(
            h.cmd(h.path(".local/share/guise/shims/gh").to_str().unwrap())
                .output()
                .unwrap(),
        ),
        fail(&["exec", "work", "--", "gh", "pr", "view"]),
        fail(&["verify", "work", "gh"]),
        fail(&["login", "work", "gh"]),
    ] {
        assert!(message.contains("guise add work:test gh"), "{message}");
        assert!(message.contains("guise login work:test gh"), "{message}");
    }
    let parent = fail(&["exec", "work:", "--", "gh"]);
    assert!(parent.contains("guise add work gh"));
    assert!(parent.contains("guise login work: gh"));
    assert!(!fail(&["exec", "work", "--", "git"]).contains("guise login"));
    assert!(fail(&["add", "work", "githbu"]).contains("Did you mean github?"));
    let invalid = h
        .cmd(GUISE)
        .args(["verify", "work", "gh", "--json"])
        .output()
        .unwrap();
    assert_eq!(invalid.status.code(), Some(1));
    assert!(invalid.stderr.is_empty());
    let response: serde_json::Value = serde_json::from_slice(&invalid.stdout).unwrap();
    assert_eq!(response["error"]["code"], "invalid_request");
    assert!(!h.path("ran").exists());
}
