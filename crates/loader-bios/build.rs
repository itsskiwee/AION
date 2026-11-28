fn main() {
    println!("cargo:rerun-if-changed=bios.S");
    println!("cargo:rerun-if-changed=linker.ld");
    println!("cargo:rerun-if-changed=../kernel/linker32.ld");
}
