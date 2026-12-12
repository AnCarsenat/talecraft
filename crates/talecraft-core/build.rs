//! The example scenarios are embedded with `include_dir!`, which only tracks the files
//! it saw. Watching the whole folder makes new scenarios and files trigger a rebuild.

fn main() {
    println!("cargo:rerun-if-changed=../../scenarios");
}
