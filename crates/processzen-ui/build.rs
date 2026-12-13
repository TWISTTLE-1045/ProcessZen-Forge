fn main() {
    #[cfg(windows)]
    {
        let mut res = winresource::WindowsResource::new();
        res.set_icon("../../assets/ProcessZen.ico");
        res.set_manifest_file("app.manifest");
        let _ = res.compile();
    }
}
