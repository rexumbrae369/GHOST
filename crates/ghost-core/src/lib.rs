use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

static RUN_SEQUENCE: AtomicU64 = AtomicU64::new(0);

#[derive(Debug, PartialEq, Eq)]
pub struct Plan {
    pub goal: String,
    pub path: String,
    pub content: String,
}

#[derive(Debug, PartialEq, Eq)]
pub struct RunResult {
    pub run_id: String,
    pub path: String,
}

pub fn plan(goal: &str) -> Result<Plan, String> {
    let (path, content) = goal
        .strip_prefix("create a file ")
        .or_else(|| {
            goal.get(..14)
                .filter(|prefix| prefix.eq_ignore_ascii_case("create a file "))
                .and_then(|_| goal.get(14..))
        })
        .and_then(|rest| rest.split_once(" with "))
        .ok_or_else(|| "unsupported goal; try: create a file hello.txt with hello".to_string())?;

    validate_workspace_path(path)?;
    if content.trim().is_empty() {
        return Err("file content must not be empty".to_string());
    }

    Ok(Plan {
        goal: goal.to_string(),
        path: path.to_string(),
        content: content.to_string(),
    })
}

pub fn validate_workspace_path(path: &str) -> Result<(), String> {
    let mut components = Path::new(path).components();
    match (components.next(), components.next()) {
        (Some(Component::Normal(_)), None)
            if !path.is_empty() && !path.contains('/') && !path.contains('\\') =>
        {
            Ok(())
        }
        _ => Err("workspace.write accepts a single relative file name".to_string()),
    }
}

pub fn execute(plan: &Plan, workspace: &Path) -> Result<RunResult, String> {
    validate_workspace_path(&plan.path)?;
    fs::create_dir_all(workspace).map_err(|error| error.to_string())?;
    let root = workspace
        .canonicalize()
        .map_err(|error| error.to_string())?;
    let target = root.join(&plan.path);

    let run_id = format!(
        "run-{}-{}-{}",
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_err(|error| error.to_string())?
            .as_nanos(),
        std::process::id(),
        RUN_SEQUENCE.fetch_add(1, Ordering::Relaxed)
    );
    if fs::symlink_metadata(&target).is_ok_and(|metadata| metadata.file_type().is_symlink()) {
        return Err("workspace.write refuses to replace a symlink".to_string());
    }

    let temp_path = root.join(format!(".ghost-tmp-{run_id}"));
    let mut temp = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&temp_path)
        .map_err(|error| error.to_string())?;
    if let Err(error) = temp.write_all(plan.content.as_bytes()) {
        let _ = fs::remove_file(&temp_path);
        return Err(error.to_string());
    }
    drop(temp);
    if let Err(error) = fs::rename(&temp_path, &target) {
        let _ = fs::remove_file(&temp_path);
        return Err(error.to_string());
    }

    append_trace(&root, &run_id, &plan.path)?;
    Ok(RunResult {
        run_id,
        path: plan.path.clone(),
    })
}

fn append_trace(root: &Path, run_id: &str, path: &str) -> Result<(), String> {
    let mut file = OpenOptions::new()
        .create(true)
        .append(true)
        .open(root.join("runs.jsonl"))
        .map_err(|error| error.to_string())?;
    writeln!(
        file,
        "{{\"run_id\":\"{}\",\"kind\":\"tool.completed\",\"tool\":\"workspace.write\",\"path\":\"{}\"}}",
        json_escape(run_id),
        json_escape(path)
    )
    .map_err(|error| error.to_string())
}

pub fn trace(workspace: &Path, run_id: &str) -> Result<String, String> {
    let contents =
        fs::read_to_string(workspace.join("runs.jsonl")).map_err(|error| error.to_string())?;
    let matching: Vec<_> = contents
        .lines()
        .filter(|line| line.contains(&format!("\"run_id\":\"{}\"", json_escape(run_id))))
        .collect();
    if matching.is_empty() {
        return Err(format!("run not found: {run_id}"));
    }
    Ok(matching.join("\n"))
}

pub fn plan_json(plan: &Plan) -> String {
    format!(
        "{{\"goal\":\"{}\",\"steps\":[{{\"tool\":\"workspace.write\",\"args\":{{\"path\":\"{}\",\"content\":\"{}\"}}}}]}}",
        json_escape(&plan.goal),
        json_escape(&plan.path),
        json_escape(&plan.content)
    )
}

pub fn json_escape(value: &str) -> String {
    let mut escaped = String::with_capacity(value.len());
    for character in value.chars() {
        match character {
            '"' => escaped.push_str("\\\""),
            '\\' => escaped.push_str("\\\\"),
            '\n' => escaped.push_str("\\n"),
            '\r' => escaped.push_str("\\r"),
            '\t' => escaped.push_str("\\t"),
            character if character.is_control() => {
                escaped.push_str(&format!("\\u{:04x}", character as u32));
            }
            character => escaped.push(character),
        }
    }
    escaped
}

pub fn default_workspace() -> PathBuf {
    if let Some(workspace) = std::env::var_os("GHOST_WORKSPACE") {
        return PathBuf::from(workspace);
    }
    let current = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
    if current.join("workspace").is_dir() {
        current.join("workspace")
    } else {
        current
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plans_file_creation_goal() {
        let plan = plan("create a file hello.txt with hello").unwrap();
        assert_eq!(plan.path, "hello.txt");
        assert_eq!(plan.content, "hello");
        assert!(plan_json(&plan).contains("\"tool\":\"workspace.write\""));
    }

    #[test]
    fn rejects_paths_outside_the_workspace() {
        for path in ["../secret", "/tmp/file", "nested/file", "nested\\file", "."] {
            assert!(validate_workspace_path(path).is_err(), "accepted {path}");
        }
    }

    #[test]
    fn writes_file_and_records_trace() {
        let workspace = std::env::temp_dir().join(format!(
            "ghost-core-test-{}",
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let plan = plan("create a file hello.txt with hello").unwrap();
        let result = execute(&plan, &workspace).unwrap();
        assert_eq!(
            fs::read_to_string(workspace.join("hello.txt")).unwrap(),
            "hello"
        );
        assert!(trace(&workspace, &result.run_id)
            .unwrap()
            .contains("tool.completed"));
        fs::remove_dir_all(workspace).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn refuses_to_overwrite_a_symlink() {
        use std::os::unix::fs::symlink;

        let workspace = std::env::temp_dir().join(format!(
            "ghost-symlink-test-{}",
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir_all(&workspace).unwrap();
        let outside = workspace.with_extension("outside");
        fs::write(&outside, "unchanged").unwrap();
        symlink(&outside, workspace.join("hello.txt")).unwrap();
        let plan = plan("create a file hello.txt with hello").unwrap();
        assert!(execute(&plan, &workspace).is_err());
        assert_eq!(fs::read_to_string(&outside).unwrap(), "unchanged");
        fs::remove_dir_all(&workspace).unwrap();
        fs::remove_file(outside).unwrap();
    }
}
