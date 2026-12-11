use anyhow::{Context, Result, bail};
use std::path::{Path, PathBuf};
use tokio::process::Command;

/// RAII temporary detached git worktree checked out at a PR's head commit.
/// Automatically removed on drop so CLI coding agents can inspect the full repo
/// read-only without dirtying the maintainer's working copy.
pub struct TempWorktree {
    repo_root: PathBuf,
    worktree_path: PathBuf,
}

impl TempWorktree {
    pub fn path(&self) -> &Path {
        &self.worktree_path
    }

    pub async fn checkout_pr_readonly(
        local_repo_path: &str,
        pr_number: i64,
        head_sha: &str,
    ) -> Result<Self> {
        let repo_root = PathBuf::from(local_repo_path);
        if !repo_root.join(".git").exists() {
            bail!(
                "local_path `{}` is not a git repository (missing .git)",
                repo_root.display()
            );
        }

        // Check if head_sha is already present locally; otherwise fetch pull/<n>/head
        let cat_ok = Command::new("git")
            .arg("-C")
            .arg(&repo_root)
            .args(["cat-file", "-e", &format!("{head_sha}^{{commit}}")])
            .status()
            .await
            .map(|s| s.success())
            .unwrap_or(false);

        let target_ref = if cat_ok {
            head_sha.to_string()
        } else {
            let fetch_ref = format!("pull/{pr_number}/head");
            let fetch_out = Command::new("git")
                .arg("-C")
                .arg(&repo_root)
                .args(["fetch", "--quiet", "origin", &fetch_ref])
                .output()
                .await
                .context("failed to run git fetch for PR head")?;
            if !fetch_out.status.success() {
                bail!(
                    "could not fetch PR #{pr_number} head from origin: {}",
                    String::from_utf8_lossy(&fetch_out.stderr).trim()
                );
            }
            "FETCH_HEAD".to_string()
        };

        let short = &head_sha[..head_sha.len().min(8)];
        let wt_path = std::env::temp_dir().join(format!(
            "aprocolypse-wt-pr{}-{}-{}",
            pr_number,
            short,
            &uuid::Uuid::new_v4().to_string()[..8]
        ));

        let add_out = Command::new("git")
            .arg("-C")
            .arg(&repo_root)
            .args(["worktree", "add", "--detach", "--quiet"])
            .arg(&wt_path)
            .arg(&target_ref)
            .output()
            .await
            .context("failed to spawn git worktree add")?;

        if !add_out.status.success() {
            bail!(
                "git worktree add failed: {}",
                String::from_utf8_lossy(&add_out.stderr).trim()
            );
        }

        Ok(Self {
            repo_root,
            worktree_path: wt_path,
        })
    }
}

impl Drop for TempWorktree {
    fn drop(&mut self) {
        let _ = std::process::Command::new("git")
            .arg("-C")
            .arg(&self.repo_root)
            .args(["worktree", "remove", "--force"])
            .arg(&self.worktree_path)
            .output();
        let _ = std::fs::remove_dir_all(&self.worktree_path);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn creates_and_cleans_up_detached_worktree() {
        let tmp = std::env::temp_dir().join(format!("aprocolypse-wt-test-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&tmp).unwrap();

        let run = |args: &[&str]| {
            std::process::Command::new("git")
                .arg("-C")
                .arg(&tmp)
                .args(args)
                .output()
                .expect("git command")
        };

        assert!(run(&["init", "-b", "main"]).status.success());
        std::fs::write(tmp.join("lib.rs"), "pub fn answer() -> i32 { 42 }\n").unwrap();
        assert!(run(&["add", "."]).status.success());
        assert!(
            run(&[
                "-c",
                "user.name=Test",
                "-c",
                "user.email=test@example.com",
                "commit",
                "-m",
                "init",
            ])
            .status
            .success()
        );
        let sha = String::from_utf8_lossy(&run(&["rev-parse", "HEAD"]).stdout)
            .trim()
            .to_string();

        let wt_path = {
            let wt = TempWorktree::checkout_pr_readonly(tmp.to_str().unwrap(), 1, &sha)
                .await
                .expect("worktree checkout");
            assert!(wt.path().join("lib.rs").exists());
            wt.path().to_path_buf()
        };
        // Dropped -> cleaned up!
        assert!(!wt_path.exists());
        let _ = std::fs::remove_dir_all(&tmp);
    }
}
