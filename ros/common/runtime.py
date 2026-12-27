"""Köprü sürecinin iki ROS sürümünde de aynı olan yanı: giriş, çıkış, kapanış, komutlar ve kendi yükü."""

import argparse
import os
import signal
import sys
import threading
import time

from common import core, settings

SURUM = "0.1.0"
CIKIS_BEKLEME_SN = 3
EN_COK_BEKLEYEN_KOMUT = 100
CIKIS_SINYALLERI = (signal.SIGINT, signal.SIGTERM)
SAAT_ATLAMASI_NS = 100 * 10**6

# Süreç çıkış kodları (PROTOCOL.md)
ROS_YOK = 3
ROS_BASLAMADI = 4


def log(metin):
    print("ros-kopru: " + metin, file=sys.stderr, flush=True)


def simdi_ms():
    return time.time_ns() // 10**6


def hazirla(aciklama):
    """`(yazıcı, ayar)` döner. Bundan sonra stdout yalnız sözleşme satırlarınındır."""
    # Kitaplıkların stdout'a yazacağı her şey stderr'e gider.
    cikti = os.dup(1)
    os.dup2(2, 1)
    secenek = argparse.ArgumentParser(description=aciklama)
    secenek.add_argument("--ayar", help="varsayılanların yerine geçecek yaml dosyası")
    return core.Yazici(cikti), settings.yukle(secenek.parse_args().ayar)


def kapanisi_sinirla():
    """Ana iş parçacığı dolu bir boruda ya da ROS kapanışında takılırsa süreç geride kalmasın."""
    time.sleep(CIKIS_BEKLEME_SN)
    os._exit(0)


def cikis_iste(kuyruk):
    kuyruk.put(("cik", None))
    kapanisi_sinirla()


def sinyal_bekle(kuyruk):
    """SIGINT ve SIGTERM'i ayrı iş parçacığında bekler; ana iş parçacığı takılı olsa da çalışır."""
    signal.sigwait(CIKIS_SINYALLERI)
    cikis_iste(kuyruk)


def stdin_oku(kuyruk):
    """stdin'i ayrı iş parçacığında okur; kapanınca çıkışı başlatır.

    Kapanışı kaçırmamak için hiç beklemez: kuyruk doluysa gelen komutlar atılır, bir kez bildirilir.
    """
    ayirici = core.SatirAyirici()
    tasti = False
    while True:
        try:
            veri = os.read(0, 65536)
        except OSError:
            veri = b""
        if not veri:
            break
        for satir in ayirici.ekle(veri):
            if kuyruk.qsize() < EN_COK_BEKLEYEN_KOMUT:
                kuyruk.put(("satir", satir))
                tasti = False
            elif not tasti:
                kuyruk.put(("tasti", None))
                tasti = True
    cikis_iste(kuyruk)


def dinlemeye_basla(kuyruk):
    """Kuyruğa `("satir", bayt)`, `("tasti", None)` ve `("cik", None)` koyan iş parçacıklarını açar."""
    # Sonradan açılan iş parçacıkları (ROS'unkiler dahil) bu engeli devralır; sinyali yalnız bekleyen alır.
    signal.pthread_sigmask(signal.SIG_BLOCK, CIKIS_SINYALLERI)
    for islev in (sinyal_bekle, stdin_oku):
        threading.Thread(target=islev, args=(kuyruk,), daemon=True).start()


class TemelKopru:
    """Alt sınıf `yeni_izlenen`, `izleme_basladi` ve `izleme_bitti` işlevlerini verir."""

    def __init__(self, ayar, yazici):
        self.ayar = ayar
        self.yazici = yazici
        self.izlenen = {}
        self.takip = core.DugumTakip(ayar["kesif"]["kayip_turu"], ayar["kesif"]["en_cok_kaybolan"])
        self.tur_no = 0
        self.dugum_sayisi = 0
        self._son_gonderilen = {}
        self._son_cpu = (time.monotonic(), time.process_time())
        self._saat_farki = time.time_ns() - time.monotonic_ns()

    def komut_isle(self, tur, satir):
        """Kuyruktan çıkan `satir` veya `tasti` öğesini işler ve cevabını yazar."""
        komut = topic = neden = None
        try:
            if tur == "tasti":
                raise ValueError("kuyruk_dolu")
            if satir is None:
                raise ValueError("satir_cok_uzun")
            komut, topic = core.komut_coz(satir)
        except ValueError as h:
            neden = str(h)
        if komut == "birak":
            i = self.izlenen.pop(topic, None)
            if i is None:
                neden = "izlenmiyor"
            else:
                self.izleme_bitti(i)
        elif komut == "izle" and topic not in self.izlenen:
            if len(self.izlenen) >= self.ayar["olcum"]["en_cok_izlenen"]:
                neden = "sinir_dolu"
            else:
                self.izlenen[topic] = self.yeni_izlenen()
                self.izleme_basladi(topic)
        self.yazici.yaz("cevap", komut=komut, topic=topic, sonuc="hata" if neden else "tamam", neden=neden)

    def kayiplari_yaz(self, gorulen):
        """Bu turda görülen node adlarını işler, kaybolduğu kesinleşenleri bildirir."""
        for ad, kaybolma_ms in self.takip.guncelle(gorulen, simdi_ms()):
            self.yazici.yaz("kayboldu", dugum=core.temiz_ad(ad), zaman_ms=kaybolma_ms)

    def liste_yaz(self, ad, ogeler, alinmayan):
        """Liste değiştiyse ya da yineleme zamanı geldiyse yazar."""
        if self._son_gonderilen.get(ad) == ogeler and self.tur_no % self.ayar["kesif"]["yineleme_turu"]:
            return
        self._son_gonderilen[ad] = ogeler
        ust = {"tur": ad, "zaman_ms": simdi_ms(), "tur_no": self.tur_no, "alinmayan": alinmayan}
        for satir in core.parcala(ust, ad, ogeler):
            self.yazici.ham(satir)

    def saat_atladi(self):
        """Bilgisayarın saati değişti mi? Eski varış zamanları o zaman yanlış boşluk gösterir."""
        fark = time.time_ns() - time.monotonic_ns()
        onceki, self._saat_farki = self._saat_farki, fark
        return abs(fark - onceki) > SAAT_ATLAMASI_NS

    def yuk(self):
        """Köprünün kendi yükü; `durum` satırının alanları."""
        simdi, cpu = time.monotonic(), time.process_time()
        yuzde = 100 * (cpu - self._son_cpu[1]) / max(simdi - self._son_cpu[0], 1e-3)
        self._son_cpu = (simdi, cpu)
        with open("/proc/self/statm", "rb") as d:
            rss = int(d.read().split()[1]) * os.sysconf("SC_PAGE_SIZE")
        return {"cpu_yuzde": round(yuzde, 2), "rss_bayt": rss}
