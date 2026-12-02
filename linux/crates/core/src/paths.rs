//! XDG base-directory resolution, honouring the spec's environment variables.
//!
//! `dirs` is fine, but it hides the fallback logic and is awkward to test. These
//! helpers read the variables directly so a test can point them anywhere.

use std::path::PathBuf;

fn env_dir(var: &str, fallback: impl Fn() -> PathBuf) -> PathBuf {
    std::env::var_os(var)
        .map(PathBuf::from)
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(fallback)
}

/// `$HOME`, falling back to the filesystem root.
pub fn home_dir() -> PathBuf {
    env_dir("HOME", || PathBuf::from("/"))
}

/// `$XDG_CONFIG_HOME`, defaulting to `~/.config`.
pub fn config_dir() -> PathBuf {
    env_dir("XDG_CONFIG_HOME", || home_dir().join(".config"))
}

/// `$XDG_DATA_HOME`, defaulting to `~/.local/share`.
pub fn data_dir() -> PathBuf {
    env_dir("XDG_DATA_HOME", || home_dir().join(".local/share"))
}

/// `$XDG_CACHE_HOME`, defaulting to `~/.cache`.
pub fn cache_dir() -> PathBuf {
    env_dir("XDG_CACHE_HOME", || home_dir().join(".cache"))
}

/// `$XDG_CONFIG_HOME/dictaflow` — settings live here.
pub fn app_config_dir() -> PathBuf {
    config_dir().join("dictaflow")
}

/// `$XDG_DATA_HOME/dictaflow` — models, history and recordings live here.
pub fn app_data_dir() -> PathBuf {
    data_dir().join("dictaflow")
}

/// Where the speech models are stored.
pub fn models_root() -> PathBuf {
    app_data_dir().join("models")
}

/// Where the transcript history is stored (JSON array).
pub fn history_path() -> PathBuf {
    app_data_dir().join("history.json")
}

/// Where kept recordings are written (WAV next to the transcript).
pub fn recordings_dir() -> PathBuf {
    app_data_dir().join("recordings")
}

/// Where the rotated log file is written.
pub fn log_path() -> PathBuf {
    cache_dir().join("dictaflow").join("dictaflow.log")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn with_var<T>(var: &str, value: Option<&str>, f: impl FnOnce() -> T) -> T {
        let guard = EnvGuard::set(var, value);
        let result = f();
        drop(guard);
        result
    }

    struct EnvGuard {
        var: String,
        previous: Option<std::ffi::OsString>,
    }

    impl EnvGuard {
        fn set(var: &str, value: Option<&str>) -> Self {
            let previous = std::env::var_os(var);
            match value {
                Some(v) => std::env::set_var(var, v),
                None => std::env::remove_var(var),
            }
            Self {
                var: var.to_string(),
                previous,
            }
        }
    }

    impl Drop for EnvGuard {
        fn drop(&mut self) {
            match &self.previous {
                Some(v) => std::env::set_var(&self.var, v),
                None => std::env::remove_var(&self.var),
            }
        }
    }

    #[test]
    fn xdg_config_home_is_respected() {
        with_var("XDG_CONFIG_HOME", Some("/tmp/xdg-cfg"), || {
            assert_eq!(config_dir(), PathBuf::from("/tmp/xdg-cfg"));
            assert_eq!(app_config_dir(), PathBuf::from("/tmp/xdg-cfg/dictaflow"));
        });
    }

    #[test]
    fn xdg_data_home_is_respected() {
        with_var("XDG_DATA_HOME", Some("/tmp/xdg-data"), || {
            assert_eq!(
                models_root(),
                PathBuf::from("/tmp/xdg-data/dictaflow/models")
            );
            assert_eq!(
                history_path(),
                PathBuf::from("/tmp/xdg-data/dictaflow/history.json")
            );
        });
    }

    #[test]
    fn empty_variable_falls_back_to_default() {
        with_var("XDG_CONFIG_HOME", Some(""), || {
            let expected = home_dir().join(".config");
            assert_eq!(config_dir(), expected);
        });
    }

    #[test]
    fn missing_variable_falls_back_to_home() {
        with_var("XDG_DATA_HOME", None, || {
            let expected = home_dir().join(".local").join("share");
            assert_eq!(data_dir(), expected);
        });
    }
}
