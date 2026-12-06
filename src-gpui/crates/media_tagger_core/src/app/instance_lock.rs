use std::{
    fs::{File, OpenOptions},
    path::Path,
};

use anyhow::Context;
use fs2::FileExt;

const INSTANCE_LOCK_FILE_NAME: &str = "instance.lock";

pub struct InstanceLock {
    file: File,
}

impl InstanceLock {
    pub fn acquire(app_data_dir: &Path) -> anyhow::Result<Self> {
        let file = OpenOptions::new()
            .create(true)
            .truncate(false)
            .read(true)
            .write(true)
            .open(app_data_dir.join(INSTANCE_LOCK_FILE_NAME))
            .context("cannot open the data profile lock")?;

        match file.try_lock_exclusive() {
            Ok(()) => Ok(Self { file }),
            Err(error) if error.kind() == fs2::lock_contended_error().kind() => {
                anyhow::bail!("another Tagrove instance is already using this data profile")
            }
            Err(error) => Err(error).context("cannot lock the data profile"),
        }
    }
}

impl Drop for InstanceLock {
    fn drop(&mut self) {
        let _ = fs2::FileExt::unlock(&self.file);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ANOTHER_INSTANCE: &str = "another Tagrove instance is already using this data profile";

    #[test]
    fn a_second_instance_on_the_same_profile_is_refused_until_the_first_is_dropped() {
        let dir = tempfile::tempdir().expect("temp dir");

        let first = InstanceLock::acquire(dir.path()).expect("the first instance locks");
        let error = match InstanceLock::acquire(dir.path()) {
            Ok(_) => panic!("a second instance must be refused"),
            Err(error) => error,
        };
        assert_eq!(error.to_string(), ANOTHER_INSTANCE);

        drop(first);
        InstanceLock::acquire(dir.path()).expect("the profile is free after the drop");
    }

    #[test]
    fn instances_on_different_profiles_do_not_block_each_other() {
        let one = tempfile::tempdir().expect("temp dir");
        let two = tempfile::tempdir().expect("temp dir");

        let _first = InstanceLock::acquire(one.path()).expect("first profile");
        let _second = InstanceLock::acquire(two.path()).expect("second profile");
    }

    #[test]
    fn a_missing_profile_directory_is_reported_as_a_lock_file_failure() {
        let dir = tempfile::tempdir().expect("temp dir");

        let error = match InstanceLock::acquire(&dir.path().join("missing")) {
            Ok(_) => panic!("no directory, no lock"),
            Err(error) => error,
        };
        assert_eq!(error.to_string(), "cannot open the data profile lock");
    }
}
