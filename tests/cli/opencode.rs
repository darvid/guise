use super::*;

#[test]
fn resolves_each_location_without_inheriting_the_server_session() {
    let h = Home::new();
    h.config(
        r#"
default = "personal"
[profiles.personal]
tools = ["claude"]
[profiles.work]
tools = ["claude"]
storage_id = "company"
[profiles.client]
tools = ["claude"]
[profiles.client.claude]
config_dir = "~/other"
[bindings]
"~/work" = "work"
"~/work/client" = "client"
"#,
    );
    fs::create_dir_all(h.path("work/client/repo")).unwrap();
    for (dir, expected) in [
        ("", ".claude-personal"),
        ("work", ".claude-company"),
        ("work/client/repo", "other"),
    ] {
        let out = success(
            h.cmd(GUISE)
                .current_dir(h.path(dir))
                .env("GUISE_SESSION_OVERRIDE", "personal")
                .env("GUISE_SESSION_DISABLED", "1")
                .arg("opencode")
                .output()
                .unwrap(),
        );
        assert_eq!(
            serde_json::from_str::<serde_json::Value>(&out).unwrap(),
            serde_json::json!({"configDir": h.path(expected)})
        );
    }
    fs::write(h.path("guise.toml"), "profile = 'work'").unwrap();
    h.fails(&["opencode"]);
    h.ok(&["trust"]);
    assert!(h.ok(&["opencode"]).contains(".claude-company"));
}

#[test]
fn respects_disabled_claude_and_passthrough() {
    let h = Home::new();
    assert_eq!(h.ok(&["opencode"]).trim(), "{}");
    let config = "default='dev'\n[profiles.dev]\ntools=['codex']";
    h.config(config);
    h.fails(&["opencode"]);
    h.config(&format!("{config}\n[settings]\nunconfigured='passthrough'"));
    assert_eq!(h.ok(&["opencode"]).trim(), "{}");
}

#[test]
fn plugin_install_is_idempotent_and_preserves_foreign_files() {
    let h = Home::new();
    let file = h.path(".config/opencode/plugins/guise.js");
    let install = ["opencode", "--install"];
    let uninstall = ["opencode", "--uninstall"];
    h.ok(&install);
    let original = fs::read_to_string(&file).unwrap();
    assert!(original.contains(GUISE));
    h.ok(&install);
    assert_eq!(fs::read_to_string(&file).unwrap(), original);
    h.ok(&uninstall);
    assert!(!file.exists());
    fs::write(&file, "user plugin").unwrap();
    h.fails(&install);
    h.fails(&uninstall);
    assert_eq!(fs::read_to_string(file).unwrap(), "user plugin");
}
