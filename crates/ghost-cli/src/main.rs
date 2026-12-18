use ghost_core::{default_workspace, execute, json_escape, plan, plan_json, trace};
use std::env;
use std::fs;
use std::path::PathBuf;
use std::process::{Command, ExitCode};

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("ghost: {error}");
            ExitCode::FAILURE
        }
    }
}

fn run() -> Result<(), String> {
    let mut args = env::args().skip(1);
    match args.next().as_deref() {
        Some("init") => init(args.next().map(PathBuf::from)),
        Some("plan") => {
            let goal = goal_arg(args)?;
            println!("{}", plan_json(&plan(&goal)?));
            Ok(())
        }
        Some("run") => {
            let goal = goal_arg(args)?;
            let plan = plan(&goal)?;
            let result = execute(&plan, &default_workspace())?;
            println!(
                "{{\"run_id\":\"{}\",\"status\":\"completed\",\"events\":[{{\"kind\":\"tool.completed\",\"tool\":\"workspace.write\",\"path\":\"{}\"}}]}}",
                json_escape(&result.run_id),
                json_escape(&result.path)
            );
            Ok(())
        }
        Some("tools") if args.next().as_deref() == Some("list") => {
            println!("workspace.read\nworkspace.write\nworkspace.list\ncalc");
            Ok(())
        }
        Some("providers") if args.next().as_deref() == Some("list") => {
            println!("mock");
            Ok(())
        }
        Some("trace") => {
            let run_id = args.next().ok_or("usage: ghost trace <run_id>")?;
            println!("{}", trace(&default_workspace(), &run_id)?);
            Ok(())
        }
        Some("serve") => {
            let gateway = env::var_os("GHOST_GATEWAY").unwrap_or_else(|| "ghost-gateway".into());
            let status = Command::new(gateway)
                .status()
                .map_err(|error| format!("could not start Go gateway: {error}"))?;
            if status.success() {
                Ok(())
            } else {
                Err(format!("Go gateway exited with {status}"))
            }
        }
        _ => Err(
            "usage: ghost init [directory] | plan <goal> [--provider mock] | run <goal> [--provider mock] | tools list | providers list | trace <run_id> | serve".to_string(),
        ),
    }
}

fn goal_arg(args: impl Iterator<Item = String>) -> Result<String, String> {
    let goal = args
        .filter(|arg| arg != "--provider" && arg != "mock")
        .collect::<Vec<_>>()
        .join(" ");
    if goal.is_empty() {
        return Err("a task goal is required".to_string());
    }
    Ok(goal)
}

fn init(directory: Option<PathBuf>) -> Result<(), String> {
    let root = directory.unwrap_or(env::current_dir().map_err(|error| error.to_string())?);
    fs::create_dir_all(root.join("workspace")).map_err(|error| error.to_string())?;
    let config = root.join("ghost.yaml");
    if config.exists() {
        return Err(format!("{} already exists", config.display()));
    }
    fs::write(
        &config,
        "workspace_root: workspace\nprovider: mock\napproval_mode: on-risk\nshell_enabled: false\n",
    )
    .map_err(|error| error.to_string())?;
    println!("Initialized GHOST workspace at {}", root.display());
    Ok(())
}
