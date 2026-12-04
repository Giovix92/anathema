#![cfg_attr(target_os = "uefi", no_std)]

extern crate alloc;

pub mod acpi;
pub mod boot_data;
pub mod dt;
pub mod macho;
pub mod iommu;
pub mod patches;
pub mod xhci_handoff;
