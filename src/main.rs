mod agent;
mod agents;
mod api;
mod browser;
mod budget;
mod catalog;
mod child_env;
mod cli;
mod clipboard;
mod config;
mod diff;
mod doctor;
mod effects;
mod fsutil;
mod images;
mod logging;
mod lsp;
mod markdown;
mod mcp;
mod memory;
mod model_cache;
mod patch;
mod permissions;
mod plugins;
mod processes;
mod repl;
mod sandbox;
mod secrets;
mod semantic;
mod session;
mod skills;
mod symbols;
mod syntax;
mod theme;
mod tools;
mod trust;
mod tui;
mod update;

use anyhow::{bail, Context, Result};
use clap::Parser;
use crossterm::style::Stylize;

pub const DEFAULT_BASE_URL: &str = "https://api.openai.com/v1";

use agent::ApprovalMode;
use cli::{Cli, Command, PluginCmd, ProviderCmd, SessionCmd};
use config::{Config, Profile};
use repl::App;
use session::Session;

fn main() {
    let cli = Cli::parse();
    if let Err(e) = run(cli) {
        eprintln!("{} {e:#}", "✗".red().bold());
        std::process::exit(1);
    }
}

fn run(mut cli: Cli) -> Result<()> {
    match cli.command.take() {
        Some(Command::Session { cmd }) => session_cli(cmd)?,
        Some(Command::Provider { cmd }) => provider_cli(cmd)?,
        Some(Command::Plugin { cmd }) => plugin_cli(cmd)?,
        Some(Command::Exec { prompt }) => {
            if cli.resume.is_some() {
                bail!("resume is interactive-only; use `laudacode --resume <ID>` before starting a task");
            }
            if prompt.is_empty() {
                bail!("usage: laudacode exec \"<task>\"");
            }
            let app = build_app(&cli)?;
            // Propagate both runtime-build and task errors — swallowing them
            // here made every exec failure exit silently with status 0.
            repl::block_current(app.run_once(&prompt.join(" "), &load_images(&cli)?))??;
        }
        Some(Command::Resume { id_or_name }) => {
            if cli.resume.is_some() {
                bail!("use either `laudacode --resume <ID>` or `laudacode resume <ID>`, not both");
            }
            if cli.continue_last {
                bail!("use either --resume or --continue-last, not both");
            }
            cli.resume = Some(id_or_name);
            interactive(&cli)?;
        }
        None => {
            if !cli.prompt.is_empty() {
                if cli.resume.is_some() {
                    bail!("--resume only applies to interactive mode; remove the prompt or use /resume in the TUI");
                }
                let task = cli.prompt.join(" ");
                let app = build_app(&cli)?;
                repl::block_current(app.run_once(&task, &load_images(&cli)?))??;
                return Ok(());
            }
            interactive(&cli)?
        }
    }
    Ok(())
}

/// Everything `App::build` needs after CLI flags and profiles are merged.
struct Overrides {
    provider: Option<String>,
    base_url: Option<String>,
    api_key: Option<String>,
    model: Option<String>,
    mode: Option<ApprovalMode>,
}

/// Merge `[profiles.<name>]` defaults underneath the CLI flags.
/// Precedence: CLI flags > profile > env > config (env is handled later
/// inside `Config::resolve_active`).
fn apply_profile(config: &mut Config, cli: &Cli) -> Result<Overrides> {
    let profile: Option<Profile> = match cli.profile.as_deref() {
        Some(name) => Some(
            config
                .profiles
                .get(name)
                .cloned()
                .with_context(|| {
                    format!(
                        "profile '{name}' not found in {}",
                        Config::toml_path().display()
                    )
                })?,
        ),
        None => None,
    };
    let provider = cli
        .provider
        .clone()
        .or_else(|| profile.as_ref().and_then(|p| p.provider.clone()));
    let model = cli
        .model
        .clone()
        .or_else(|| profile.as_ref().and_then(|p| p.model.clone()));
    // Reasoning effort is not a CLI override; it becomes the config-level
    // default. A provider-specific setting and OPENAI_REASONING_EFFORT still
    // take precedence inside `resolve_active`.
    if let Some(effort) = profile
        .as_ref()
        .and_then(|p| p.model_reasoning_effort.clone())
    {
        config.model_reasoning_effort = Some(effort);
    }
    let mode =
        if cli.full_auto {
            Some(ApprovalMode::FullAuto)
        } else if let Some(s) = &cli.mode {
            Some(ApprovalMode::parse(s).with_context(|| {
                format!("invalid mode '{s}' — use suggest | auto-edit | full-auto")
            })?)
        } else {
            profile
                .as_ref()
                .and_then(|p| p.approval_policy.as_deref())
                .and_then(ApprovalMode::parse)
        };
    Ok(Overrides {
        provider,
        base_url: cli.base_url.clone(),
        api_key: cli.api_key.clone(),
        model,
        mode,
    })
}

