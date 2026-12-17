//! Prints who the account record says this process runs as, and the places of that account: one to a
//! line. It opens none of them.

#[cfg(unix)]
fn main() -> Result<(), yw_secret_host::HostError> {
    use yw_secret_host::{Account, Places};

    let account = Account::current()?;
    let places = Places::of(&account);
    println!("{}", account.name());
    println!("{}", account.shell().display());
    println!("{}", account.home().display());
    for place in [
        places.directory(),
        places.socket(),
        places.lock_file(),
        places.vault_pointer(),
    ] {
        println!("{}", place.display());
    }
    Ok(())
}

#[cfg(not(unix))]
fn main() {}
