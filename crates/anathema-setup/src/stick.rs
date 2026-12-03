//! What identifies the target stick across the minutes the kernel files take to prepare.

/// Model, size, bus and partition layout (offset, length, type GUID). Drive letters are left
/// out: Windows may hand out new ones after a replug, and setup reads them fresh anyway.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StickId {
    pub model: String,
    pub bytes: u64,
    pub bus: u32,
    pub parts: Vec<(u64, u64, [u8; 16])>,
}

pub fn same_stick(before: &StickId, after: &StickId) -> Result<(), String> {
    if before == after {
        return Ok(());
    }
    Err("The selected disk changed while the kernel files were being prepared (unplugged or swapped?). Nothing was written; select the stick again.".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_stick() -> StickId {
        StickId {
            model: "SanDisk Ultra".into(),
            bytes: 32_000_000_000,
            bus: 7,
            parts: vec![(1_048_576, 209_715_200, [0x11; 16])],
        }
    }

    #[test]
    fn same_stick_accepts_identical_id() {
        let a = sample_stick();
        let b = sample_stick();
        assert!(same_stick(&a, &b).is_ok());
    }

    #[test]
    fn same_stick_rejects_changed_model() {
        let a = sample_stick();
        let mut b = sample_stick();
        b.model = "Kingston DataTraveler".into();
        assert!(same_stick(&a, &b).is_err());
    }

    #[test]
    fn same_stick_rejects_changed_size_or_bus() {
        let a = sample_stick();
        let mut b = sample_stick();
        b.bytes *= 2;
        assert!(same_stick(&a, &b).is_err());

        let mut c = sample_stick();
        c.bus = 3;
        assert!(same_stick(&a, &c).is_err());
    }

    #[test]
    fn same_stick_rejects_changed_partitions() {
        let a = sample_stick();
        let mut b = sample_stick();
        b.parts.push((210_763_776, 1_000_000_000, [0x22; 16]));
        assert!(same_stick(&a, &b).is_err());
    }
}
