use super::{GUISE, Home, fs, success, symlink};

fn configured(tools: &str, settings: &str) -> Home {
    let h = Home::new();
    h.config(&format!(
        "default='work'\n[profiles.work]\ntools=[{tools}]\n{settings}"
    ));
    h.ok(&["init"]);
    h
}

#[test]
fn shared_settings_reject_credential_fields_and_auth_links() {
    let h = configured("'pi','codex'", "");
    fs::create_dir_all(h.path(".pi/agent")).unwrap();
    let source = h.path(".pi/agent/settings.json");
    fs::write(&source, r#"{"provider":{"apiKey":"example"}}"#).unwrap();
    h.fails(&["share", "work", "pi", "settings"]);
    assert!(!h.path(".pi-work/settings.json").exists());
    fs::write(&source, r#"{"theme":"dark"}"#).unwrap();
    h.ok(&["share", "work", "pi", "settings"]);
    assert_eq!(
        h.path(".pi-work/settings.json").read_link().unwrap(),
        source
    );
    fs::create_dir(h.path(".codex")).unwrap();
    fs::write(h.path(".codex/auth.json"), "{}").unwrap();
    symlink(h.path(".codex/auth.json"), h.path(".codex/AGENTS.md")).unwrap();
    h.fails(&["share", "work", "codex", "instructions"]);
}

#[test]
fn existing_inline_profiles_can_accept_tool_settings_after_add() {
    let h = Home::new();
    h.config("profiles = { work = { tools = ['claude'] }, other = { tools = [] } }");
    h.ok(&["add", "work", "git"]);
    let cfg = h.path(".config/guise/config.toml");
    let mut text = fs::read_to_string(&cfg).unwrap();
    text.push_str("\n[profiles.work.git]\nname='Test User'\nemail='test@example.invalid'\n");
    fs::write(cfg, text).unwrap();
    assert!(h.ok(&["list"]).contains("other"));
    assert_eq!(
        h.ok(&["exec", "work", "--", "sh", "-c", "echo $GIT_AUTHOR_EMAIL"]),
        "test@example.invalid\n"
    );
}

#[test]
fn shared_environment_keys_keep_the_profile_adc_in_any_tool_order() {
    for order in ["'gemini','gcloud'", "'gcloud','gemini'"] {
        let h = configured(order, "");
        let adc = h.path(".config/gcloud-work/application_default_credentials.json");
        fs::write(&adc, "{}").unwrap();
        let script = r#"echo "$GOOGLE_APPLICATION_CREDENTIALS""#;
        assert_eq!(
            h.ok(&["exec", "work", "--", "sh", "-c", script]).trim(),
            adc.to_str().unwrap()
        );
        let out = success(
            h.cmd("bash")
                .args([
                    "-c",
                    r#"eval "$(guise activate bash)"; echo "$GOOGLE_APPLICATION_CREDENTIALS""#,
                ])
                .output()
                .unwrap(),
        );
        assert_eq!(out.trim(), adc.to_str().unwrap());
    }
}

#[test]
fn optional_shims_follow_profile_registration() {
    let h = Home::new();
    let shim = h.path(".local/share/guise/shims/git");
    assert!(!shim.exists());
    h.ok(&["create", "work", "--tools", "git,github"]);
    assert!(shim.is_symlink());
    assert!(h.path(".local/share/guise/shims/gh").is_symlink());
    h.ok(&["create", "personal"]);
    h.fails(&["exec", "personal", "--", "git", "status"]);
    h.ok(&["add", "personal", "git"]);
    h.ok(&["remove", "work", "git"]);
    assert!(shim.is_symlink());
    h.ok(&["delete", "personal"]);
    assert!(!shim.is_symlink());
}

#[test]
fn git_global_inheritance_is_explicit_and_reversible() {
    let h = configured("'git'", "");
    let private = h.path(".config/git-work/config");
    let global = "[include]\npath = ~/.identity\n[commit]\ngpgsign = true\n[gpg]\nformat = ssh\n";
    fs::write(h.path(".gitconfig"), global).unwrap();
    fs::write(
        h.path(".identity"),
        "[user]\nname = Fixture\nemail = fake@example.invalid\nsigningkey = synthetic-key\n",
    )
    .unwrap();
    let report = h.ok(&["doctor", "--json"]);
    assert!(report.contains("missing profile gitconfig"), "{report}");
    assert!(report.contains("missing author name or email"));
    assert!(report.contains("automatic signing off"));

    let read = |key: &str| {
        success(
            h.cmd(GUISE)
                .env("GIT_CONFIG_GLOBAL", h.path("other"))
                .args(["exec", "work", "--", "git", "config", "--get", key])
                .output()
                .unwrap(),
        )
    };
    fs::write(
        &private,
        "[user]\nname = Local\nemail = local@example.invalid\n",
    )
    .unwrap();
    assert_eq!(read("user.name").trim(), "Local");
    h.fails(&["set", "work", "git.inherit_global", "maybe"]);
    h.ok(&["set", "work", "git.inherit_global", "true"]);
    assert_eq!(read("user.name").trim(), "Fixture");
    assert_eq!(read("commit.gpgsign").trim(), "true");
    let report = h.ok(&["doctor", "--json"]);
    assert!(
        report.contains("author configured") && report.contains("SSH signing enabled"),
        "{report}"
    );
    assert!(!report.contains("synthetic-key") && !report.contains("fake@example.invalid"));
    h.ok(&["unset", "work", "git.inherit_global"]);
    assert_eq!(read("user.name").trim(), "Local");
    assert_eq!(fs::read_to_string(h.path(".gitconfig")).unwrap(), global);
    h.config("[profiles.work]\ntools=['git']\n[profiles.work.git]\ninherit_global='true'");
    h.fails(&["doctor"]);
}

#[test]
fn git_and_github_pair_identity_without_changing_global_files() {
    let h = configured(
        "'git','github'",
        r#"
[profiles.work.git]
name='Test User'
email='test@example.invalid'
signing_key='key::ssh-ed25519 synthetic'
ssh_identity='~/.ssh/test key.pub'
[profiles.work.github]
host='git.example.invalid'
account='test-user'"#,
    );
    fs::write(h.path(".gitconfig"), "[user]\nname=Other\n").unwrap();
    h.script(
        "gh",
        r#"test -z "$GH_TOKEN$GITHUB_TOKEN$GH_ENTERPRISE_TOKEN" || exit 1
    test "$GH_CONFIG_DIR" = "${HOME%/}/.config/gh-work" || exit 2
    echo "$*""#,
    );
    let login = success(
        h.cmd(GUISE)
            .args(["login", "work", "github"])
            .env("GITHUB_TOKEN", "foreign")
            .env("GH_TOKEN", "foreign")
            .output()
            .unwrap(),
    );
    assert_eq!(
        login,
        "auth login --hostname git.example.invalid --web --skip-ssh-key\n"
    );
    h.script("git",r#"test "$GIT_AUTHOR_EMAIL:$GIT_COMMITTER_EMAIL" = test@example.invalid:test@example.invalid || exit 3
    test "$GIT_CONFIG_GLOBAL" = "${HOME%/}/.config/git-work/config" || exit 4
    echo "$GIT_AUTHOR_NAME:$GIT_COMMITTER_NAME:$GIT_SSH_COMMAND"
    echo "$*""#);
    let out = h.ok(&["exec", "work", "--", "git", "status", "--short"]);
    assert!(out.contains("Test User:Test User:ssh -o IdentitiesOnly=yes"));
    assert!(out.contains("commit.gpgsign=true"));
    assert!(out.contains("credential.https://git.example.invalid.helper=!gh auth git-credential"));
    assert!(out.ends_with("status --short\n"));
    assert_eq!(
        fs::read_to_string(h.path(".gitconfig")).unwrap(),
        "[user]\nname=Other\n"
    );
    h.fails(&["login", "git"]);
}

#[test]
fn aws_sso_routes_cache_and_files_without_moving_shell_home() {
    let h = configured(
        "'aws'",
        "[profiles.work.aws]\nprofile='dev'\nregion='us-east-1'",
    );
    h.script("aws",r#"test -z "$AWS_ACCESS_KEY_ID$AWS_SESSION_TOKEN$AWS_WEB_IDENTITY_TOKEN_FILE$AWS_SECRET_ACCESS_KEY" || exit 1
    test "$HOME" = "${AWS_CONFIG_FILE%/config}/cli-home" || exit 2
    test "$AWS_SHARED_CREDENTIALS_FILE" = "${AWS_CONFIG_FILE%/config}/credentials" || exit 3
    echo "$AWS_PROFILE:$AWS_REGION:$AWS_EC2_METADATA_DISABLED:$*""#);
    let login = || {
        success(
            h.cmd(GUISE)
                .args(["login", "aws"])
                .env("AWS_ACCESS_KEY_ID", "foreign")
                .env("AWS_SESSION_TOKEN", "foreign")
                .env("AWS_PROFILE", "other")
                .output()
                .unwrap(),
        )
    };
    assert_eq!(login(), "dev:us-east-1:true:configure sso --profile dev\n");
    fs::write(h.path(".aws-work/config"), "[profile dev]\n").unwrap();
    assert_eq!(login(), "dev:us-east-1:true:sso login --profile dev\n");
    assert_eq!(
        h.ok(&["exec", "work", "--", "sh", "-c", r#"printf %s "$HOME""#]),
        h.path("").to_str().unwrap()
    );
    assert!(!h.path(".aws").exists());
}

#[test]
fn vercel_alias_and_kubectl_shims_inject_flags_and_reject_conflicts() {
    let h = configured(
        "'vercel','kubectl'",
        r#"
[profiles.work.vercel]
scope='team-a'
[profiles.work.kubectl]
context='demo'
namespace='dev'"#,
    );
    for bin in ["vc", "vercel"] {
        h.script(
            bin,
            r#"test -z "$VERCEL_TOKEN$VERCEL_PROJECT_ID$VERCEL_ORG_ID" || exit 1
        test "$1" = --global-config && test "$2" = "${HOME%/}/.config/vercel-work" || exit 2
        shift 2; echo "$*""#,
        );
        let out = success(
            h.cmd(
                h.path(&format!(".local/share/guise/shims/{bin}"))
                    .to_str()
                    .unwrap(),
            )
            .env("VERCEL_TOKEN", "foreign")
            .arg("list")
            .output()
            .unwrap(),
        );
        assert_eq!(out, "--scope team-a list\n");
        h.fails(&["exec", "work", "--", bin, "--global-config=other"]);
    }
    assert_eq!(h.ok(&["login", "vercel"]), "login\n");
    h.script(
        "kubectl",
        r#"test "$KUBECONFIG" = "${HOME%/}/.kube-work/config" || exit 1
    test "$1" = --cache-dir || exit 2; shift 2; echo "$*""#,
    );
    assert_eq!(
        h.ok(&["exec", "work", "--", "kubectl", "get", "pods"]),
        "--context demo --namespace dev get pods\n"
    );
    h.fails(&["exec", "work", "--", "kubectl", "--kubeconfig", "foreign"]);
    h.fails(&["login", "kubectl"]);
}

#[test]
fn agents_share_named_resources_not_logins() {
    let h = configured(
        "'pi','gemini','claude','codex'",
        "[profiles.work.pi]\nprovider='openai-codex'",
    );
    for (tool, resource, source, dest) in [
        ("pi", "themes", ".pi/agent/themes", ".pi-work/themes"),
        (
            "pi",
            "extensions",
            ".pi/agent/extensions",
            ".pi-work/extensions",
        ),
        (
            "gemini",
            "skills",
            ".gemini/skills",
            ".gemini-work/.gemini/skills",
        ),
        ("claude", "skills", ".claude/skills", ".claude-work/skills"),
        ("codex", "skills", ".codex/skills", ".codex-work/skills"),
    ] {
        fs::create_dir_all(h.path(source)).unwrap();
        h.ok(&["share", "work", tool, resource]);
        assert_eq!(h.path(dest).read_link().unwrap(), h.path(source));
        h.ok(&["unshare", "work", tool, resource]);
        assert!(!h.path(dest).is_symlink());
        assert!(h.path(source).is_dir());
        h.fails(&["share", "work", tool, "auth"]);
    }
    h.script(
        "pi",
        r#"test "$PI_CODING_AGENT_DIR" = "${HOME%/}/.pi-work" || exit 1
    test -z "$OPENAI_API_KEY$ANTHROPIC_API_KEY" || exit 2
    echo "$*""#,
    );
    assert_eq!(
        success(
            h.cmd(GUISE)
                .args(["login", "pi"])
                .env("OPENAI_API_KEY", "foreign")
                .output()
                .unwrap()
        ),
        "auth login openai-codex\n"
    );
    h.script(
        "gemini",
        r#"test "$GEMINI_CLI_HOME" = "${HOME%/}/.gemini-work" || exit 1
    test -z "$GEMINI_API_KEY$GOOGLE_API_KEY" || exit 2
    echo "$GEMINI_FORCE_FILE_STORAGE:$#""#,
    );
    assert_eq!(
        success(
            h.cmd(GUISE)
                .args(["login", "gemini"])
                .env("GEMINI_API_KEY", "foreign")
                .output()
                .unwrap()
        ),
        "true:0\n"
    );
    symlink(h.path(".pi/agent/auth.json"), h.path(".pi-work/auth.json")).unwrap();
    h.fails(&["login", "pi"]);
}

#[test]
fn status_requires_opt_in_for_remote_identity_checks() {
    let h = configured(
        "'github','aws','pi','kubectl','vercel'",
        r#"
[profiles.work.github]
account='test-user'
[profiles.work.aws]
account='111111111111'
[profiles.work.pi]
provider='openai-codex'"#,
    );
    fs::write(h.path(".kube-work/config"), "config").unwrap();
    for (bin, output) in [
        ("gh", "test-user"),
        ("aws", "222222222222"),
        ("pi", r#"{"status":"ready"}"#),
        ("kubectl", "test-cluster-user"),
        ("vercel", "test-team"),
    ] {
        h.script(bin, &format!("touch checked; echo '{output}'"));
    }
    let plain = h.ok(&["status"]);
    assert!(plain.contains("configured") && !plain.contains("signed in"));
    assert!(!h.path("checked").exists());
    let json: serde_json::Value =
        serde_json::from_str(&h.ok(&["status", "--verify", "--show-identity", "--json"])).unwrap();
    let tools = &json["details"]["tools"];
    assert_eq!(tools["github"]["account"], "test-user");
    assert_eq!(tools["aws"]["account_mismatch"], true);
    assert_eq!(tools["kubectl"]["account"], "test-cluster-user");
    assert_eq!(tools["vercel"]["account"], "test-team");
    assert_eq!(tools["pi"]["authenticated"], true);
}
