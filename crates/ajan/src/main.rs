//! Oturum boyunca açık kalan ajan: ölçer, üst bara yazar, açık pencereye yollar.

#![deny(unsafe_code)]

/// Standart `eprintln!` yazamayınca panikler; hata çıktısı dolu diskteki bir dosyaysa ya da okuyanı
/// kapandıysa ajan durmasın. Modüllerden önce tanımlı olduğundan hepsinde bu geçerlidir.
macro_rules! eprintln {
    ($($girdi:tt)*) => {{
        let _ = std::io::Write::write_fmt(&mut std::io::stderr(), format_args!("{}\n", format_args!($($girdi)*)));
    }};
}

mod bildirim;
mod gpu;
#[allow(unsafe_code)]
mod ham;
mod kara_kutu;
mod otomatik;
mod pencere;
mod ros;
mod simge;
mod soket;
mod toplayici;
mod ust_bar;

#[cfg(test)]
mod gecici;

use ham::sistem;
use ortak::ayar::Ayar;
use ortak::olcum::{AjanOlcumu, AjanSatiri, GpuEki, Olcum, TamSatir, Zorlanma};
use std::error::Error;
use std::path::PathBuf;
use std::process::ExitCode;
use std::time::{Duration, Instant};
use toplayici::Toplayici;

/// Kullanım yüzdesi iki okuma ister; ilk ölçüm için aradaki süre.
const ILK_OLCUM_ARASI: Duration = Duration::from_millis(500);

/// Sürücü bu sürede yanıt vermezse işlemci ögesi tek başına gösterilir.
const ILK_GPU_BEKLEMESI: Duration = Duration::from_secs(3);

const KULLANIM: &str = "Kullanım: sysblackbox-agent [--gecikmeli | --bir-kez]
  --gecikmeli  Ayardaki açılış gecikmesi kadar bekleyip başlar
  --bir-kez    Bir ölçümü JSON olarak basar ve çıkar";

fn main() -> ExitCode {
    let girdiler: Vec<String> = std::env::args_os().skip(1).map(|a| a.to_string_lossy().into_owned()).collect();
    let sonuc = match girdiler.iter().map(String::as_str).collect::<Vec<_>>()[..] {
        [] => calis(false),
        ["--gecikmeli"] => calis(true),
        ["--bir-kez"] => bir_kez(),
        _ => {
            eprintln!("{KULLANIM}");
            return ExitCode::from(2);
        }
    };
    match sonuc {
        Ok(()) => ExitCode::SUCCESS,
        Err(h) => {
            eprintln!("sysblackbox-agent: {h}");
            ExitCode::FAILURE
        }
    }
}

fn bir_kez() -> Result<(), Box<dyn Error>> {
    let mut t = Toplayici::yeni();
    std::thread::sleep(ILK_OLCUM_ARASI);
    let (ajan, gpu_ekleri) = birlestir(t.olc(), t.zorlanma(), gpu::bir_kez(&Ayar::yukle()));
    let olcum = TamSatir { satir: AjanSatiri { ajan, ag: t.ag(), fanlar: t.fanlar() }, gpu_ekleri };
    println!("{}", serde_json::to_string_pretty(&olcum)?);
    Ok(())
}

fn birlestir(olcum: Olcum, zorlanma: Zorlanma, gpu: gpu::Okuma) -> (AjanOlcumu, Vec<GpuEki>) {
    let ajan = AjanOlcumu {
        olcum: Olcum { gpular: gpu.gpular, ..olcum },
        zorlanma: Zorlanma { gpu_kisitlama: gpu.kisitlama, ..zorlanma },
    };
    (ajan, gpu.ekler)
}

