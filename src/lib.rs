#![forbid(unsafe_code)]
//! SigmaOS-laptop-platform-profiles — vendor platform-profile detection.
//!
//! Maps DMI vendor → expected platform-profile driver, probes
//! sysfs for the actual interface, and reports thermal/power
//! context that profiles affect.

/// Vendor profile mapping.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct VendorProfile {
    pub vendor: &'static str,       // DMI match substring (lowercase)
    pub driver: &'static str,       // expected platform driver/module
    pub sysfs_path: &'static str,   // profile sysfs attribute
    pub choices_attr: &'static str, // sibling attr listing choices
}

pub const PROFILES: &[VendorProfile] = &[
    VendorProfile {
        vendor: "asus",
        driver: "asus-nb-wmi",
        sysfs_path: "/sys/firmware/acpi/platform_profile",
        choices_attr: "/sys/firmware/acpi/platform_profile_choices",
    },
    VendorProfile {
        vendor: "lenovo",
        driver: "ideapad_laptop",
        sysfs_path: "/sys/devices/platform/VPC2004:*/conservation_mode",
        choices_attr: "",
    },
    VendorProfile {
        vendor: "dell",
        driver: "dell-wmi",
        sysfs_path: "/sys/devices/platform/dell-wmi/thermal_*/platform_profile",
        choices_attr: "",
    },
    VendorProfile {
        vendor: "framework",
        driver: "framework_laptop",
        sysfs_path: "/sys/class/power_supply/framework_ac/online",
        choices_attr: "",
    },
    VendorProfile {
        vendor: "hp",
        driver: "hp-wmi",
        sysfs_path: "/sys/devices/platform/hp-wmi/platform_profile",
        choices_attr: "",
    },
    VendorProfile {
        vendor: "msi",
        driver: "msi-ec",
        sysfs_path: "/sys/devices/platform/msi-ec/platform_profile",
        choices_attr: "",
    },
    VendorProfile {
        vendor: "system76",
        driver: "system76_acpi",
        sysfs_path: "/sys/bus/platform/drivers/system76_acpi",
        choices_attr: "",
    },
    VendorProfile {
        vendor: "samsung",
        driver: "samsung-laptop",
        sysfs_path: "/sys/devices/platform/samsung/laptop_mode",
        choices_attr: "",
    },
];

/// DMI identity.
#[derive(Debug, Clone, Default)]
pub struct Dmi {
    pub sys_vendor: String,
    pub product_name: String,
    pub board_vendor: String,
    pub board_name: String,
    pub chassis_type: String,
}

fn read_dmi(key: &str) -> String {
    std::fs::read_to_string(format!("/sys/class/dmi/id/{key}"))
        .map(|s| s.trim().to_string())
        .unwrap_or_default()
}

/// Read DMI info live.
pub fn dmi() -> Dmi {
    Dmi {
        sys_vendor: read_dmi("sys_vendor"),
        product_name: read_dmi("product_name"),
        board_vendor: read_dmi("board_vendor"),
        board_name: read_dmi("board_name"),
        chassis_type: read_dmi("chassis_type"),
    }
}

/// Match vendor to expected profile driver.
pub fn expected_profile(vendor: &str) -> Option<&'static VendorProfile> {
    let v = vendor.to_lowercase();
    PROFILES.iter().find(|p| v.contains(p.vendor))
}

/// Does a sysfs path exist (handles * globs simply by checking prefix dir)?
fn path_exists(p: &str) -> bool {
    if !p.contains('*') {
        return std::path::Path::new(p).exists();
    }
    // glob-lite: check parent dir entries
    let (dir, pat) = p.rsplit_once('/').unwrap_or(("/", p));
    let Some(suffix) = pat.strip_suffix("/*") else {
        // match "thermal_*" inside dir — handle one-level glob
        return glob_match_in(dir, pat);
    };
    let _ = suffix;
    glob_match_in(dir, pat)
}

fn glob_match_in(dir: &str, pat: &str) -> bool {
    // pat like "thermal_*" or "VPC2004:*" — match entry names in dir
    if let Ok(rd) = std::fs::read_dir(dir) {
        for e in rd.flatten() {
            let n = e.file_name().to_string_lossy().to_string();
            if glob_match(pat, &n) {
                return true;
            }
        }
    }
    false
}

