//! Whole-file, folder and symlink removals. Each path is renamed to a
//! distinct journal slot, never copied and recursively deleted. The manifest
//! is durable before renaming starts and survives any incomplete rollback.
use super::*;
use std::collections::BTreeSet;

pub(super) fn payload(dir: &Path, index: usize) -> PathBuf {
    if index == 0 { dir.join("original") } else { dir.join(format!("original-{}", index + 1)) }
}

impl Original {
    fn verify(&self, path: &Path, kind: Kind) -> Result<()> {
        let info = fs::symlink_metadata(path)?;
        ensure!(self.folder.is_none_or(|folder| folder == info.is_dir()), "The target type changed.");
        if self.link {
            let link = path.read_link().context("The saved link was replaced.")?;
            ensure!(self.link_hash.as_deref() == Some(&link_hash(&link)), "The link changed.");
        } else {
            let document = if info.is_dir() {
                ensure!(kind == Kind::Skill, "The recovery file was replaced.");
                path.join("SKILL.md")
            } else {
                path.to_owned()
            };
            ensure!(matches_hash(&document, &self.before), "The document changed.");
        }
        Ok(())
    }
}

impl Entry {
    pub(super) fn validate_skill_group(&self) -> Result<()> {
        ensure!(
            self.kind == Kind::Skill
                && self.additional.iter().any(|o| o.harness != self.primary.harness)
                && self.property.is_none()
                && self.availability.is_none()
                && self.after.is_none()
                && !self.created
                && self.skill.is_none(),
            "Invalid cross-harness skill removal"
        );
        let mut paths = BTreeSet::new();
        for original in self.originals() {
            ensure!(
                !original.scope.protected()
                    && original.folder.is_some()
                    && original.link == original.link_hash.is_some()
                    && paths.insert(original.target.as_path()),
                "Duplicate or protected skill location"
            );
        }
        for path in &paths {
            ensure!(
                !path.ancestors().skip(1).any(|p| paths.contains(p)),
                "One skill folder contains another. Review their removals individually."
            );
        }
        Ok(())
    }

    pub(super) fn move_to_history(&self, dir: &Path) -> Result<()> {
        let result = self.transfer(dir, false);
        if result.is_err() && self.originals().enumerate().all(|(i, _)| missing(&payload(dir, i))) {
            cleanup(dir);
        }
        result
    }

    pub(super) fn restore_moves(&self, dir: &Path) -> Result<()> {
        self.transfer(dir, true)
    }

    fn transfer(&self, dir: &Path, restoring: bool) -> Result<()> {
        let mut moves = Vec::new();
        for (i, original) in self.originals().enumerate() {
            let path = &original.target;
            let backup = payload(dir, i);
            check_parent(path)?;
            if restoring && self.is_group() && missing(&backup) {
                // A crash between renames can leave some members in place.
                // Account for those only if their originals still match.
                original.verify(path, self.kind).context("A member of this group is missing or changed.")?;
                continue;
            }
            let (from, to) = if restoring { (backup, path.clone()) } else { (path.clone(), backup) };
            ensure!(missing(&to), "Another item now exists at {}. Nothing was overwritten.", to.display());
            original.verify(&from, self.kind).with_context(|| format!("Cannot move {}", from.display()))?;
            #[cfg(unix)]
            {
                use std::os::unix::fs::MetadataExt;
                let destination = to.parent().context("Missing destination directory")?;
                ensure!(
                    fs::symlink_metadata(&from)?.dev() == fs::metadata(destination)?.dev(),
                    "The recovery folder and this file are on different volumes. No changes were made."
                );
            }
            moves.push((original, from, to));
        }
        ensure!(!moves.is_empty(), "Nothing remains in recovery for this change.");
        // Detach links before moving their backing folders. On restore,
        // make the folders available before putting the links back.
        moves.sort_by_key(|(original, _, _)| original.link == restoring);
        let mut completed = 0;
        let result: Result<()> = (|| {
            for (original, from, to) in &moves {
                check_parent(from)?;
                check_parent(to)?;
                move_exclusive(from, to).with_context(|| format!("Cannot move {}", from.display()))?;
                completed += 1;
                original.verify(to, self.kind)?;
            }
            Ok(())
        })();
        if let Err(error) = result {
            let mut rollback_failed = false;
            for (_, from, to) in moves[..completed].iter().rev() {
                if check_parent(to)
                    .and_then(|_| check_parent(from))
                    .and_then(|_| move_exclusive(to, from))
                    .is_err()
                {
                    rollback_failed = true;
                }
            }
            if rollback_failed {
                return Err(error).context("Recovery was interrupted. The remaining originals are preserved. Refresh and inspect Change history.");
            }
            return Err(error).context("The move was cancelled. No changes were kept.");
        }
        Ok(())
    }
}
