//! İsteğe bağlı işlemci watt servisi ve istemcisi.
//!
//! Servis güç sayacını okur, bağlanan herkese saniyede bir `42\n` biçiminde tam watt yollar. İstemciden
//! hiçbir şey okumaz.
//!
//! Neden D-Bus değil, `/run` altında soket:
//! - Soketi systemd açar; servis geçici kullanıcıyla (`DynamicUser`) çalışsa da adresi başkası kapamaz.
//!   D-Bus'ta adı koruyan politika kullanıcı adı ister, geçici kullanıcı ise politika yüklenirken yoktur.
//! - Girdi hiç okunmadığından yetkili süreçte ileti ayrıştıran kod bulunmaz.
//! - Politika ve etkinleştirme dosyası ile zbus gerekmez.
//!
//! Bedeli: değer `busctl` gibi hazır araçlarla görülmez.

#![forbid(unsafe_code)]

mod istemci;
pub mod sayac;
pub mod servis;

pub use istemci::Istemci;

/// `kurulum/sysblackbox-watt.socket` içindeki adresle aynı olmalı.
pub const SOKET_YOLU: &str = "/run/sysblackbox-watt.sock";
