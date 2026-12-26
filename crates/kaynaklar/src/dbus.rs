//! Sistem veri yoluna bağlanma ve özellik okuma. Özellik yazan işlev bilerek yoktur.

use std::collections::HashMap;
use std::time::Duration;
use zbus::blocking::{connection, Connection};
use zbus::zvariant::{OwnedValue, Value};

/// Yanıt vermeyen servis çağıranı en çok bu kadar bekletir.
const SURE_SINIRI: Duration = Duration::from_secs(5);

pub type Ozellikler = HashMap<String, OwnedValue>;

/// Servisin hata açıklaması alınmaz: içinde disk seri numarası geçebilir.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DbusHatasi {
    /// Veri yolu ya da servis yok.
    ServisYok,
    /// Servis var ama istenen nesne, arayüz veya değer yok.
    Yok,
    IzinYok,
    Diger,
}

impl From<zbus::Error> for DbusHatasi {
    fn from(h: zbus::Error) -> Self {
        match h {
            zbus::Error::MethodError(ad, _, _) => hata_adi_coz(ad.as_str()),
            _ => DbusHatasi::Diger,
        }
    }
}

fn hata_adi_coz(ad: &str) -> DbusHatasi {
    let Some(kisa) = ad.strip_prefix("org.freedesktop.DBus.Error.") else { return DbusHatasi::Diger };
    match kisa {
        "ServiceUnknown" | "NameHasNoOwner" | "Disconnected" => DbusHatasi::ServisYok,
        "UnknownObject" | "UnknownInterface" | "UnknownMethod" | "UnknownProperty" | "InvalidArgs" => {
            DbusHatasi::Yok
        }
        "AccessDenied" | "AuthFailed" => DbusHatasi::IzinYok,
        k if k.starts_with("Spawn.") => DbusHatasi::ServisYok,
        _ => DbusHatasi::Diger,
    }
}

pub(crate) fn baglan() -> Result<Connection, DbusHatasi> {
    connection::Builder::system()
        .and_then(|b| b.method_timeout(SURE_SINIRI).build())
        .map_err(|_| DbusHatasi::ServisYok)
}

/// Bir servis nesnesinin adresi.
#[derive(Clone, Copy)]
pub(crate) struct Adres<'a> {
    pub servis: &'a str,
    pub yol: &'a str,
    pub arayuz: &'a str,
}

const OZELLIK_ARAYUZU: &str = "org.freedesktop.DBus.Properties";

pub(crate) fn ozellik(b: &Connection, a: Adres, ad: &str) -> Result<OwnedValue, DbusHatasi> {
    let yanit = b.call_method(Some(a.servis), a.yol, Some(OZELLIK_ARAYUZU), "Get", &(a.arayuz, ad))?;
    Ok(yanit.body().deserialize()?)
}

/// Arayüzün bütün özellikleri. Seri numarası taşıyan arayüzlerde (Drive, Block) kullanılmaz.
pub(crate) fn ozellikler(b: &Connection, a: Adres) -> Result<Ozellikler, DbusHatasi> {
    let yanit = b.call_method(Some(a.servis), a.yol, Some(OZELLIK_ARAYUZU), "GetAll", &(a.arayuz))?;
    Ok(yanit.body().deserialize()?)
}

/// Eksik ya da beklenmeyen türdeki özellik `None` olur.
pub(crate) fn al<'a, T: TryFrom<Value<'a>>>(o: &'a Ozellikler, ad: &str) -> Option<T> {
    let deger: Value<'a> = Value::try_from(o.get(ad)?).ok()?;
    T::try_from(deger).ok()
}

#[cfg(test)]
mod testler {
    use super::*;

    #[test]
    fn hata_adlari() {
        for (ad, beklenen) in [
            ("org.freedesktop.DBus.Error.ServiceUnknown", DbusHatasi::ServisYok),
            ("org.freedesktop.DBus.Error.Spawn.ChildExited", DbusHatasi::ServisYok),
            ("org.freedesktop.DBus.Error.InvalidArgs", DbusHatasi::Yok),
            ("org.freedesktop.DBus.Error.AccessDenied", DbusHatasi::IzinYok),
            ("org.freedesktop.UDisks2.Error.Failed", DbusHatasi::Diger),
            ("", DbusHatasi::Diger),
        ] {
            assert_eq!(hata_adi_coz(ad), beklenen, "{ad}");
        }
    }
}
