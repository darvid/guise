use super::{Adapter, AuthStatus, ContextData, Kind, Plan, Resource};
use crate::{config::Paths, execution::probe};
use anyhow::{Result, ensure};
use std::{ffi::OsString, path::PathBuf, process::Command};

pub(super) struct Pi;
impl Adapter for Pi {
    fn id(&self) -> &'static str {
        "pi"
    }
    fn executables(&self) -> &'static [&'static str] {
        &["pi"]
    }
    fn directory(&self, p: &Paths, n: &str) -> PathBuf {
        p.home.join(format!(".pi-{n}"))
    }
    fn settings(&self) -> &'static [&'static str] {
        &["provider"]
    }
    fn protected(&self) -> &'static [&'static str] {
        &["auth.json", "sessions", "models.json"]
    }
    fn resources(&self) -> &'static [Resource] {
        const ITEMS: &[Resource] = &[
            Resource::new("instructions", ".pi/agent", "AGENTS.md", Kind::File),
            Resource::new("skills", ".pi/agent", "skills", Kind::Directory),
            Resource::new("extensions", ".pi/agent", "extensions", Kind::Directory),
            Resource::new("themes", ".pi/agent", "themes", Kind::Directory),
            Resource::new("settings", ".pi/agent", "settings.json", Kind::File),
        ];
        ITEMS
    }
    fn keys(&self) -> &'static [&'static str] {
        &[
            "PI_CODING_AGENT_DIR",
            "PI_CODING_AGENT_SESSION_DIR",
            "ANTHROPIC_API_KEY",
            "ANTHROPIC_AUTH_TOKEN",
            "OPENAI_API_KEY",
            "OPENAI_BASE_URL",
            "AZURE_OPENAI_API_KEY",
            "GEMINI_API_KEY",
            "GOOGLE_API_KEY",
            "GITHUB_TOKEN",
            "GH_TOKEN",
            "COPILOT_GITHUB_TOKEN",
            "OPENROUTER_API_KEY",
            "MISTRAL_API_KEY",
            "DEEPSEEK_API_KEY",
            "GROQ_API_KEY",
            "XAI_API_KEY",
            "ZAI_API_KEY",
            "CEREBRAS_API_KEY",
            "HF_TOKEN",
            "VERCEL_AI_GATEWAY_API_KEY",
            "AI_GATEWAY_API_KEY",
            "AWS_BEARER_TOKEN_BEDROCK",
        ]
    }
    fn configure(&self, _: &Paths, c: &mut ContextData) -> Result<()> {
        if let Some(provider) = c.option("provider") {
            ensure!(
                !provider.starts_with('-')
                    && provider
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b)),
                "invalid Pi provider"
            );
        }
        Ok(())
    }
    fn environment(&self, c: &ContextData, p: &mut Plan) -> Result<()> {
        p.path("PI_CODING_AGENT_DIR", &c.dir)?;
        p.path("PI_CODING_AGENT_SESSION_DIR", &c.dir.join("sessions"))
    }
    fn login_args(&self, c: &ContextData) -> Result<Vec<OsString>> {
        if let Some(provider) = c.option("provider") {
            Ok(["auth", "login", provider].map(OsString::from).into())
        } else {
            eprintln!("Use /login in Pi to select a provider.");
            Ok(vec![])
        }
    }
    fn diagnostic(&self, c: &ContextData) -> String {
        c.value("provider", "interactive provider selection").into()
    }
    fn verify(&self, c: &ContextData, cmd: &mut Command) -> Option<AuthStatus> {
        let provider = c.option("provider")?;
        let out = probe(
            cmd.args([
                "auth",
                "check",
                "--provider",
                provider,
                "--json",
                "--no-refresh",
            ])
            .env("PI_OFFLINE", "1"),
        )?;
        let result: serde_json::Value = serde_json::from_slice(&out.stdout).ok()?;
        match (
            out.status.code(),
            result["status"].as_str()?,
            result["reason"].as_str(),
        ) {
            (Some(0), "ready", _) => Some(AuthStatus::Verified(provider.into())),
            (Some(1), "not_ready", Some("credentials_not_configured")) => {
                Some(AuthStatus::SignedOut)
            }
            _ => None,
        }
    }
}

pub(super) struct Gemini;
impl Adapter for Gemini {
    fn id(&self) -> &'static str {
        "gemini"
    }
    fn executables(&self) -> &'static [&'static str] {
        &["gemini"]
    }
    fn directory(&self, p: &Paths, n: &str) -> PathBuf {
        p.home.join(format!(".gemini-{n}")).join(".gemini")
    }
    fn protected(&self) -> &'static [&'static str] {
        &[
            "oauth_creds.json",
            "google_accounts.json",
            ".env",
            "credentials",
        ]
    }
    fn configure(&self, _: &Paths, c: &mut ContextData) -> Result<()> {
        ensure!(
            !c.dir.parent().unwrap().is_symlink(),
            "refusing linked Gemini home"
        );
        Ok(())
    }
    fn resources(&self) -> &'static [Resource] {
        const ITEMS: &[Resource] = &[
            Resource::new("instructions", ".gemini", "GEMINI.md", Kind::File),
            Resource::new("settings", ".gemini", "settings.json", Kind::File),
            Resource::new("skills", ".gemini", "skills", Kind::Directory),
            Resource::new("extensions", ".gemini", "extensions", Kind::Directory),
        ];
        ITEMS
    }
    fn keys(&self) -> &'static [&'static str] {
        &[
            "GEMINI_CLI_HOME",
            "GEMINI_API_KEY",
            "GOOGLE_API_KEY",
            "GOOGLE_GENAI_USE_VERTEXAI",
            "GOOGLE_GENAI_USE_GCA",
            "GEMINI_FORCE_FILE_STORAGE",
            "GEMINI_CLI_USE_COMPUTE_ADC",
            "GEMINI_CLI_USE_CREDENTIALS_CACHE",
            "GOOGLE_APPLICATION_CREDENTIALS",
            "GOOGLE_CLOUD_PROJECT",
            "GOOGLE_CLOUD_LOCATION",
            "GEMINI_CLI_IDE_AUTH_TOKEN",
        ]
    }
    fn environment(&self, c: &ContextData, p: &mut Plan) -> Result<()> {
        // Gemini appends .gemini and otherwise can use a machine-wide keychain service.
        p.path("GEMINI_CLI_HOME", c.dir.parent().unwrap())?;
        p.put("GEMINI_FORCE_FILE_STORAGE", "true");
        Ok(())
    }
    fn diagnostic(&self, _: &ContextData) -> String {
        "interactive Google login".into()
    }
}
