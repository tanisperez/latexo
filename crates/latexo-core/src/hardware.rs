//! What the machine is made of: its memory modules and its drives.

/// The memory modules, as the firmware describes them.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MemoryModules {
    /// The size of each module, in bytes.
    pub sizes: Vec<u64>,
    /// How many modules fit, the empty places included, `None` when unknown.
    pub slots: Option<usize>,
    /// Their type: `DDR4`, `LPDDR5`.
    pub kind: Option<String>,
    /// The speed they run at, in megatransfers per second. With several, the slowest one.
    pub speed_mts: Option<u32>,
}

/// The drive a volume is on. What is not known is `None`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Drive {
    /// The model: `Samsung SSD 990 PRO 2TB`.
    pub model: Option<String>,
    /// How it is connected: `NVMe`, `SATA`, `USB`.
    pub connection: Option<String>,
    /// The speed of that connection: `PCIe 4.0 x4`, `6 Gb/s`.
    pub link: Option<String>,
}

impl Drive {
    /// `NVMe PCIe 4.0 x4`, `None` without a connection.
    pub fn connection_and_link(&self) -> Option<String> {
        let connection = self.connection.as_ref()?;
        Some(match &self.link {
            Some(link) => format!("{connection} {link}"),
            None => connection.clone(),
        })
    }

    /// `Samsung SSD 990 PRO 2TB, NVMe PCIe 4.0 x4`, `None` when nothing is known.
    pub fn describe(&self) -> Option<String> {
        let parts: Vec<String> = [self.model.clone(), self.connection_and_link()]
            .into_iter()
            .flatten()
            .collect();
        (!parts.is_empty()).then(|| parts.join(", "))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pretty_assertions::assert_eq;

    #[test]
    fn a_drive_says_only_what_is_known() {
        let mut drive = Drive::default();
        assert_eq!(drive.describe(), None);
        drive.link = Some("6 Gb/s".into());
        assert_eq!(drive.describe(), None);
        drive.connection = Some("SATA".into());
        assert_eq!(drive.describe().as_deref(), Some("SATA 6 Gb/s"));
        drive.model = Some("WDC WD40EFRX".into());
        assert_eq!(
            drive.describe().as_deref(),
            Some("WDC WD40EFRX, SATA 6 Gb/s")
        );
    }
}
