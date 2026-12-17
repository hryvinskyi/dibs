//! Prints the number of its process and runs until its standard input ends.

use std::io;

fn main() -> io::Result<()> {
    println!("{}", std::process::id());
    io::copy(&mut io::stdin(), &mut io::sink()).map(drop)
}
