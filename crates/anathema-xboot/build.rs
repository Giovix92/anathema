fn main() {
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("uefi") {
        // stays resident after its entry returns, so its ExitBootServices callback still exists
        println!("cargo:rustc-link-arg-bin=anathema-iommuoff=/subsystem:efi_boot_service_driver");
    }
}