fn calis(gecikmeli: bool) -> Result<(), Box<dyn Error>> {
    // Dosya güncellenirse /proc/self/exe adı bozulur; yol baştan alınır.
    let ajan_yolu: PathBuf = std::env::current_exe()?;
    let ayar = Ayar::yukle();
    let kapanma = sistem::kapanmayi_kur()?;
    if gecikmeli && sistem::bekle(&[(kapanma, true)], Duration::from_secs(ayar.acilis_gecikmesi_sn))[0] {
        return Ok(());
    }

    // Kilit süreç boyunca tutulur. $XDG_RUNTIME_DIR yoksa soket de kilit de olmaz.
    let mut _kilit = None;
    let mut soket = None;
    if let (Some(klasor), Some(yol)) = (ortak::calisma_klasoru(), ortak::soket_yolu()) {
        soket::klasor_hazirla(&klasor)?;
        _kilit = soket::kilit_al(&klasor)?;
        if _kilit.is_none() {
            eprintln!("sysblackbox-agent zaten çalışıyor");
            return Ok(());
        }
        soket = Some(soket::Soket::ac(&yol)?);
    } else {
        eprintln!("XDG_RUNTIME_DIR yok: soket açılmadı, yalnız üst bar çalışacak");
    }

    // Kara kutudan önce tanımlı: çıkışta önce kayıt diske yazılır, sonra köprünün kapanması beklenir.
    let mut ros;
    let mut toplayici = Toplayici::yeni();
    let mut gpu = gpu::GpuOkuyucu::baslat(&ayar);
    let mut ust_bar = ust_bar::UstBar::baslat(ajan_yolu)?;
    // Düşünce (çıkışta) bekleyen kayıtları yazar.
    let mut kara_kutu = kara_kutu::KaraKutu::ac(&ayar);
    ros = kara_kutu.as_ref().and_then(|_| ros::RosKaydedici::ac(&ayar.kara_kutu));
    let mut bildirimci = bildirim::Bildirimci::ac(&ayar, kara_kutu.is_some())?;
    let aralik = Duration::from_millis(ayar.yenileme_ms);
    let mut sonraki = Instant::now() + ILK_OLCUM_ARASI;
    let mut son: Option<TamSatir> = None;
    let baslangic = Instant::now();

    loop {
        let mut beklenen = vec![(kapanma, true)];
        beklenen.extend(soket.iter().flat_map(|s| s.tanitici()));
        let olaylar = sistem::bekle(&beklenen, sonraki.saturating_duration_since(Instant::now()));
        if olaylar[0] {
            return Ok(());
        }
        if let Some(s) = &mut soket {
            s.olaylari_isle(&olaylar[1..], || son.as_ref().and_then(satir));
        }
        let pencere_bagli = soket.as_ref().is_some_and(|s| s.istemci_var());
        gpu.derinlik_sec(gpu::Derinlik::sec(pencere_bagli, ayar.gpu_goster, kara_kutu.is_some()));
        if Instant::now() < sonraki {
            continue;
        }
        // Bu değerleri yalnız kara kutu ve pencere kullanır.
        let (zorlanma, ag, fanlar) = if kara_kutu.is_some() || pencere_bagli {
            (toplayici.zorlanma(), toplayici.ag(), toplayici.fanlar())
        } else {
            Default::default()
        };
        let (ajan, gpu_ekleri) = birlestir(toplayici.olc(), zorlanma, gpu.son());
        let olcum = TamSatir { satir: AjanSatiri { ajan, ag, fanlar }, gpu_ekleri };
        // İlk GPU yanıtı kısa süre beklenir; ögeler baştan doğru sırayla kaydolur.
        if !ayar.gpu_goster || !gpu.bilinmiyor() || baslangic.elapsed() > ILK_GPU_BEKLEMESI {
            ust_bar.guncelle(&ayar, &olcum.satir.ajan.olcum, ayar.gpu_secimi.sec(&olcum.gpu_ekleri));
        }
        if let Some(s) = soket.as_mut().filter(|s| s.istemci_var()) {
            if let Some(satir) = satir(&olcum) {
                s.yayinla(&satir);
            }
        }
        if let Some(k) = &mut kara_kutu {
            let gecen = baslangic.elapsed();
            let ros = ros.as_mut().and_then(|r| r.al());
            if let Some(kayit) = k.ekle(&olcum.satir, ros, gecen) {
                ust_bar.kayit_ekle(&kayit, &ayar.teshis);
                if let Some(b) = &mut bildirimci {
                    b.ekle(kayit, gecen);
                }
            }
        }
        son = Some(olcum);
        sonraki = sonraki_olcum(sonraki, aralik, Instant::now());
    }
}

/// Geç kalındıysa kaçan ölçümler art arda yapılmaz. İki ölçüm yarım aralıktan yakın da olmaz:
/// kısa farktan çıkan yüzde yanıltır (sahte %0 ya da %100).
fn sonraki_olcum(planlanan: Instant, aralik: Duration, simdi: Instant) -> Instant {
    let siradaki = planlanan + aralik;
    if siradaki < simdi + aralik / 2 { simdi + aralik } else { siradaki }
}

/// Satır sonuyla biten JSON. Sınırı aşan satır yollanmaz.
fn satir(olcum: &TamSatir) -> Option<Vec<u8>> {
    let mut s = serde_json::to_vec(olcum).ok()?;
    s.push(b'\n');
    (s.len() <= ortak::EN_BUYUK_SATIR).then_some(s)
}

#[cfg(test)]
mod testler {
    use super::*;

    #[test]
    fn gec_kalan_olcumden_sonra_tam_aralik_beklenir() {
        let (t, ms) = (Instant::now(), Duration::from_millis);
        let sonraki = |gecikme| sonraki_olcum(t, ms(1000), t + ms(gecikme)) - t;
        // Küçük gecikme ritmi bozmaz.
        assert_eq!([sonraki(0), sonraki(500)], [ms(1000), ms(1000)]);
        assert_eq!([sonraki(501), sonraki(1000), sonraki(60_000)], [ms(1501), ms(2000), ms(61_000)]);
    }
}
