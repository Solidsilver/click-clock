fn main() {
    glib_build_tools::compile_resources(&["data"], "data/epoch.gresource.xml", "epoch.gresource")
}
