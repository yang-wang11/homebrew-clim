use anyhow::{Context, Result, bail, ensure};
use std::{
    collections::BTreeMap,
    fs::File,
    io::Read,
    os::unix::process::CommandExt,
    path::Path,
    process::{Child, Command, Stdio},
    time::{Duration, Instant},
};
use tempfile::NamedTempFile;
const OUTPUT_LIMIT: u64 = 2 * 1024 * 1024;
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FailureCategory {
    WheelsUnavailable,
    PythonRequirement,
    Resolution,
    Network,
    Authentication,
    Unknown,
}
impl FailureCategory {
    fn classify(stderr: &[u8]) -> Self {
        // Treat child output as untrusted data. Only the category leaves this function.
        let text = String::from_utf8_lossy(stderr).to_ascii_lowercase();
        if text.contains("401 unauthorized") || text.contains("403 forbidden") {
            Self::Authentication
        } else if text.contains("no usable wheels")
            || text.contains("no compatible wheel")
            || (text.contains("wheels are required") && text.contains("--no-build"))
        {
            Self::WheelsUnavailable
        } else if text.contains("requires python")
            || text.contains("requires a different python")
            || text.contains("python requirement")
        {
            Self::PythonRequirement
        } else if text.contains("failed to download")
            || text.contains("failed to fetch")
            || text.contains("request failed")
        {
            Self::Network
        } else if text.contains("no solution found when resolving dependencies") {
            Self::Resolution
        } else {
            Self::Unknown
        }
    }
    pub fn hint(self) -> &'static str {
        match self {
            Self::WheelsUnavailable => {
                "compatible wheels unavailable; keep source builds disabled and select an existing compatible runtime using register --runtime or the tool's runtime field in tools.yaml"
            }
            Self::PythonRequirement => {
                "Python requirement incompatible; select an existing compatible runtime using register --runtime or the tool's runtime field in tools.yaml"
            }
            Self::Resolution => {
                "dependency resolution failed; check package/version compatibility with the selected runtime"
            }
            Self::Network => {
                "package download failed; check connectivity and the public registry without changing verification settings"
            }
            Self::Authentication => {
                "registry access rejected; check the configured public source without exposing credentials"
            }
            Self::Unknown => "failure cause unclassified",
        }
    }
}
#[derive(Debug)]
pub struct ProgramFailure {
    pub category: FailureCategory,
    pub status: std::process::ExitStatus,
}
impl std::fmt::Display for ProgramFailure {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            formatter,
            "configured program failed with {}; {}; output omitted to protect credentials",
            self.status,
            self.category.hint()
        )
    }
}
impl std::error::Error for ProgramFailure {}
pub fn execute(
    program: &Path,
    args: &[String],
    cwd: &Path,
    environment: &BTreeMap<String, String>,
    timeout: Duration,
) -> Result<String> {
    let stdout = NamedTempFile::new()?;
    let stderr = NamedTempFile::new()?;
    let mut command = Command::new(program);
    command
        .args(args)
        .current_dir(cwd)
        .env_clear()
        .env("PATH", "/usr/bin:/bin")
        .envs(environment)
        .stdin(Stdio::null())
        .stdout(stdout.reopen()?)
        .stderr(stderr.reopen()?)
        .process_group(0);
    let mut child = ChildGuard(command.spawn().context("cannot start configured program")?);
    let deadline = Instant::now() + timeout;
    let mut exited = None;
    loop {
        if stdout.as_file().metadata()?.len() > OUTPUT_LIMIT
            || stderr.as_file().metadata()?.len() > OUTPUT_LIMIT
        {
            bail!("configured program exceeded output limit");
        }
        if exited.is_none() {
            exited = child.0.try_wait()?;
        }
        if let Some(status) = exited {
            if !status.success() {
                let mut bytes = Vec::new();
                File::open(stderr.path())?
                    .take(OUTPUT_LIMIT + 1)
                    .read_to_end(&mut bytes)?;
                ensure!(
                    bytes.len() as u64 <= OUTPUT_LIMIT,
                    "configured program exceeded output limit"
                );
                return Err(ProgramFailure {
                    category: FailureCategory::classify(&bytes),
                    status,
                }
                .into());
            }
            // A successful launcher can exit while its background installers still run.
            if !group_alive(child.0.id())? {
                let mut bytes = Vec::new();
                File::open(stdout.path())?
                    .take(OUTPUT_LIMIT + 1)
                    .read_to_end(&mut bytes)?;
                ensure!(
                    bytes.len() as u64 <= OUTPUT_LIMIT,
                    "configured program exceeded output limit"
                );
                return String::from_utf8(bytes)
                    .context("configured program returned non-UTF8 output");
            }
        }
        if Instant::now() >= deadline {
            bail!("configured program timed out");
        }
        std::thread::sleep(Duration::from_millis(10));
    }
}
struct ChildGuard(Child);
impl Drop for ChildGuard {
    fn drop(&mut self) {
        terminate(&mut self.0);
    }
}
fn group_alive(id: u32) -> Result<bool> {
    let status = Command::new("/bin/kill")
        .args(["-0", &format!("-{id}")])
        .env_clear()
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .context("cannot check configured process group")?;
    Ok(status.success())
}
fn terminate(child: &mut Child) {
    // The child starts its own Unix process group; terminate descendants as well.
    let _ = Command::new("/bin/kill")
        .args(["-KILL", &format!("-{}", child.id())])
        .env_clear()
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
    let _ = child.kill();
    let _ = child.wait();
}
