//! Staging writes from src/main/git/GitService.ts. Callers hold the repository's lock
//! (taken at the front door, see locks.rs).

use super::history::{sanitize_repo_path, R};
use super::runner::RunOpts;
use super::service::GitService;

impl GitService {
    pub async fn stage(&self, paths: &[String]) -> R<()> {
        if paths.is_empty() {
            return Ok(());
        }
        let clean = paths
            .iter()
            .map(|p| sanitize_repo_path(p))
            .collect::<R<Vec<_>>>()?;
        let mut args = vec!["add", "--"];
        args.extend(clean.iter().map(String::as_str));
        self.git(&args, RunOpts::default()).await?;
        Ok(())
    }

    pub async fn stage_all(&self) -> R<()> {
        self.git(&["add", "--all"], RunOpts::default()).await?;
        Ok(())
    }

    pub async fn unstage(&self, paths: &[String]) -> R<()> {
        if paths.is_empty() {
            return Ok(());
        }
        let clean = paths
            .iter()
            .map(|p| sanitize_repo_path(p))
            .collect::<R<Vec<_>>>()?;
        let mut args = if self.has_head().await {
            vec!["restore", "--staged", "--"]
        } else {
            vec!["rm", "--cached", "-r", "-q", "--"]
        };
        args.extend(clean.iter().map(String::as_str));
        self.git(&args, RunOpts::default()).await?;
        Ok(())
    }

    pub async fn unstage_all(&self) -> R<()> {
        let args: &[&str] = if self.has_head().await {
            &["restore", "--staged", "--", "."]
        } else {
            &["rm", "--cached", "-r", "-q", "--", "."]
        };
        self.git(args, RunOpts::default()).await?;
        Ok(())
    }
}
