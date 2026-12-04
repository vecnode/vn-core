//! The platform an asset is chosen for, as data.
//!
//! Release selection compares an asset's file name against the platform it is being
//! offered to. That comparison is a pure function of two strings and a target — which is
//! exactly the kind of thing that must not be a `#[cfg]` in four applications, because a
//! `#[cfg]` can only be tested on the platform it names.

/// The operating system, as a value.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Os {
    /// Windows.
    Windows,
    /// Linux.
    Linux,
    /// macOS.
    MacOs,
}

impl Os {
    /// Every operating system the suite ships for.
    pub const ALL: [Self; 3] = [Self::Windows, Self::Linux, Self::MacOs];

    /// The operating system this binary was built for.
    #[must_use]
    pub const fn current() -> Self {
        #[cfg(target_os = "windows")]
        {
            Self::Windows
        }
        #[cfg(target_os = "linux")]
        {
            Self::Linux
        }
        #[cfg(target_os = "macos")]
        {
            Self::MacOs
        }
        #[cfg(not(any(target_os = "windows", target_os = "linux", target_os = "macos")))]
        {
            Self::Linux
        }
    }

    /// The lower-case word a release asset is expected to carry.
    #[must_use]
    pub const fn token(self) -> &'static str {
        match self {
            Self::Windows => "windows",
            Self::Linux => "linux",
            Self::MacOs => "macos",
        }
    }

    /// The shorter word a release asset often carries instead.
    #[must_use]
    pub const fn short(self) -> &'static str {
        match self {
            Self::MacOs => "darwin",
            other => other.token(),
        }
    }

    /// Whether an asset name belongs to this operating system.
    ///
    /// `win` is matched as a substring because `windows`, `win32` and `win64` all occur;
    /// `darwin` and `macos` are both accepted for macOS, and `linux` never matches
    /// `win`.
    #[must_use]
    pub fn matches(self, asset: &str) -> bool {
        let name = asset.to_ascii_lowercase();
        match self {
            Self::Windows => {
                name.contains("windows")
                    || name.contains("win32")
                    || name.contains("win64")
                    || name.contains("win-")
            }
            Self::Linux => name.contains("linux"),
            Self::MacOs => name.contains("macos") || name.contains("darwin") || name.contains("osx"),
        }
    }

    /// The file extension an archive for this system usually carries.
    #[must_use]
    pub const fn archive_extension(self) -> &'static str {
        match self {
            Self::Windows => "zip",
            Self::Linux | Self::MacOs => "tar.gz",
        }
    }
}

/// The processor family, as a value.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Arch {
    /// 64-bit x86.
    X64,
    /// 64-bit ARM.
    Arm64,
    /// 32-bit x86, still common on Windows.
    X86,
}

impl Arch {
    /// The architecture this binary was built for.
    #[must_use]
    pub const fn current() -> Self {
        #[cfg(target_arch = "x86_64")]
        {
            Self::X64
        }
        #[cfg(target_arch = "aarch64")]
        {
            Self::Arm64
        }
        #[cfg(target_arch = "x86")]
        {
            Self::X86
        }
        #[cfg(not(any(target_arch = "x86_64", target_arch = "aarch64", target_arch = "x86")))]
        {
            Self::X64
        }
    }

    /// The word an asset carries for this architecture.
    #[must_use]
    pub const fn token(self) -> &'static str {
        match self {
            Self::X64 => "x86_64",
            Self::Arm64 => "aarch64",
            Self::X86 => "i686",
        }
    }

    /// Whether an asset name belongs to this architecture.
    #[must_use]
    pub fn matches(self, asset: &str) -> bool {
        let name = asset.to_ascii_lowercase();
        match self {
            Self::X64 => name.contains("x86_64") || name.contains("amd64") || name.contains("x64"),
            Self::Arm64 => name.contains("aarch64") || name.contains("arm64") || name.contains("arm_64"),
            Self::X86 => name.contains("i686") || name.contains("i386") || name.contains("x86-"),
        }
    }
}

/// An operating system and an architecture.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Target {
    /// The operating system.
    pub os: Os,
    /// The architecture.
    pub arch: Arch,
}

impl Target {
    /// The target this binary was built for.
    #[must_use]
    pub const fn current() -> Self {
        Self {
            os: Os::current(),
            arch: Arch::current(),
        }
    }

    /// The `os-arch` slug a release archive is named with.
    #[must_use]
    pub fn slug(&self) -> String {
        format!("{}-{}", self.os.token(), self.arch.token())
    }

    /// The words a release asset must carry to belong to this target.
    #[must_use]
    pub fn matches(&self, asset: &str) -> bool {
        self.os.matches(asset) && self.arch.matches(asset)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows_does_not_match_a_macos_asset() {
        assert!(Os::Windows.matches("app-1.0-windows-x86_64.zip"));
        assert!(!Os::Windows.matches("app-1.0-macos-aarch64.zip"));
        assert!(Os::MacOs.matches("app-1.0-darwin-arm64.tar.gz"));
    }

    #[test]
    fn the_architecture_is_part_of_the_match() {
        let target = Target {
            os: Os::Linux,
            arch: Arch::X64,
        };
        assert!(target.matches("tool-1.2-linux-x86_64.tar.gz"));
        assert!(!target.matches("tool-1.2-linux-aarch64.tar.gz"));
    }

    #[test]
    fn the_slug_is_stable() {
        let target = Target {
            os: Os::MacOs,
            arch: Arch::Arm64,
        };
        assert_eq!(target.slug(), "macos-aarch64");
    }
}