fn glob_match(pattern_re: &str, s: &str) -> bool {
    // simple wildcard match: * → any seq, ? → any char
    fn m(p: &[u8], t: &[u8]) -> bool {
        if p.is_empty() {
            return t.is_empty();
        }
        match p[0] {
            b'*' => (0..=t.len()).any(|i| m(&p[1..], &t[i..])),
            b'?' => !t.is_empty() && m(&p[1..], &t[1..]),
            c => !t.is_empty() && t[0] == c && m(&p[1..], &t[1..]),
        }
    }
    m(pattern_re.as_bytes(), s.as_bytes())
}

/// Live profile interface status.
#[derive(Debug, Clone)]
pub struct ProfileStatus {
    pub vendor: String,
    pub driver: Option<&'static str>,
    pub interface_present: bool,
    pub current: Option<String>,
    pub choices: Vec<String>,
    pub notes: Vec<String>,
}

/// Probe live profile status for this machine.
pub fn probe() -> ProfileStatus {
    let d = dmi();
    let vendor = if !d.sys_vendor.is_empty() {
        d.sys_vendor.clone()
    } else {
        d.board_vendor.clone()
    };
    let mut st = ProfileStatus {
        vendor,
        driver: None,
        interface_present: false,
        current: None,
        choices: vec![],
        notes: vec![],
    };
    let Some(p) = expected_profile(&st.vendor) else {
        st.notes.push("no known vendor profile mapping".into());
        return st;
    };
    st.driver = Some(p.driver);

    // Generic platform_profile sysfs (ASUS, Dell, HP, MSI use it)
    let pp = "/sys/firmware/acpi/platform_profile";
    if let Ok(v) = std::fs::read_to_string(pp) {
        st.interface_present = true;
        st.current = Some(v.trim().to_string());
        if let Ok(c) = std::fs::read_to_string("/sys/firmware/acpi/platform_profile_choices") {
            st.choices = c.split_whitespace().map(String::from).collect();
        }
        st.notes.push(format!("platform_profile via {}", p.driver));
        return st;
    }

    // Vendor-specific sysfs path probe (e.g. ideapad conservation_mode)
    if path_exists(p.sysfs_path) {
        st.interface_present = true;
        st.notes
            .push(format!("vendor interface present at {}", p.sysfs_path));
    }

    // powerprofilesctl backend (works on many vendors)
    if which("powerprofilesctl") {
        st.interface_present = true;
        st.notes
            .push("powerprofilesctl available (platform_profile abstraction)".into());
    }

    if !st.interface_present {
        st.notes.push(format!(
            "expected driver '{}' not exposing profile sysfs",
            p.driver
        ));
    }
    st
}

/// Power supply summary relevant to profiles.
pub fn power_context() -> Vec<(String, String)> {
    let mut out = Vec::new();
    if let Ok(rd) = std::fs::read_dir("/sys/class/power_supply") {
        for e in rd.flatten() {
            let name = e.file_name().to_string_lossy().to_string();
            let read = |f: &str| {
                std::fs::read_to_string(e.path().join(f))
                    .map(|s| s.trim().to_string())
                    .unwrap_or_default()
            };
            out.push((
                name,
                format!(
                    "type={} status={} online={}",
                    read("type"),
                    read("status"),
                    read("online")
                ),
            ));
        }
    }
    out.sort();
    out
}

fn which(name: &str) -> bool {
    let paths = std::env::var("PATH").unwrap_or_else(|_| "/usr/bin:/bin".into());
    paths
        .split(':')
        .any(|d| std::path::Path::new(d).join(name).exists())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vendor_match() {
        assert_eq!(
            expected_profile("ASUSTeK COMPUTER INC.").unwrap().driver,
            "asus-nb-wmi"
        );
        assert_eq!(expected_profile("LENOVO").unwrap().driver, "ideapad_laptop");
        assert!(expected_profile("Acer").is_none());
    }

    #[test]
    fn glob_matcher() {
        assert!(glob_match("thermal_*", "thermal_zone1"));
        assert!(!glob_match("thermal_*", "battery"));
        assert!(glob_match("VPC2004:*", "VPC2004:05"));
    }

    #[test]
    fn dmi_readable() {
        let d = dmi();
        assert!(!d.sys_vendor.is_empty() || !d.board_vendor.is_empty());
    }
}
