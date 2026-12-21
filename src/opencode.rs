use crate::{
    adapters,
    config::{self, Config, Paths, Policy},
    output,
};
use anyhow::{Context, Result, ensure};
use serde_json::json;
use std::{env, fs};

pub fn resolve(paths: &Paths, config: &Config) -> Result<()> {
    // A shared server can inherit another terminal's override or disabled flag.
    let selection = config.automatic(paths)?;
    let mut settings = json!({});
    if let Some(name) = selection.profile {
        let profile = config.profile(&name)?;
        if profile.tools.iter().any(|tool| tool == "claude") {
            let ctx = adapters::get("claude")?.context(paths, &name, profile)?;
            settings["configDir"] = json!(ctx.dir.to_str().context("non-UTF8 Claude path")?);
        } else {
            ensure!(
                config.settings.unconfigured == Policy::Passthrough,
                "Claude is not enabled for {name}"
            );
        }
    }
    println!("{settings}");
    Ok(())
}

pub fn install(paths: &Paths, uninstall: bool) -> Result<()> {
    const MARKER: &str = "// Managed by guise opencode --install\n";
    let file = paths.config.join("opencode/plugins/guise.js");
    let _lock = paths.lock()?;
    ensure!(!file.is_symlink(), "refusing linked {}", file.display());
    let current = if file.try_exists()? {
        let text = fs::read_to_string(&file)?;
        ensure!(text.starts_with(MARKER), "unmanaged {}", file.display());
        Some(text)
    } else {
        None
    };
    if uninstall {
        if current.is_some() {
            fs::remove_file(&file)?;
        }
        output::success("OpenCode plugin removed");
    } else {
        let executable = env::current_exe()?;
        let path = executable.to_str().context("non-UTF8 Guise path")?;
        let plugin =
            include_str!("opencode.js").replace("GUISE_EXECUTABLE", &json!(path).to_string());
        let content = format!("{MARKER}{plugin}");
        if current.as_ref() != Some(&content) {
            config::save(&file, &content)?;
        }
        output::success("OpenCode plugin installed");
    }
    Ok(())
}
