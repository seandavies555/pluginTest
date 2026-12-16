use std::env;
use xtask::main_with_args;

fn main() {
    let args = env::args().skip(1);
    main_with_args("cargo xtask", args).unwrap();
}
