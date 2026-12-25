#[cfg(all(test, unix))]
use std::os::unix::fs::symlink as test_symlink_file;
