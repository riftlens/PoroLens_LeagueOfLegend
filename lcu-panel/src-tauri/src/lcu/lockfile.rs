use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Lockfile {
    pub port: u16,
    pub password: String,
}

// Note: current LCU discovery uses process cmdline only (--app-port/--remoting-auth-token).
// This struct is still used for client init but not for lockfile file reading.
