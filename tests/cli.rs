use std::{
    fs,
    os::unix::fs::{PermissionsExt, symlink},
    path::PathBuf,
    process::{Command, Output},
};
use tempfile::TempDir;
#[path = "cli/adapters.rs"]
mod adapters;
#[path = "cli/aliases.rs"]
mod aliases;
#[path = "cli/completion.rs"]
mod completion;
#[path = "cli/environments.rs"]
mod environments;
#[path = "cli/hardening.rs"]
mod hardening;
#[path = "cli/opencode.rs"]
mod opencode;
#[path = "cli/rename.rs"]
mod rename;
#[path = "cli/skill.rs"]
mod skill;
#[path = "cli/statusline.rs"]
mod statusline;
#[path = "cli/verification.rs"]
mod verification;
const GUISE: &str = match option_env!("GUISE_TEST_BINARY") {
    Some(path) => path,
    None => env!("CARGO_BIN_EXE_guise"),
};
struct Home(TempDir);
fn success(out: Output) -> String {
    assert!(
        out.status.success(),
        "{}\n{}",
        String::from_utf8_lossy(&out.stderr),
        String::from_utf8_lossy(&out.stdout)
    );
    String::from_utf8(out.stdout).unwrap()
}
impl Home {
    fn new() -> Self {
        let h = Home(tempfile::tempdir().unwrap());
        fs::create_dir(h.path("bin")).unwrap();
        symlink(GUISE, h.path("bin/guise")).unwrap();
        h.ok(&["init"]);
        h
    }
    fn path(&self, s: &str) -> PathBuf {
        self.0.path().canonicalize().unwrap().join(s)
    }
    fn cmd(&self, bin: &str) -> Command {
        let mut cmd = Command::new(bin);
        cmd.env_clear()
            .current_dir(self.path(""))
            .env("HOME", self.path(""))
            .env(
                "PATH",
                format!("{}:/usr/bin:/bin", self.path("bin").display()),
            )
            .env("TERM", "dumb");
        cmd
    }
    fn ok(&self, args: &[&str]) -> String {
        success(self.cmd(GUISE).args(args).output().unwrap())
    }
    fn fails(&self, args: &[&str]) {
        let out = self.cmd(GUISE).args(args).output().unwrap();
        assert!(!out.status.success(), "{args:?}");
        assert!(!String::from_utf8_lossy(&out.stderr).contains("panicked"));
    }
    fn script(&self, name: &str, body: &str) {
        let p = self.path(&format!("bin/{name}"));
        fs::write(&p, format!("#!/bin/sh\n{body}\n")).unwrap();
        fs::set_permissions(p, fs::Permissions::from_mode(0o755)).unwrap();
    }
    fn profiles(&self) {
        for n in ["work", "personal"] {
            self.ok(&["create", n, "--tools", "claude,gcloud"]);
            fs::create_dir(self.path(n)).unwrap();
            self.ok(&["bind", n, n]);
        }
    }
    fn config(&self, s: &str) {
        fs::write(
            self.path(".config/guise/config.toml"),
            format!("schema_version=1\n{s}\n"),
        )
        .unwrap();
    }
}
#[test]
fn crud_and_concurrent_writers() {
    let h = Home::new();
    for n in ["..", "foo/bar", "-abc", "Work", "a.b", &"a".repeat(65)] {
        h.fails(&["create", n]);
    }
    h.fails(&["create", "ok", "--tools", "bogus"]);
    std::thread::scope(|s| {
        for n in ["work", "personal", "client-a"] {
            let home = &h;
            s.spawn(move || home.ok(&["create", n]));
        }
    });
    assert_eq!(
        h.ok(&["list", "--json"]).trim(),
        r#"["client-a","personal","work"]"#
    );
    h.fails(&["create", "work"]);
    h.ok(&["add", "work", "claude"]);
    let dir = h.path(".claude-work");
    assert_eq!(dir.metadata().unwrap().permissions().mode() & 0o777, 0o700);
    fs::write(dir.join("keep"), "ok").unwrap();
    h.ok(&["remove", "work", "claude"]);
    h.ok(&["add", "work", "claude"]);
    h.ok(&["bind", "work"]);
    h.ok(&["delete", "work"]);
    assert!(dir.join("keep").exists());
    assert_eq!(h.ok(&["current"]), "none\n");
}
#[test]
fn trust_precedence_and_component_matching() {
    let h = Home::new();
    h.profiles();
    fs::create_dir(h.path("workshop")).unwrap();
    fs::create_dir(h.path("work/sub")).unwrap();
    h.ok(&["bind", "personal", "work/sub"]);
    let current = |path: &str| {
        let mut c = h.cmd(GUISE);
        c.current_dir(h.path(path)).arg("current");
        c
    };
    assert_eq!(success(current("workshop").output().unwrap()), "none\n");
    assert_eq!(success(current("work/sub").output().unwrap()), "personal\n");
    let file = h.path("work/guise.toml");
    fs::write(&file, "profile='work'").unwrap();
    assert!(!current("work/sub").output().unwrap().status.success());
    success(
        h.cmd(GUISE)
            .current_dir(h.path("work"))
            .arg("trust")
            .output()
            .unwrap(),
    );
    assert_eq!(success(current("work/sub").output().unwrap()), "work\n");
    assert_eq!(
        success(
            current("work/sub")
                .env("GUISE_SESSION_OVERRIDE", "personal")
                .output()
                .unwrap()
        ),
        "personal\n"
    );
    fs::write(&file, "profile='work'\n").unwrap();
    assert!(!current("work").output().unwrap().status.success());
    h.fails(&["exec", "bad", "--", "true"]);
}
#[test]
fn default_adc_fallback_only_allows_gcloud_login() {
    let h = Home::new();
    h.profiles();
    let default = h.path(".config/gcloud");
    fs::create_dir(&default).unwrap();
    fs::write(default.join("application_default_credentials.json"), "{}").unwrap();
    h.fails(&["exec", "work", "--", "true"]);
    h.script("gcloud", "echo \"$CLOUDSDK_ACTIVE_CONFIG_NAME\"");
    h.script("claude", "exit 0");
    h.fails(&["exec", "work", "--", "claude"]);
    h.fails(&["exec", "work", "--", "gcloud", "projects", "list"]);
    h.fails(&["exec", "work", "--", "gcloud", "auth", "login", "--extra"]);
    assert_eq!(h.ok(&["login", "work", "gcloud"]), "work\n");
    h.script(
        "gcloud",
        r#"echo "$CLOUDSDK_ACTIVE_CONFIG_NAME:$*:$GOOGLE_APPLICATION_CREDENTIALS""#,
    );
    assert_eq!(
        h.ok(&["login", "work", "gcloud", "--adc"]),
        "work:auth application-default login:\n"
    );
    h.ok(&["bind", "personal"]);
    assert_eq!(
        h.ok(&["login", "gcloud", "--adc"]),
        "personal:auth application-default login:\n"
    );
    h.fails(&["login", "work", "claude", "--adc"]);
    let shim = h.path(".local/share/guise/shims/claude");
    let output = h.cmd(shim.to_str().unwrap()).output().unwrap();
    assert!(!output.status.success());
    assert!(String::from_utf8_lossy(&output.stderr).contains("guise login personal gcloud --adc"));
    fs::write(
        h.path(".config/gcloud-work/application_default_credentials.json"),
        "{}",
    )
    .unwrap();
    h.ok(&["exec", "work", "--", "true"]);
    h.fails(&["exec", "personal", "--", "true"]);
}
#[test]
fn xdg_and_custom_paths_are_separate() {
    let h = Home::new();
    let xdg = h.path("custom root");
    let run = |args: &[&str]| {
        success(
            h.cmd(GUISE)
                .env("XDG_CONFIG_HOME", &xdg)
                .env("XDG_DATA_HOME", &xdg)
                .args(args)
                .output()
                .unwrap(),
        )
    };
    run(&["init"]);
    run(&["create", "1_client", "--tools", "claude,gcloud"]);
    assert!(xdg.join("guise/shims/gcloud").is_symlink());
    assert!(
        xdg.join("gcloud-1_client/configurations/config_guise-1-client")
            .is_file()
    );
    assert!(h.path(".claude-1_client").is_dir());
    assert_eq!(h.ok(&["list", "--json"]), "[]\n");
}
#[test]
fn refuse_links_and_unsafe_purge() {
    let h = Home::new();
    fs::create_dir(h.path(".claude")).unwrap();
    symlink(h.path(".claude"), h.path(".claude-work")).unwrap();
    h.fails(&["create", "work", "--tools", "claude"]);
    h.config(
        "[profiles.client]\ntools=['claude']\n[profiles.client.claude]\nconfig_dir='~/my-data'",
    );
    h.ok(&["init"]);
    h.fails(&["delete", "client", "--purge"]);
    assert!(h.path("my-data").is_dir());
    assert_eq!(h.ok(&["list", "--json"]), "[\"client\"]\n");
}
#[test]
fn nested_shell_and_quoted_values() {
    let h = Home::new();
    h.config(
        r#"default='work'
[profiles.work]
tools=['claude']
[profiles.work.env]
APP_ENV="it's $(exit 8); 'quoted'"
[profiles.other]
tools=[]"#,
    );
    h.ok(&["init"]);
    assert!(!h.ok(&["env"]).contains("quoted"));
    let script = r#"eval "$(guise activate bash)"
echo "$APP_ENV"
guise use other
bash -c 'eval "$(guise activate bash)"; guise current; guise use work; guise current'
guise current
guise off
echo "$APP_ENV""#;
    let out = success(
        h.cmd("bash")
            .env("APP_ENV", "original")
            .args(["-c", script])
            .output()
            .unwrap(),
    );
    assert_eq!(
        out,
        "it's $(exit 8); 'quoted'\nother\nwork\nother\noriginal\n"
    );
}
#[test]
fn concurrent_profiles_do_not_cross() {
    let h = Home::new();
    h.profiles();
    h.script(
        "gcloud",
        "echo \"$CLOUDSDK_ACTIVE_CONFIG_NAME:$GUISE_ACTIVE_PROFILE\"",
    );
    std::thread::scope(|s| {
        for n in ["work", "personal", "work", "personal"] {
            let home = &h;
            s.spawn(move || {
                assert_eq!(home.ok(&["exec", n, "--", "gcloud"]), format!("{n}:{n}\n"))
            });
        }
    });
}
#[test]
fn deny_missing_tool_even_through_child_shim() {
    let h = Home::new();
    h.ok(&["create", "empty"]);
    h.script("claude", "echo native");
    h.fails(&["exec", "empty", "--", "sh", "-c", "claude"]);
    h.config("[settings]\nunconfigured='passthrough'\n[profiles.empty]\ntools=[]");
    assert_eq!(h.ok(&["exec", "empty", "--", "claude"]), "native\n");
}
#[test]
fn gcloud_named_configuration_and_adc() {
    let h = Home::new();
    h.config("[profiles.work]\ntools=['gcloud']\n[profiles.work.gcloud]\nconfiguration='dev-ops'\nproject='demo-project'");
    h.ok(&["init"]);
    let dir = h.path(".config/gcloud-work");
    let file = dir.join("configurations/config_dev-ops");
    assert!(file.exists());
    fs::write(&file, "[core]\n").unwrap();
    h.ok(&["init"]);
    assert_eq!(fs::read_to_string(file).unwrap(), "[core]\n");
    h.script("gcloud",r#"echo "$CLOUDSDK_ACTIVE_CONFIG_NAME:$CLOUDSDK_CORE_PROJECT:$CLOUDSDK_CORE_ACCOUNT:$GOOGLE_APPLICATION_CREDENTIALS:$*""#);
    let run = || {
        success(
            h.cmd(GUISE)
                .env("GOOGLE_APPLICATION_CREDENTIALS", "foreign")
                .env("CLOUDSDK_CORE_ACCOUNT", "foreign")
                .env("CLOUDSDK_ACTIVE_CONFIG_NAME", "wrong")
                .args(["login", "work", "gcloud"])
                .output()
                .unwrap(),
        )
    };
    assert_eq!(run(), "dev-ops:demo-project:::auth login\n");
    let adc = dir.join("application_default_credentials.json");
    fs::write(&adc, "{}").unwrap();
    assert!(run().contains(adc.to_str().unwrap()));
    h.fails(&["exec", "work", "--", "claude"]);
    h.config("[profiles.work.env]\nCLOUDSDK_CONFIG='foreign'");
    h.fails(&["list"]);
}
#[test]
fn missing_mise_guidance_respects_resolver_mode() {
    let h = Home::new();
    h.script("claude", "echo native");
    let run = |args: &[&str]| {
        h.cmd(GUISE)
            .env("PATH", h.path("bin"))
            .args(args)
            .output()
            .unwrap()
    };
    let link = "https://mise.jdx.dev/getting-started.html";
    let init = run(&["init"]);
    assert!(init.status.success());
    assert!(String::from_utf8_lossy(&init.stderr).contains(link));
    let doctor = success(run(&["doctor"]));
    assert!(doctor.contains("PATH (fallback)") && doctor.contains(link));
    for args in [
        &["which", "claude"][..],
        &["activate", "fish"],
        &["status", "--json"],
        &["current"],
    ] {
        let out = run(args);
        assert!(out.status.success() && out.stderr.is_empty());
        assert!(!String::from_utf8_lossy(&out.stdout).contains(link));
    }
    h.config("[settings]\nresolver='path'");
    assert!(run(&["init"]).stderr.is_empty());
    assert!(!success(run(&["doctor"])).contains(link));
    h.config("[settings]\nresolver='mise'");
    for args in [&["init"][..], &["which", "claude"]] {
        let out = run(args);
        let err = String::from_utf8_lossy(&out.stderr);
        assert!(!out.status.success() && err.contains(link) && err.contains("resolver = \"auto\""));
    }
    assert_eq!(success(run(&["doctor"])).matches(link).count(), 1);
    h.script("mise", "exit 1");
    let failed = run(&["which", "claude"]);
    let err = String::from_utf8_lossy(&failed.stderr);
    assert!(err.contains("mise could not resolve claude") && !err.contains(link));
}
#[test]
fn shims_mise_and_exit_status() {
    let h = Home::new();
    h.profiles();
    h.script("claude", "echo path");
    h.script("mise", r#"test "$1" = which &&
    test "$MISE_OFFLINE:$MISE_AUTO_INSTALL:$MISE_UPGRADE_AUTO_PRUNE:$MISE_LOCKFILE_AUTO_PRUNE" = 1:0:0:0 &&
    echo "$HOME/bin/selected""#);
    h.script(
        "selected",
        r#"echo "$CLAUDE_CONFIG_DIR:$ANTHROPIC_API_KEY:$CLAUDE_CODE_USE_VERTEX:$#:$1"; exit 37"#,
    );
    let shim = h.path(".local/share/guise/shims/claude");
    let out = h
        .cmd(shim.to_str().unwrap())
        .env("ANTHROPIC_API_KEY", "foreign")
        .env("CLAUDE_CODE_USE_VERTEX", "1")
        .current_dir(h.path("work"))
        .args(["two words", "--flag"])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(37));
    assert_eq!(
        String::from_utf8(out.stdout).unwrap(),
        format!("{}:::2:two words\n", h.path(".claude-work").display())
    );
    h.script("mise", r#"echo "$HOME/.local/share/guise/shims/claude""#);
    h.fails(&["which", "claude"]);
    h.config("[settings]\nresolver='path'");
    assert!(h.ok(&["which", "claude"]).ends_with("bin/claude\n"));
}
#[test]
fn compact_output_keeps_diagnostics_and_json_separate() {
    let h = Home::new();
    // Hosted runners may ship native tools with a valid signed-out status.
    for tool in ["mise", "claude", "gcloud"] {
        h.script(tool, "exit 1");
    }
    assert_eq!(
        h.ok(&["create", "work", "--tools", "claude,gcloud"]),
        "✓ Created work\n"
    );
    h.ok(&["bind", "work"]);
    assert_eq!(
        h.ok(&["status"]),
        "● work  binding · ~\n  claude      unknown\n  gcloud      unknown    · ADC missing\n"
    );
    assert_eq!(h.ok(&["list"]), "● work  claude · gcloud\n");
    assert!(h.ok(&["show", "work"]).contains("~/.claude-work"));
    let doctor = h.ok(&["doctor"]);
    assert!(doctor.contains("keychain isolation unverified"));
    assert!(!doctor.contains("Some("));
    let status: serde_json::Value = serde_json::from_str(&h.ok(&["status", "--json"])).unwrap();
    assert_eq!(status["profile"], "work");
    assert_eq!(status["details"]["tools"]["claude"]["exists"], true);
    assert!(h.ok(&["activate", "fish"]).contains("function guise"));
}
#[test]
fn sharing_overview_and_noninteractive_rules_are_read_only() {
    let h = Home::new();
    assert_eq!(h.ok(&["share"]), "No enabled tools support sharing.\n");
    h.profiles();
    h.ok(&["bind", "work"]);
    fs::create_dir(h.path(".claude")).unwrap();
    fs::write(h.path(".claude/CLAUDE.md"), "shared").unwrap();
    h.ok(&["share", "work", "claude", "instructions"]);
    let cfg = h.path(".config/guise/config.toml");
    let before = fs::read(&cfg).unwrap();
    let overview = h.ok(&["share"]);
    assert!(
        overview.starts_with(
            "● work\n  claude\n    instructions  shared\n    rules         not shared\n"
        )
    );
    assert!(overview.contains("\n\npersonal\n  claude\n    instructions  not shared"));
    h.fails(&["share", "work"]);
    h.fails(&["share", "work", "claude"]);
    h.fails(&["unshare"]);
    let out = h
        .cmd(GUISE)
        .args(["share", "work", "claude", "rules"])
        .output()
        .unwrap();
    assert!(!out.status.success());
    assert!(String::from_utf8_lossy(&out.stderr).contains("run interactively"));
    assert!(!h.path(".claude/rules").exists());
    assert_eq!(fs::read(cfg).unwrap(), before);
}
#[test]
fn sharing_commands_and_init_report_only_actual_changes() {
    let h = Home::new();
    h.profiles();
    let cfg = h.path(".config/guise/config.toml");
    let before = fs::read_to_string(&cfg).unwrap();
    let share = ["share", "work", "claude", "instructions"];
    h.fails(&share);
    h.fails(&["share", "work", "gcloud", "instructions"]);
    h.fails(&["share", "work", "claude", "credentials"]);
    assert_eq!(fs::read_to_string(&cfg).unwrap(), before);
    fs::create_dir_all(h.path(".claude/rules")).unwrap();
    fs::write(h.path(".claude/CLAUDE.md"), "shared").unwrap();
    assert_eq!(h.ok(&share), "✓ Shared CLAUDE.md → work\n");
    let local = h.path(".claude-work/CLAUDE.md");
    assert!(
        fs::read_to_string(&local)
            .unwrap()
            .contains("@~/.claude/CLAUDE.md")
    );
    assert!(!h.path(".claude-personal/CLAUDE.md").exists());
    assert_eq!(h.ok(&share), "✓ Already up to date\n");
    assert_eq!(h.ok(&["init"]), "✓ Already up to date\n");
    fs::remove_file(&local).unwrap();
    assert_eq!(h.ok(&["init"]), "✓ Shared CLAUDE.md → work\n");
    assert_eq!(
        h.ok(&["share", "work", "claude", "rules"]),
        "✓ Shared rules → work\n"
    );
    assert_eq!(
        h.ok(&["unshare", "work", "claude", "instructions"]),
        "✓ Unshared CLAUDE.md → work\n"
    );
    assert!(!local.exists());
    assert!(h.path(".claude-work/rules").is_symlink());
    assert_eq!(
        h.ok(&["unshare", "work", "claude", "rules"]),
        "✓ Unshared rules → work\n"
    );
    fs::remove_file(h.path(".local/share/guise/shims/claude")).unwrap();
    assert_eq!(h.ok(&["init"]), "✓ Shims updated\n");
    assert_eq!(h.ok(&["init"]), "✓ Already up to date\n");
}
#[test]
fn claude_sharing_is_opt_in_independent_and_reversible() {
    let h = Home::new();
    fs::create_dir_all(h.path(".claude/rules")).unwrap();
    fs::write(h.path(".claude/CLAUDE.md"), "shared").unwrap();
    fs::write(h.path(".claude/rules/example.md"), "rule").unwrap();
    let configure = |instructions: bool, rules: bool| {
        h.config(&format!("[profiles.work]\ntools=['claude']\n[profiles.work.claude]\nconfig_dir='~/custom'\nshare_instructions={instructions}\nshare_rules={rules}"));
        h.ok(&["init"]);
    };
    let local = h.path("custom/CLAUDE.md");
    let link = h.path("custom/rules");
    configure(false, false);
    assert!(!local.exists() && !link.is_symlink());
    fs::write(&local, "local only").unwrap();
    configure(true, false);
    assert!(!link.is_symlink());
    configure(true, true);
    configure(true, true);
    let text = fs::read_to_string(&local).unwrap();
    assert_eq!(text.matches("@~/.claude/CLAUDE.md").count(), 1);
    assert!(text.ends_with("local only"));
    assert_eq!(link.read_link().unwrap(), h.path(".claude/rules"));
    configure(false, true);
    assert_eq!(fs::read_to_string(&local).unwrap(), "local only");
    assert!(link.is_symlink());
    configure(false, false);
    assert!(!link.is_symlink());
    assert_eq!(
        fs::read_to_string(h.path(".claude/rules/example.md")).unwrap(),
        "rule"
    );
    assert_eq!(
        fs::read_to_string(h.path(".claude/CLAUDE.md")).unwrap(),
        "shared"
    );
}
#[test]
fn claude_sharing_preserves_manual_links_and_refuses_conflicts() {
    let h = Home::new();
    h.ok(&["create", "work", "--tools", "claude"]);
    let options = "[profiles.work]\ntools=['claude']\n[profiles.work.claude]";
    h.config(&format!("{options}\nshare_rules='true'"));
    h.fails(&["init"]);
    h.config(&format!(
        "{options}\nshare_rules=true\nshare_instructions=true"
    ));
    h.fails(&["init"]);
    fs::create_dir_all(h.path(".claude/rules")).unwrap();
    fs::write(h.path(".claude/CLAUDE.md"), "shared").unwrap();
    let local = h.path(".claude-work/CLAUDE.md");
    let link = h.path(".claude-work/rules");
    fs::create_dir(&link).unwrap();
    h.fails(&["init"]);
    assert!(!local.exists());
    fs::remove_dir(&link).unwrap();
    symlink(h.path(".claude/rules"), &link).unwrap();
    let manual = "@~/.claude/CLAUDE.md\n";
    fs::write(&local, manual).unwrap();
    h.ok(&["init"]);
    h.config(options);
    h.ok(&["init"]);
    assert!(link.is_symlink());
    assert_eq!(fs::read_to_string(&local).unwrap(), manual);
}
#[test]
fn claude_drift_warns_without_leaking_values_and_shim_clears_overrides() {
    let h = Home::new();
    h.ok(&["create", "work", "--tools", "claude"]);
    h.ok(&["bind", "work"]);
    h.script("claude",r#"test "$CLAUDE_CONFIG_DIR" = "${HOME%/}/.claude-work" || exit 3
test -z "$CLAUDE_SECURESTORAGE_CONFIG_DIR$CLAUDE_CODE_USER_EMAIL$CLAUDE_CODE_OAUTH_REFRESH_TOKEN" || exit 4
echo '{"loggedIn":true}'"#);
    let drift = |bin: &str| {
        let mut cmd = h.cmd(bin);
        cmd.env("CLAUDE_CONFIG_DIR", "foreign")
            .env("CLAUDE_SECURESTORAGE_CONFIG_DIR", "foreign")
            .env("CLAUDE_CODE_USER_EMAIL", "foreign")
            .env("CLAUDE_CODE_OAUTH_REFRESH_TOKEN", "foreign");
        cmd
    };
    let out = drift(GUISE).arg("status").output().unwrap();
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(err.contains("PATH bypasses") && err.contains("CLAUDE_SECURESTORAGE_CONFIG_DIR"));
    assert!(!err.contains("foreign"));
    assert!(success(out).contains("signed in"));
    success(
        drift(h.path(".local/share/guise/shims/claude").to_str().unwrap())
            .output()
            .unwrap(),
    );
}
#[test]
fn status_uses_native_profile_auth_and_separates_adc() {
    let h = Home::new();
    h.profiles();
    h.ok(&["bind", "work"]);
    h.script("claude",r#"test "$*" = 'auth status --json' && test "$CLAUDE_CONFIG_DIR" = "${HOME%/}/.claude-work" && test -z "$ANTHROPIC_API_KEY" || exit 2
    echo '{"loggedIn":true,"email":"private@example.invalid"}'"#);
    h.script("gcloud",r#"test "$CLOUDSDK_ACTIVE_CONFIG_NAME" = work && test "$CLOUDSDK_CONFIG" = "${HOME%/}/.config/gcloud-work" && test "$1 $2" = 'auth list' || exit 2
    echo '[]'"#);
    fs::write(
        h.path(".config/gcloud-work/application_default_credentials.json"),
        "{}",
    )
    .unwrap();
    let out = h
        .cmd(GUISE)
        .env("ANTHROPIC_API_KEY", "foreign")
        .args(["status", "--show-identity"])
        .output()
        .unwrap();
    assert_eq!(
        success(out),
        "● work  binding · ~\n  claude      signed in  · private@example.invalid\n  gcloud      signed out · ADC present\n"
    );
    assert!(
        !h.ok(&["status", "--json"])
            .contains("private@example.invalid")
    );
    let signed_in: serde_json::Value =
        serde_json::from_str(&h.ok(&["status", "--show-identity", "--json"])).unwrap();
    assert_eq!(
        signed_in["details"]["tools"]["claude"]["email"],
        "private@example.invalid"
    );
    h.script("claude", r#"echo '{"loggedIn":true}'"#);
    assert!(h.ok(&["status"]).contains("claude      signed in\n"));
    h.script(
        "claude",
        r#"echo '{"loggedIn":false,"email":"stale@example.invalid"}'; exit 1"#,
    );
    h.script("gcloud", r#"echo '[{"status":"ACTIVE"}]'"#);
    let status =
        || serde_json::from_str::<serde_json::Value>(&h.ok(&["status", "--json"])).unwrap();
    let tools = &status()["details"]["tools"];
    assert_eq!(tools["claude"]["authenticated"], false);
    assert!(tools["claude"].get("email").is_none());
    assert_eq!(tools["gcloud"]["authenticated"], true);
    assert_eq!(tools["gcloud"]["adc_present"], true);
    h.script("claude", "echo invalid");
    h.script("gcloud", "echo '[]'; exit 2");
    let tools = &status()["details"]["tools"];
    for tool in ["claude", "gcloud"] {
        assert!(tools[tool].get("authenticated").unwrap().is_null());
    }
}
#[test]
fn shared_codex_settings_do_not_block_other_profiles() {
    let h = Home::new();
    h.ok(&["create", "personal", "--tools", "codex"]);
    h.ok(&["create", "work", "--tools", "claude"]);
    h.ok(&["bind", "work"]);
    let shared = h.path(".codex/config.toml");
    fs::create_dir(h.path(".codex")).unwrap();
    fs::write(&shared, "# shared settings").unwrap();
    let link = h.path(".codex-personal/config.toml");
    symlink(&shared, &link).unwrap();
    assert_eq!(h.ok(&["current"]), "work\n");
    h.ok(&["__hook", "fish", "refresh"]);
    h.ok(&["init"]);
    assert_eq!(link.read_link().unwrap(), shared);
    assert_eq!(fs::read_to_string(shared).unwrap(), "# shared settings");
    h.script("codex", r#"echo "$CODEX_HOME""#);
    assert_eq!(
        h.ok(&["exec", "personal", "--", "codex"]).trim(),
        h.path(".codex-personal").to_str().unwrap()
    );
}
#[test]
fn codex_shares_only_selected_resources() {
    let h = Home::new();
    h.ok(&["create", "personal", "--tools", "claude,codex"]);
    let dir = h.path(".codex-personal");
    let global = h.path(".codex");
    let instructions = ["share", "personal", "codex", "instructions"];
    let rules = ["share", "personal", "codex", "rules"];
    h.fails(&instructions);
    h.fails(&rules);
    h.fails(&["share", "personal", "codex", "auth"]);
    assert!(!global.exists());
    fs::create_dir_all(global.join("rules")).unwrap();
    fs::write(global.join("AGENTS.md"), "global").unwrap();
    fs::write(global.join("rules/default.rules"), "example").unwrap();
    fs::write(dir.join("auth.json"), "{}").unwrap();
    assert_eq!(h.ok(&instructions), "✓ Shared AGENTS.md → personal\n");
    assert_eq!(h.ok(&instructions), "✓ Already up to date\n");
    assert!(!dir.join("rules").exists());
    h.ok(&rules);
    assert!(
        h.ok(&["share"])
            .contains("  codex\n    instructions  shared\n    rules         shared")
    );
    assert_eq!(
        dir.join("AGENTS.md").read_link().unwrap(),
        global.join("AGENTS.md")
    );
    assert_eq!(dir.join("rules").read_link().unwrap(), global.join("rules"));
    assert!(!h.path(".claude-personal/rules").exists());
    assert_eq!(h.ok(&["init"]), "✓ Already up to date\n");
    h.ok(&["unshare", "personal", "codex", "instructions"]);
    assert!(!dir.join("AGENTS.md").is_symlink());
    assert!(dir.join("rules").is_symlink());
    h.ok(&["unshare", "personal", "codex", "rules"]);
    assert!(!dir.join("rules").is_symlink());
    assert_eq!(
        fs::read_to_string(global.join("AGENTS.md")).unwrap(),
        "global"
    );
    assert_eq!(
        fs::read_to_string(global.join("rules/default.rules")).unwrap(),
        "example"
    );
    assert_eq!(fs::read_to_string(dir.join("auth.json")).unwrap(), "{}");
}
#[test]
fn codex_sharing_preserves_local_files_and_manual_links() {
    let h = Home::new();
    h.ok(&["create", "work", "--tools", "codex"]);
    let local = h.path(".codex-work/AGENTS.md");
    let source = h.path(".codex/AGENTS.md");
    fs::create_dir_all(h.path(".codex/rules")).unwrap();
    fs::write(&local, "local").unwrap();
    fs::write(&source, "shared").unwrap();
    let share = ["share", "work", "codex", "instructions"];
    h.fails(&share);
    assert_eq!(fs::read_to_string(&local).unwrap(), "local");
    fs::remove_file(&local).unwrap();
    symlink(&source, &local).unwrap();
    h.ok(&share);
    h.ok(&["unshare", "work", "codex", "instructions"]);
    assert_eq!(local.read_link().unwrap(), source);
    fs::create_dir(h.path(".codex-work/rules")).unwrap();
    h.fails(&["share", "work", "codex", "rules"]);
    assert!(!h.path(".codex-work/rules").is_symlink());
}
#[test]
fn codex_isolation_login_and_status() {
    let h = Home::new();
    h.ok(&["create", "work", "--tools", "codex"]);
    h.ok(&["create", "personal"]);
    h.ok(&["bind", "work"]);
    let dir = h.path(".codex-work");
    assert_eq!(dir.metadata().unwrap().permissions().mode() & 0o777, 0o700);
    assert!(!h.path(".codex").exists());
    h.script(
        "codex",
        r#"test "$CODEX_HOME" = "${HOME%/}/.codex-work" || exit 2
    test -z "$CODEX_API_KEY$OPENAI_API_KEY$CODEX_ACCESS_TOKEN$OPENAI_BASE_URL" || exit 3
    echo "$*""#,
    );
    for args in [&["login", "work", "codex"][..], &["login", "codex"]] {
        let out = h
            .cmd(GUISE)
            .args(args)
            .env("CODEX_HOME", "foreign")
            .env("OPENAI_API_KEY", "foreign")
            .env("CODEX_API_KEY", "foreign")
            .env("CODEX_ACCESS_TOKEN", "foreign")
            .env("OPENAI_BASE_URL", "foreign")
            .output()
            .unwrap();
        assert_eq!(success(out), "login\n");
    }
    assert_eq!(
        h.ok(&["exec", "work", "--", "codex", "login", "--device-auth"]),
        "login --device-auth\n"
    );
    h.fails(&["exec", "personal", "--", "codex"]);
    h.script(
        "codex",
        r#"test "$*" = 'login status' || exit 2
    echo 'Logged in using ChatGPT' >&2"#,
    );
    assert!(h.ok(&["status"]).contains("codex       signed in\n"));
    h.script("codex", "echo 'Not logged in' >&2; exit 1");
    let status =
        || serde_json::from_str::<serde_json::Value>(&h.ok(&["status", "--json"])).unwrap();
    assert_eq!(
        status()["details"]["tools"]["codex"]["authenticated"],
        false
    );
    h.script("codex", "echo 'Error checking login status' >&2; exit 1");
    assert!(status()["details"]["tools"]["codex"]["authenticated"].is_null());
    symlink(h.path(".codex/auth.json"), dir.join("auth.json")).unwrap();
    h.fails(&["login", "work", "codex"]);
}
#[test]
fn directory_statusline_is_interactive_and_only_reports_profile_changes() {
    let h = Home::new();
    h.profiles();
    fs::create_dir(h.path("work/sub")).unwrap();
    let config = h.path(".config/guise/config.toml");
    let base = fs::read_to_string(&config).unwrap();
    for shell in ["fish", "bash", "zsh"] {
        let path = Command::new("sh")
            .args(["-c", &format!("command -v {shell}")])
            .output()
            .unwrap();
        if !path.status.success() {
            continue;
        }
        let path = String::from_utf8(path.stdout).unwrap();
        for (setting, override_value, interactive, expected) in [
            (None, None, true, false),
            (Some(true), None, true, true),
            (Some(true), Some("0"), true, false),
            (Some(false), Some("1"), true, true),
            (Some(true), Some("on"), false, false),
        ] {
            let settings = setting
                .map(|v| format!("\n[settings]\nstatusline = {v}\n"))
                .unwrap_or_default();
            fs::write(&config, format!("{base}{settings}")).unwrap();
            let mut cmd = h.cmd(path.trim());
            if let Some(value) = override_value {
                cmd.env("GUISE_STATUSLINE", value);
            }
            let activate = match shell {
                "fish" => {
                    cmd.arg("--no-config");
                    "guise activate fish | source".to_owned()
                }
                "bash" => {
                    cmd.args(["--noprofile", "--norc"]);
                    r#"eval "$(guise activate bash)""#.to_owned()
                }
                _ => {
                    cmd.arg("-f");
                    r#"eval "$(guise activate zsh)""#.to_owned()
                }
            };
            if interactive {
                cmd.arg("-i");
            }
            let script = format!(
                r#"{activate}
cd work; cd sub; cd ../../personal; cd ..
guise use work; cd personal; guise off; cd ..
echo done"#
            );
            let out = cmd.args(["-c", &script]).output().unwrap();
            let stderr = String::from_utf8_lossy(&out.stderr).into_owned();
            assert_eq!(success(out), "done\n", "{shell}: {stderr}");
            let lines: Vec<_> = stderr
                .lines()
                .filter(|l| l.starts_with("guise  "))
                .collect();
            if expected {
                assert_eq!(
                    lines,
                    [
                        "guise  → work (via ~/work)  ·  tools: claude, gcloud",
                        "guise  → personal (via ~/personal)  ·  tools: claude, gcloud",
                    ],
                    "{shell}: {stderr}"
                );
            } else {
                assert!(lines.is_empty(), "{shell}: {stderr}");
            }
        }
    }
}

#[test]
fn shell_switching() {
    let h = Home::new();
    h.profiles();
    for n in ["work", "personal"] {
        h.ok(&["add", n, "codex"]);
    }
    h.script("codex", r#"echo "${CODEX_HOME##*/}:$OPENAI_API_KEY""#);
    h.script("gcloud", r#"echo "$CLOUDSDK_ACTIVE_CONFIG_NAME""#);
    for shell in ["bash", "zsh", "fish"] {
        let exe = Command::new("sh")
            .args(["-c", &format!("command -v {shell}")])
            .output()
            .unwrap();
        if !exe.status.success() {
            eprintln!("missing {shell}");
            continue;
        }
        let exe = String::from_utf8(exe.stdout).unwrap();
        let mut cmd = h.cmd(exe.trim());
        let script = if shell == "fish" {
            cmd.arg("--no-config");
            "guise activate fish | source".to_owned()
        } else {
            if shell == "zsh" {
                cmd.arg("-f");
            }
            format!("eval \"$(guise activate {shell})\"")
        };
        let script = format!(
            r#"{script}
cd work; echo "auto:$CLOUDSDK_ACTIVE_CONFIG_NAME:$ANTHROPIC_API_KEY"
guise use personal; cd ..; echo "manual:$CLOUDSDK_ACTIVE_CONFIG_NAME"
guise exec work -- gcloud
gcloud
codex
guise exec work -- codex
guise auto; echo "restored:$ANTHROPIC_API_KEY"
cd personal; guise off; echo "off:$ANTHROPIC_API_KEY:$OPENAI_API_KEY:$CODEX_HOME"
"#
        );
        let out = cmd
            .env("ANTHROPIC_API_KEY", "original")
            .env("OPENAI_API_KEY", "original")
            .env("CODEX_HOME", "previous")
            .args(["-c", &script])
            .output()
            .unwrap();
        assert_eq!(
            String::from_utf8_lossy(&out.stdout),
            "auto:work:\nmanual:personal\nwork\npersonal\n.codex-personal:\n.codex-work:\nrestored:original\noff:original:original:previous\n",
            "{shell}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
    }
}
