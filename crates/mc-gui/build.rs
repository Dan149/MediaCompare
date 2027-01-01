fn main() {
    // Emit Windows manifest path hint for MSVC/MinGW packaging.
    println!("cargo:rerun-if-changed=../../assets/windows/mediacompare.manifest");
}
