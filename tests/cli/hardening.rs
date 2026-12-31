use super::{GUISE, Home, success};
use std::{
    fs,
    os::unix::fs::{PermissionsExt, symlink},
    process::Command,
};

#[test]
fn private_paths_reject_links_before_execution_or_provisioning() {
    let h = Home::new();
    h.ok(&[
        "create",
        "work",
        "--tools",
        "claude,gcloud,codex,aws,git,github,kubectl,gemini,pi,vercel",
    ]);
    let other = h.path("other");
    fs::write(&other, "fixture").unwrap();
    for file in [
        ".claude-work/.credentials.json",
        ".claude-work/.claude.json",
        ".config/gcloud-work/credentials.db",
        ".config/gcloud-work/access_tokens.db",
        ".config/gcloud-work/application_default_credentials.json",
        ".codex-work/auth.json",
        ".aws-work/credentials",
        ".config/gh-work/hosts.yml",
        ".config/git-work/config",
        ".kube-work/config",
        ".gemini-work/.gemini/oauth_creds.json",
        ".pi-work/auth.json",
        ".config/vercel-work/auth.json",
    ] {
        let local = h.path(file);
        symlink(&other, &local).unwrap();
        h.fails(&["init"]);
        h.fails(&["exec", "work", "--", "true"]);
        let report = h.cmd(GUISE).arg("doctor").output().unwrap();
        assert!(
            String::from_utf8_lossy(&report.stderr).contains(file),
            "{file}"
        );
        fs::remove_file(local).unwrap();
    }
    fs::hard_link(&other, h.path(".config/gcloud-work/credentials.db")).unwrap();
    h.fails(&["exec", "work", "--", "true"]);
    assert_eq!(fs::read_to_string(other).unwrap(), "fixture");
}

#[test]
fn diagnose_and_unbind_missing_directory_without_recreating_it() {
    let h = Home::new();
    h.profiles();
    h.ok(&["bind", "personal"]);
    let explanation = success(
        h.cmd(GUISE)
            .current_dir(h.path("work"))
            .arg("explain")
            .output()
            .unwrap(),
    );
    assert!(explanation.contains("~/work → work ✓"));
    assert!(explanation.contains("~ → personal"));
    assert!(!explanation.contains("~/personal"));
    fs::remove_dir(h.path("work")).unwrap();
    assert!(
        h.ok(&["doctor"])
            .contains("Missing bound directory: ~/work")
    );
    h.fails(&["bind", "work", "work"]);
    h.ok(&["unbind", "work"]);
    assert!(!h.path("work").exists());
    assert!(!h.ok(&["bindings"]).contains("work"));
    h.fails(&["unbind", "work"]);
    h.config("[profiles.work]\n[bindings]\n'~/gone/deep'='work'");
    h.ok(&["unbind", "~/gone/deep"]);
}

#[test]
fn deleted_project_selection_clears_environment_without_disabling_shims() {
    let h = Home::new();
    h.profiles();
    fs::write(h.path("guise.toml"), "profile='work'").unwrap();
    h.ok(&["trust"]);
    let result = h
        .cmd("bash")
        .args([
            "-c",
            r#"eval "$(guise activate bash)"
test "$GUISE_ACTIVE_PROFILE" = work || exit 1
guise delete work && exit 2
test -z "$GUISE_SESSION_DISABLED$GUISE_ACTIVE_PROFILE$CLAUDE_CONFIG_DIR" || exit 3
! guise current"#,
        ])
        .output()
        .unwrap();
    success(result);
}
#[test]
fn fish_restores_shim_priority_after_late_path_changes() {
    let fish = Command::new("sh")
        .args(["-c", "command -v fish"])
        .output()
        .unwrap();
    if !fish.status.success() {
        return;
    }
    let h = Home::new();
    h.ok(&["create", "personal", "--tools", "git,gh,vc"]);
    for bin in ["git", "gh", "vercel"] {
        h.script(bin, "exit 1");
    }
    let script = r#"
        function earlier_hook --on-event fish_preexec
            set -gx PATH $HOME/bin $PATH
        end
        function gh
            echo wrapper
        end
        guise activate fish | source
        guise use personal
        emit fish_prompt
        set -gx PATH $HOME/bin $PATH
        emit fish_preexec 'git status'
        command -s git gh vercel
        gh
        printf '%s\n' $PATH
    "#;
    let output = success(
        h.cmd(String::from_utf8(fish.stdout).unwrap().trim())
            .args(["--no-config", "-c", script])
            .output()
            .unwrap(),
    );
    let mut lines = output.lines();
    let shims = h.path(".local/share/guise/shims");
    for bin in ["git", "gh", "vercel"] {
        assert_eq!(lines.next(), shims.join(bin).to_str(), "{output}");
    }
    assert_eq!(lines.next(), Some("wrapper"), "{output}");
    assert_eq!(lines.next(), shims.to_str(), "{output}");
    assert!(!lines.any(|dir| Some(dir) == shims.to_str()), "{output}");
}

