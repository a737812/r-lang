/// Capability-based permission set.
///
/// Every way a program can touch the outside world (files, environment, clock,
/// randomness, secret disclosure) is gated behind an explicit capability.
/// A module that did not declare *and* was not granted a capability cannot use
/// it — both statically (type checker) and dynamically (runtime).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CapSet {
    /// `None` = no capability. `Some(empty)` = any path. `Some(list)` = path prefixes.
    pub fs_read: Option<Vec<String>>,
    pub fs_write: Option<Vec<String>>,
    /// `None` = no capability. `Some(empty)` = any variable. `Some(list)` = allowed names.
    pub env: Option<Vec<String>>,
    pub time: bool,
    pub rand: bool,
    pub secret: bool,
}

impl CapSet {
    pub fn none() -> Self {
        CapSet::default()
    }

    pub fn allow(&mut self, cap: &str, arg: Option<&str>) -> Result<(), String> {
        match cap {
            "fs.read" => {
                let v = self.fs_read.get_or_insert_with(Vec::new);
                if let Some(a) = arg {
                    v.push(a.to_string());
                }
            }
            "fs.write" => {
                let v = self.fs_write.get_or_insert_with(Vec::new);
                if let Some(a) = arg {
                    v.push(a.to_string());
                }
            }
            "env" => {
                let v = self.env.get_or_insert_with(Vec::new);
                if let Some(a) = arg {
                    v.push(a.to_string());
                }
            }
            "time" => self.time = true,
            "rand" => self.rand = true,
            "secret.reveal" => self.secret = true,
            other => return Err(format!("unknown capability `{other}`")),
        }
        Ok(())
    }

    pub fn allows_cap(&self, cap: &str) -> bool {
        match cap {
            "fs.read" => self.fs_read.is_some(),
            "fs.write" => self.fs_write.is_some(),
            "env" => self.env.is_some(),
            "time" => self.time,
            "rand" => self.rand,
            "secret.reveal" => self.secret,
            _ => false,
        }
    }

    /// Intersect: result contains only what both sets allow.
    pub fn intersect(&self, other: &CapSet) -> CapSet {
        fn inter(a: &Option<Vec<String>>, b: &Option<Vec<String>>) -> Option<Vec<String>> {
            match (a, b) {
                (Some(x), Some(y)) => {
                    if x.is_empty() {
                        Some(y.clone())
                    } else if y.is_empty() {
                        Some(x.clone())
                    } else {
                        Some(x.iter().filter(|p| y.contains(p)).cloned().collect())
                    }
                }
                _ => None,
            }
        }
        CapSet {
            fs_read: inter(&self.fs_read, &other.fs_read),
            fs_write: inter(&self.fs_write, &other.fs_write),
            env: inter(&self.env, &other.env),
            time: self.time && other.time,
            rand: self.rand && other.rand,
            secret: self.secret && other.secret,
        }
    }

    /// Check whether a filesystem path is covered by the capability list.
    pub fn path_allowed(allowed: &Option<Vec<String>>, path: &str) -> bool {
        match allowed {
            None => false,
            Some(list) => list.is_empty() || list.iter().any(|p| path.starts_with(p.as_str())),
        }
    }

    pub fn env_allowed(&self, name: &str) -> bool {
        match &self.env {
            None => false,
            Some(list) => list.is_empty() || list.iter().any(|p| p == name),
        }
    }
}
