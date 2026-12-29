fn main() {
    glib_build_tools::compile_resources(&["data"], "data/click-clock.gresource.xml", "click-clock.gresource")
}
