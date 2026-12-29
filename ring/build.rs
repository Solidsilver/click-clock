//! The phone may not have gtk4-layer-shell, so install.sh brings it.
fn main() {
    println!("cargo::rustc-link-arg-bins=-Wl,-rpath,$ORIGIN/../share/click-clock/lib");
}
