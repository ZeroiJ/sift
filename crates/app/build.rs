fn main() {
    // Embed the app icon into the Windows executable. GPUI's window-icon API is
    // X11-only, so on Windows the icon lives in the binary's resource table.
    #[cfg(windows)]
    {
        let mut res = winres::WindowsResource::new();
        res.set_icon("../../assets/icons/sift.ico");
        if let Err(err) = res.compile() {
            println!("cargo:warning=failed to embed Windows icon resource: {err}");
        }
    }
}
