fn main() {
    #[cfg(windows)]
    {
        let mut res = winres::WindowsResource::new();
        res.set_icon("../../assets/icon.ico");
        res.set("ProductName", "HyperZip");
        res.set(
            "FileDescription",
            "HyperZip — High-Performance Multi-Format Compression & Decompression Suite",
        );
        res.set("LegalCopyright", "MIT OR Apache-2.0");
        res.set("OriginalFilename", "HyperZip.exe");
        res.compile().expect("failed to compile Windows resource icon");
    }
}
