//! The machine a host is: which helm it runs, and whether this Mac's own programs run
//! there too.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum System {
    Mac,
    Linux,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Processor {
    Arm,
    Intel,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Platform {
    pub system: System,
    pub processor: Processor,
}

impl Platform {
    /// Of this helm.
    pub const OWN: Self = Self {
        system: if cfg!(target_os = "macos") {
            System::Mac
        } else {
            System::Linux
        },
        processor: if cfg!(target_arch = "aarch64") {
            Processor::Arm
        } else {
            Processor::Intel
        },
    };

    /// As `uname -sm` tells it.
    pub fn told(uname: &str) -> Option<Self> {
        let (system, processor) = uname.trim().split_once(' ')?;
        Some(Self {
            system: match system {
                "Darwin" => System::Mac,
                "Linux" => System::Linux,
                _ => return None,
            },
            processor: match processor {
                "arm64" | "aarch64" => Processor::Arm,
                "x86_64" | "amd64" => Processor::Intel,
                _ => return None,
            },
        })
    }

    /// The folder of its helm, among those of the other platforms.
    pub fn name(self) -> &'static str {
        match (self.system, self.processor) {
            (System::Mac, Processor::Arm) => "mac-arm64",
            (System::Mac, Processor::Intel) => "mac-x86_64",
            (System::Linux, Processor::Arm) => "linux-arm64",
            (System::Linux, Processor::Intel) => "linux-x86_64",
        }
    }
}