/// Encode `-i/--image` attachments as data URIs for vision-capable models.
fn load_images(cli: &Cli) -> Result<Vec<String>> {
    let mut uris = Vec::new();
    for path in &cli.image {
        uris.push(repl::load_image_data_uri(
            &std::env::current_dir().unwrap_or_default(),
            path,
        )?);
    }
    Ok(uris)
}

fn build_app(cli: &Cli) -> Result<App> {
    let cwd = std::env::current_dir().context("getting current directory")?;
    let mut config = Config::load()?;
    // Transport settings must be installed before any client is built.
    api::set_default_network(&config.network);
    let ov = apply_profile(&mut config, cli)?;
    let mut app = App::build_with_config(
        cwd,
        config,
        ov.provider.as_deref(),
        ov.base_url.as_deref(),
        ov.api_key.as_deref(),
        ov.model.as_deref(),
        ov.mode,
    )?;
    app.ui.json_out = cli.json;
    app.ui.quiet = cli.quiet;
    // Interactive runs with -i pre-queue the attachments for the first prompt.
    if !cli.image.is_empty() && cli.prompt.is_empty() {
        app.pending_images = load_images(cli)?;
    }
    Ok(app)
}

fn interactive(cli: &Cli) -> Result<()> {
    // Interactive-first: never bail out on missing config. Build what we can,
    // then hand over to the full-screen TUI — no first-run wizard; users
    // connect via `/provider add` inside the TUI instead.
    let mut app = match build_app(cli) {
        Ok(app) => app,
        Err(e) => {
            // Config problems (no provider yet) should not kill the session;
            // fall back to a bare default and let /provider add fix it.
            eprintln!("{} {e:#}", "·".dark_grey());
            App::build_unconfigured(std::env::current_dir()?)?
        }
    };

    if let Some(id) = cli.resume.as_deref() {
        if id.trim().is_empty() {
            bail!("usage: laudacode --resume <SESSION_ID_OR_NAME>  (ids are shown when you exit, or pick one with /resume)");
        }
        let sess = Session::resolve(id).with_context(|| {
            format!(
                "no session '{id}' — pass its id or friendly name; recent ones are listed by /resume in the TUI"
            )
        })?;
        app.restore_session(sess);
    } else if cli.continue_last {
        if let Some(sess) = Session::latest() {
            app.restore_session(sess);
        } else {
            println!(
                "{}",
                "· no previous session found, starting fresh".dark_grey()
            );
        }
    }

    let exit = app.run_tui()?;

    // Terminal is restored at this point — show how to get back in.
    if exit.messages > 0 {
        println!("{}", "Catch you later!".green().bold());
        println!();
        println!("Resume this session with:");
        println!("{}", format!("  laudacode --resume {}", exit.id).cyan());
    }

    Ok(())
}

