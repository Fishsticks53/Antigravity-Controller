//! Thin wrapper around the `agy` CLI. Stage 1 only needs the read-only health check.

use std::{process::Stdio, time::Duration};

use serde::Serialize;
use tokio::{process::Command, sync::Mutex, time::timeout};

/// Windows `CREATE_NO_WINDOW`: stage 0 showed this alone suppresses console windows.
const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const CALL_TIMEOUT: Duration = Duration::from_secs(30);

/// Never run two agy processes at once (stage 0 rule); every agy call takes this lock.
static AGY_LOCK: Mutex<()> = Mutex::const_new(());

#[derive(Debug, Serialize)]
pub struct Health {
    pub agy_path: String,
    /// True only when the version and the model list were both read successfully.
    pub ok: bool,
    pub version: Option<String>,
    /// Inferred: "`agy models` succeeded with at least one model". It is not an identity
    /// check. `agy login --status` exists but is not used yet.
    pub signed_in: bool,
    pub models: Vec<Model>,
    pub problems: Vec<String>,
}

/// Run `agy <args>` to completion. Returns stdout on exit code 0, else a one-line problem.
async fn run(agy: &str, args: &[&str]) -> Result<String, String> {
    let label = format!("agy {}", args.join(" "));
    let mut cmd = Command::new(agy);
    cmd.args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    #[cfg(windows)]
    cmd.creation_flags(CREATE_NO_WINDOW);

    let out = match timeout(CALL_TIMEOUT, cmd.output()).await {
        Err(_) => {
            return Err(format!(
                "{label}: timed out after {}s",
                CALL_TIMEOUT.as_secs()
            ));
        }
        Ok(Err(e)) => return Err(format!("{label}: could not start `{agy}`: {e}")),
        Ok(Ok(out)) => out,
    };
    if out.status.success() {
        Ok(String::from_utf8_lossy(&out.stdout).into_owned())
    } else {
        let err = String::from_utf8_lossy(&out.stderr);
        let first = err
            .lines()
            .find(|l| !l.trim().is_empty())
            .unwrap_or("(no stderr)");
        Err(format!(
            "{label}: exit {:?}: {}",
            out.status.code(),
            first.chars().take(300).collect::<String>()
        ))
    }
}

/// Read-only: runs `agy --version` then `agy models`, in that order, one at a time.
pub async fn health(agy: &str) -> Health {
    let _guard = AGY_LOCK.lock().await;
    let mut h = Health {
        agy_path: agy.to_string(),
        ok: false,
        version: None,
        signed_in: false,
        models: Vec::new(),
        problems: Vec::new(),
    };
    match run(agy, &["--version"]).await {
        Ok(out) => h.version = Some(out.trim().to_string()),
        Err(p) => h.problems.push(p),
    }
    match run(agy, &["models"]).await {
        Ok(out) => {
            h.models = parse_models(&out);
            h.signed_in = !h.models.is_empty();
            if !h.signed_in {
                h.problems
                    .push("agy models succeeded but listed no models".into());
            }
        }
        Err(p) => h.problems.push(p),
    }
    h.ok = h.version.is_some() && h.signed_in;
    h
}

#[derive(Debug, Serialize, PartialEq, Eq)]
pub struct Model {
    pub id: String,
    pub name: String,
}

/// Parse the output of `agy models`: `<id>\t<display name>` per line, preceded by a
/// "Fetching available models..." progress line. Lines without a tab are ignored.
pub fn parse_models(stdout: &str) -> Vec<Model> {
    stdout
        .lines()
        .filter_map(|line| {
            let (id, name) = line.split_once('\t')?;
            let (id, name) = (id.trim(), name.trim());
            (!id.is_empty() && !name.is_empty()).then(|| Model {
                id: id.into(),
                name: name.into(),
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    // Verbatim shape from the stage 0 run (`agy models`, exit 0).
    const SAMPLE: &str = "Fetching available models...\r\n\
gemini-helium-high\tGemini Helium (High)\r\n\
gemini-4-hydrogen-low\tGemini Hydrogen (Low)\r\n";

    #[tokio::test]
    async fn missing_binary_is_reported_not_raised() {
        let h = health("agyctl-test-no-such-binary").await;
        assert!(!h.ok && !h.signed_in);
        assert!(h.version.is_none() && h.models.is_empty());
        assert_eq!(
            h.problems.len(),
            2,
            "one problem each for --version and models: {:?}",
            h.problems
        );
    }

    #[test]
    fn parses_stage0_sample() {
        let m = parse_models(SAMPLE);
        assert_eq!(m.len(), 2);
        assert_eq!(
            m[0],
            Model {
                id: "gemini-helium-high".into(),
                name: "Gemini Helium (High)".into()
            }
        );
        assert_eq!(m[1].id, "gemini-4-hydrogen-low");
    }

    #[test]
    fn empty_and_progress_only_output_gives_no_models() {
        assert!(parse_models("").is_empty());
        assert!(parse_models("Fetching available models...\n").is_empty());
    }

    #[test]
    fn ignores_lines_with_missing_id_or_name() {
        assert!(parse_models("\tNo id\nno-name\t\n").is_empty());
    }
}
