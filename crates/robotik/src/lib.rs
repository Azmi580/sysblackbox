//! ROS köprüsünü başlatma ve verisini okuma. Arayüz ve cümle içermez.
//!
//! - `konum`: ROS ve köprü bu bilgisayarda var mı, nerede.
//! - `sozlesme`: köprünün JSON satırları (`ros/SOZLESME.md`); ROS 1 ve ROS 2 aynı türleri kullanır.
//! - `istemci`: köprü sürecinin yaşam döngüsü ve pencerenin okuduğu `Goruntu`.
//! - `gecmis`: izlenen topic'in hız geçmişi ve beklenen hızın altına düştüğü aralıklar.
//! - `demo`: ROS olmadan inandırıcı veri.
//!
//! Köprüden gelen adlar ağdan gelir, güvenilmezdir: düz metin gösterilmeli.
//!
//! ```no_run
//! use robotik::{ros_var_mi, Ayar, Durum, Kopru};
//!
//! if !ros_var_mi() {
//!     return; // Sayfa listede çıkmaz.
//! }
//! let kopru = Kopru::yeni(Ayar::default()); // `--demo` için `Kopru::demo(Ayar::default())`
//! kopru.baslat(); // sayfa açılınca
//! kopru.izle("/robot/tarama").expect("geçerli topic adı");
//!
//! // Zamanlayıcının her vuruşunda; hiçbiri arayüzü bekletmez.
//! let mut cizilen = 0;
//! let g = kopru.goruntu();
//! if g.degisim_no != cizilen {
//!     cizilen = g.degisim_no;
//!     match &g.durum {
//!         Durum::Calisiyor => println!("{} node", g.dugumler.len()),
//!         diger => println!("{diger:?}"),
//!     }
//!     for i in &g.izlenenler {
//!         let hz = i.olcum.as_ref().and_then(|o| o.hz);
//!         let dusuk = i.dususler.last().is_some_and(|d| d.suruyor);
//!         println!("{} {hz:?} Hz, düşük: {dusuk}", i.topic);
//!     }
//! }
//!
//! kopru.durdur(); // sayfa gizlenince; beklemez
//! drop(kopru); // pencere kapanınca; köprü kapanana kadar bekler, süresi `Ayar` ile sınırlı
//! # let _ = cizilen;
//! ```

pub mod ayar;
pub mod demo;
pub mod gecmis;
pub mod istemci;
pub mod konum;
pub mod sozlesme;

mod akis;
mod model;

pub use ayar::{Ayar, HizAyari};
pub use gecmis::{BeklenenHiz, Dusus, Gecmis, HizKaynagi, Nokta};
pub use istemci::Kopru;
pub use konum::ros_var_mi;
pub use model::{Durum, Goruntu, HataNedeni, IzlemeHatasi, Izlenen};
