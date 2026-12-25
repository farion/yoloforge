#[cfg(all(test, windows))]
use std::os::windows::fs::symlink_file as test_symlink_file;
