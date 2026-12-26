//! Soketi systemd açar ve standart girdi olarak verir. Komut satırı ve ortam değişkeni okunmaz.

#![forbid(unsafe_code)]

use std::io;
use std::os::fd::AsFd;
use std::os::unix::net::UnixListener;
use std::path::Path;
use std::process::ExitCode;
use watt_servisi::{sayac, servis};

fn main() -> ExitCode {
    let sonuc = dinleyici().and_then(|d| servis::calis(&d, Path::new(sayac::KOK), servis::BOSTA_KAPANMA));
    match sonuc {
        Ok(()) => ExitCode::SUCCESS,
        Err(h) => {
            eprintln!("sysblackbox-watt: {h}");
            ExitCode::FAILURE
        }
    }
}

fn dinleyici() -> io::Result<UnixListener> {
    let d = UnixListener::from(io::stdin().as_fd().try_clone_to_owned()?);
    // Elle başlatılırsa standart girdi soket değildir.
    d.local_addr().map_err(|_| io::Error::other("bu servis systemd soketiyle başlatılır"))?;
    Ok(d)
}
