//! Saf Rust X11 pencere yardımcısı (`gdk4-x11` + `x11rb`).
//!
//! Wayland oturumunda hiçbir X11 bağlantısı açmaz ve `None` döndürür.

use gtk::prelude::*;
use x11rb::connection::Connection;
use x11rb::protocol::xproto::{
    ClientMessageEvent, ConfigureWindowAux, ConnectionExt, EventMask, KeyButMask,
};
use x11rb::rust_connection::RustConnection;

use super::durum::EkranAlani;

/// Yüzen mini pencere için EWMH üstte tutma ve konum işlemleri.
pub struct X11Pencere {
    conn: RustConnection,
    kok: u32,
    xid: u32,
    atom_wm_state: u32,
    atom_wm_state_above: u32,
}

impl X11Pencere {
    /// Verilen GDK yüzeyine X11 üzerinden bağlanır; Wayland'da hemen `None` döner.
    pub fn baglan(surface: &gtk::gdk::Surface) -> Option<Self> {
        let x11_surface = surface.downcast_ref::<gdk4_x11::X11Surface>()?;
        let xid = u32::try_from(x11_surface.xid()).ok()?;
        if xid == 0 {
            return None;
        }

        let ekran_adi = surface.display().name();
        let (conn, screen_num) = RustConnection::connect(Some(ekran_adi.as_str()))
            .or_else(|_| RustConnection::connect(None))
            .ok()?;
        let kok = conn.setup().roots.get(screen_num)?.root;

        let atom_wm_state = conn
            .intern_atom(false, b"_NET_WM_STATE")
            .ok()?
            .reply()
            .ok()?
            .atom;
        let atom_wm_state_above = conn
            .intern_atom(false, b"_NET_WM_STATE_ABOVE")
            .ok()?
            .reply()
            .ok()?
            .atom;

        Some(Self {
            conn,
            kok,
            xid,
            atom_wm_state,
            atom_wm_state_above,
        })
    }

    /// Pencere yöneticisine `_NET_WM_STATE_ABOVE` istemci iletisi gönderir.
    pub fn ustte_tut(&self) -> bool {
        let olay = ClientMessageEvent::new(
            32,
            self.xid,
            self.atom_wm_state,
            [1_u32, self.atom_wm_state_above, 0, 1, 0],
        );
        self.conn
            .send_event(
                false,
                self.kok,
                EventMask::SUBSTRUCTURE_REDIRECT | EventMask::SUBSTRUCTURE_NOTIFY,
                olay,
            )
            .is_ok()
            && self.conn.flush().is_ok()
    }

    /// Pencerenin X11 fiziksel piksel konumunu ayarlar.
    pub fn konum_ayarla(&self, x: i32, y: i32) -> bool {
        self.conn
            .configure_window(self.xid, &ConfigureWindowAux::new().x(x).y(y))
            .is_ok()
            && self.conn.flush().is_ok()
    }

    /// Pencerenin kök pencereye göre X11 fiziksel piksel konumunu okur.
    pub fn konum_oku(&self) -> Option<(i32, i32)> {
        let yanit = self
            .conn
            .translate_coordinates(self.xid, self.kok, 0, 0)
            .ok()?
            .reply()
            .ok()?;
        Some((i32::from(yanit.dst_x), i32::from(yanit.dst_y)))
    }

    /// Pencerenin X11 fiziksel konumunu ve sol fare tuşunun basılı olup olmadığını okur.
    pub fn konum_ve_sol_basili(&self) -> Option<((i32, i32), bool)> {
        let konum = self.konum_oku()?;
        let sol_basili = self
            .conn
            .query_pointer(self.kok)
            .ok()
            .and_then(|c| c.reply().ok())
            .is_some_and(|yanit| yanit.mask.contains(KeyButMask::BUTTON1));
        Some((konum, sol_basili))
    }
}

/// Verilen GDK yüzeyinin X11 üzerinde olup olmadığını döndürür.
pub fn x11_mi(surface: &gtk::gdk::Surface) -> bool {
    surface.downcast_ref::<gdk4_x11::X11Surface>().is_some()
}

/// GDK ekranındaki tüm monitörlerin mantıksal alanlarını ve ölçeklerini okur.
pub fn ekran_alanlari(display: &gtk::gdk::Display) -> Vec<EkranAlani> {
    let liste = display.monitors();
    let adet = liste.n_items();
    let mut sonuc = Vec::with_capacity(adet as usize);
    for i in 0..adet {
        let Some(oge) = liste.item(i) else {
            continue;
        };
        let Ok(monitor) = oge.downcast::<gtk::gdk::Monitor>() else {
            continue;
        };
        let geo = monitor.geometry();
        sonuc.push(EkranAlani {
            x: geo.x(),
            y: geo.y(),
            genislik: geo.width(),
            yukseklik: geo.height(),
            olcek: monitor.scale_factor().max(1),
        });
    }
    sonuc
}