#[test]
fn doctor_checks_shell_drift_only_for_the_selected_target() {
    let h = Home::new();
    h.ok(&["create", "personal", "--tools", "claude"]);
    h.ok(&["create", "work", "--tools", "claude,gh"]);
    h.script("gh", "exit 1");
    let mut cmd = h.cmd(GUISE);
    cmd.args(["doctor", "--json"])
        .env("GUISE_SESSION_OVERRIDE", "personal:")
        .env("GUISE_SHELL", "fish")
        .env("CLAUDE_CONFIG_DIR", h.path(".claude-personal"))
        .env(
            "PATH",
            format!(
                "{}:{}:/usr/bin:/bin",
                h.path("bin").display(),
                h.path(".local/share/guise/shims").display()
            ),
        );
    let report = success(cmd.output().unwrap());
    assert!(report.contains("shims are not first"), "{report}");
    assert!(!report.contains("PATH bypasses"), "{report}");
    assert!(!report.contains("CLAUDE_CONFIG_DIR"), "{report}");

    cmd.env("GUISE_SESSION_OVERRIDE", "work");
    let report = success(cmd.output().unwrap());
    assert!(report.contains("PATH bypasses"), "{report}");
    assert!(report.contains("CLAUDE_CONFIG_DIR"), "{report}");
    assert!(report.contains("GH_CONFIG_DIR"), "{report}");
}

#[test]
fn doctor_reports_drift_without_repairing_it() {
    let h = Home::new();
    h.profiles();
    fs::create_dir_all(h.path(".claude/rules")).unwrap();
    h.ok(&["share", "work", "claude", "rules"]);
    fs::remove_file(h.path(".claude-work/rules")).unwrap();
    fs::set_permissions(h.path(".claude-work"), fs::Permissions::from_mode(0o755)).unwrap();
    fs::write(h.path("guise.toml"), "profile='personal'").unwrap();
    let report = success(
        h.cmd(GUISE)
            .env("GUISE_SESSION_OVERRIDE", "work")
            .env("GUISE_ACTIVE_PROFILE", "removed")
            .arg("doctor")
            .output()
            .unwrap(),
    );
    for warning in [
        "missing shared link",
        "0755",
        "requires trust",
        "deleted profile",
    ] {
        assert!(report.contains(warning), "{report}");
    }
    assert!(!h.path(".claude-work/rules").is_symlink());
}

#[test]
fn deletion_restores_automatic_selection_and_original_shell_values() {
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
        let activate = match shell {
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
            r#"{activate}
cd work
guise use personal
guise delete personal >/dev/null
echo "$GUISE_SESSION_OVERRIDE:$GUISE_ACTIVE_PROFILE:$CLOUDSDK_ACTIVE_CONFIG_NAME"
guise delete work >/dev/null
echo "$GUISE_ACTIVE_PROFILE:$CLOUDSDK_ACTIVE_CONFIG_NAME:$CLAUDE_CONFIG_DIR"
"#
        );
        let out = success(
            cmd.env("CLAUDE_CONFIG_DIR", "original")
                .args(["-c", &script])
                .output()
                .unwrap(),
        );
        assert_eq!(out, ":work:work\n::original\n", "{shell}");
    }
}
