use super::{Home, success};
use std::process::Command;

#[test]
fn suggestions_follow_profile_edits_and_ignore_hidden_commands() {
    let h = Home::new();
    h.ok(&["create", "work", "--tools", "claude,git,kubectl"]);
    h.ok(&["bind", "work"]);
    let candidates = |words: &[&str]| h.ok(&[&["__complete", "--"][..], words].concat());
    assert!(!candidates(&[""]).contains("__"));
    assert_eq!(candidates(&["use", "w"]), "work\n");
    assert_eq!(candidates(&["status", "--v"]), "--verify\n");
    assert_eq!(candidates(&["add", "work", "cl"]), "");
    assert_eq!(candidates(&["login", "work", ""]), "claude\n");
    assert_eq!(candidates(&["login", "cl"]), "claude\n");
    assert_eq!(candidates(&["share", "work", ""]), "claude\n");
    assert_eq!(
        candidates(&["share", "work", "claude", "ins"]),
        "instructions\n"
    );
    assert_eq!(candidates(&["create", "new", "--tools", "claude,cl"]), "");
    assert_eq!(
        candidates(&["create", "new", "--tools=claude,co"]),
        "--tools=claude,codex\n"
    );
    assert_eq!(
        candidates(&["create", "new", "--tools", "bad\nvalue,co"]),
        ""
    );
    assert_eq!(candidates(&["exec", "work", ""]), "--\n");
    assert_eq!(candidates(&["exec", "work", "--", "other", "--"]), "");
    std::fs::create_dir_all(h.path(".claude/rules")).unwrap();
    h.ok(&["share", "work", "claude", "rules"]);
    assert_eq!(candidates(&["share", "work", "claude", "r"]), "");
    assert_eq!(candidates(&["unshare", "work", "claude", ""]), "rules\n");
    h.config("broken = true");
    assert_eq!(candidates(&["us"]), "use\n");
    assert_eq!(candidates(&["use", ""]), "");
}

#[test]
fn tab_completion_in_real_shells() {
    let h = Home::new();
    h.ok(&["create", "work-1l", "--tools", "claude,codex"]);
    for shell in ["bash", "zsh", "fish"] {
        let path = Command::new("sh")
            .args(["-c", &format!("command -v {shell}")])
            .output()
            .unwrap();
        if !path.status.success() {
            eprintln!("missing {shell}");
            continue;
        }
        let path = String::from_utf8(path.stdout).unwrap();
        for action in ["activate", "completions"] {
            let mut cmd = h.cmd(path.trim());
            let script = match shell {
                "fish" => {
                    cmd.arg("--no-config");
                    r#"guise ACTION fish | source
complete -C 'guise use wo'
complete -C 'guise share work-1l codex ins'
complete -C 'guise status --ver'
complete -C 'guise create test --tools claude,co'"#
                }
                "bash" => {
                    r#"eval "$(guise ACTION bash)"
complete -p guise >/dev/null || exit 1
check() { COMP_WORDS=(guise "$@"); COMP_CWORD=$#; _guise_complete; printf '%s\n' "${COMPREPLY[@]}"; }
check use wo
check share work-1l codex ins
check status --ver
check create test --tools claude,co"#
                }
                _ => {
                    cmd.arg("-f");
                    // Ignore insecure completion directories instead of prompting in CI.
                    r#"autoload -Uz compinit; compinit -i -D
eval "$(guise ACTION zsh)"
[[ $_comps[guise] == _guise_complete ]] || exit 1
compadd() { shift; print -rl -- "$@"; }
check() { words=(guise "$@"); CURRENT=$#words; PREFIX=$words[-1]; _guise_complete; }
check use wo
check share work-1l codex ins
check status --ver
check create test --tools claude,co"#
                }
            };
            let out = success(
                cmd.args(["-c", &script.replace("ACTION", action)])
                    .output()
                    .unwrap(),
            );
            assert_eq!(
                out, "work-1l\ninstructions\n--verify\nclaude,codex\n",
                "{shell} {action}"
            );
        }
    }
}