fn plugin_cli(cmd: PluginCmd) -> Result<()> {
    match cmd {
        PluginCmd::Install { spec, global: _ } => {
            let p = plugins::install(&spec)?;
            println!(
                "{} {}@{} — {} skill(s), {} command(s)",
                "✓ installed".green(),
                p.name,
                p.version,
                p.count_skills(),
                p.count_commands()
            );
            if !p.contributes_anything() {
                println!(
                    "{}",
                    "  this package ships no skills/ or commands/ — it will not add anything"
                        .yellow()
                );
            }
            println!("  list them with `laudacode plugin list`");
        }
        PluginCmd::List => {
            let list = plugins::installed();
            if list.is_empty() {
                println!(
                    "no plugins installed — `laudacode plugin install <name | @scope/name>`"
                );
                return Ok(());
            }
            for p in &list {
                println!(
                    "{:<28} {:<10} {} skill(s), {} command(s)",
                    p.name,
                    p.version,
                    p.count_skills(),
                    p.count_commands()
                );
            }
            println!(
                "\n{} {} — available in every project",
                "installed in".dark_grey(),
                plugins::root().display()
            );
        }
        PluginCmd::Remove { name } => {
            plugins::remove(&name)?;
            println!("{} {}", "✓ removed".green(), name);
        }
    }
    Ok(())
}

fn session_cli(cmd: SessionCmd) -> Result<()> {
    let lookup = |ref_: &str| -> Result<Session> {
        Session::resolve(ref_).with_context(|| {
            format!("no session '{ref_}' — pass its id, a unique id prefix, or its assigned name")
        })
    };
    match cmd {
        SessionCmd::Checkpoints { session } => {
            let s = lookup(&session)?;
            println!(
                "session {} ({})",
                s.id,
                s.name.as_deref().unwrap_or("unnamed")
            );
            println!("{}", s.checkpoint_list());
        }
        SessionCmd::Branch {
            session,
            checkpoint,
        } => {
            let s = lookup(&session)?;
            let branched = s.branch_from(&checkpoint)?;
            let new_id: &str = &branched.id;
            println!(
                "{} branched session {} from checkpoint {}",
                "·".green(),
                new_id.cyan(),
                checkpoint
            );
            println!("resume it with: laudacode resume {}", new_id.cyan());
        }
    }
    Ok(())
}

fn provider_cli(cmd: ProviderCmd) -> Result<()> {
    let mut cfg = Config::load()?;
    match cmd {
        ProviderCmd::Add {
            name,
            base_url,
            api_key,
            model,
        } => {
            match (base_url, api_key, model) {
                (Some(b), Some(k), Some(m)) => {
                    let n = match name {
                        Some(n) => config::sanitize_name(&n)?,
                        None => bail!("--name required when using flags"),
                    };
                    let p = config::Provider {
                        base_url: b,
                        api_key: k,
                        kind: "openai".into(),
                        model: m,
                        headers: Default::default(),
                        reasoning_effort: None,
                    };
                    // Prove the key/model before touching the config.
                    repl::verify_provider_creds(&p)?;
                    cfg.providers.insert(n.clone(), p);
                    cfg.active_provider = Some(n.clone());
                    cfg.save()?;
                    println!("· saved and activated provider '{}'", n.green());
                }
                _ => {
                    let n = repl::add_provider_flow(&mut cfg, name.as_deref())?;
                    cfg.active_provider = Some(n);
                    cfg.save()?;
                    println!("· activated");
                }
            }
        }
        ProviderCmd::List => repl::list_providers(&cfg),
        ProviderCmd::Use { name } => {
            if !cfg.providers.contains_key(&name) {
                bail!("provider '{name}' not found — list with: laudacode provider list");
            }
            cfg.active_provider = Some(name.clone());
            cfg.save()?;
            println!("· active provider is now '{}'", name.green());
        }
        ProviderCmd::Edit { name } => repl::edit_provider_flow(&mut cfg, &name)?,
        ProviderCmd::Remove { name } => {
            if cfg.providers.remove(&name).is_none() {
                bail!("provider '{name}' not found");
            }
            if cfg.active_provider.as_deref() == Some(name.as_str()) {
                cfg.active_provider = None;
            }
            cfg.save()?;
            println!("· removed '{name}'");
        }
    }
    Ok(())
}
