"""ROS 2 köprüsü: ROS ağını izler, her satırda bir JSON yazar. Biçim: SOZLESME.md

Yalnız izleme: yayın yapmaz, servis çağırmaz, parametre okumaz ve yazmaz.
"""

import argparse
import os
import queue
import signal
import sys
import threading
import time

import ayar as ayar_modulu
import cekirdek
from surecler import ON_EK_BOYU, Eslesme, SurecTablosu, esle, olenleri_ayikla, stat_coz

SURUM = "0.1.0"
CIKIS_BEKLEME_SN = 3
EN_COK_BEKLEYEN_KOMUT = 100
BIR_UYANISTA_EN_COK = 100
CIKIS_SINYALLERI = (signal.SIGINT, signal.SIGTERM)


def log(metin):
    print(f"ros-kopru: {metin}", file=sys.stderr, flush=True)


def simdi_ms():
    return time.time_ns() // 10**6


def cikis_iste(komutlar):
    """Çıkışı başlatır. Ana iş parçacığı dolu bir boruda ya da DDS kapanışında takılırsa süreç geride kalmaz."""
    komutlar.put(("cik", None))
    time.sleep(CIKIS_BEKLEME_SN)
    os._exit(0)


def sinyal_bekle(komutlar):
    """SIGINT ve SIGTERM'i ayrı iş parçacığında bekler; ana iş parçacığı takılı olsa da çalışır."""
    signal.sigwait(CIKIS_SINYALLERI)
    cikis_iste(komutlar)


def stdin_oku(komutlar):
    """stdin'i ayrı iş parçacığında okur; kapanınca çıkışı başlatır.

    Kapanışı kaçırmamak için hiç beklemez: kuyruk doluysa gelen komutlar atılır, bir kez bildirilir.
    """
    ayirici = cekirdek.SatirAyirici()
    tasti = False
    while True:
        try:
            veri = os.read(0, 65536)
        except OSError:
            veri = b""
        if not veri:
            break
        for satir in ayirici.ekle(veri):
            if komutlar.qsize() < EN_COK_BEKLEYEN_KOMUT:
                komutlar.put(("satir", satir))
                tasti = False
            elif not tasti:
                komutlar.put(("tasti", None))
                tasti = True
    cikis_iste(komutlar)


class Izlenen:
    """İzlenmesi istenen bir topic."""

    def __init__(self, ayar):
        y = ayar["yas"]
        self.istatistik = cekirdek.Istatistik(
            ayar["olcum"]["pencere_ms"], y["negatif_tolerans_ms"], y["asiri_ms"])
        self.abonelik = None
        self.tip = None
        self.mesaj_sinifi = None
        self.damgali = False
        self.hata = None  # Yeniden denemeyi gerektirmeyen durum; tür değişince silinir.


class Kopru:
    def __init__(self, ros, ayar, yazici, komutlar):
        self.ros = ros
        self.ayar = ayar
        self.yazici = yazici
        self.komutlar = komutlar
        self.izlenen = {}
        self.bekleme_kumesi = None
        self.tablo = SurecTablosu()
        self.takip = cekirdek.DugumTakip(ayar["kesif"]["kayip_turu"], ayar["kesif"]["en_cok_kaybolan"])
        self.yalniz_yerel = os.environ.get("ROS_LOCALHOST_ONLY") == "1"
        self.makineler = set()
        self.eslesme = {}
        self.baslangiclar = {}
        kendi = (ros.dugum.get_name(), ros.dugum.get_namespace())
        with open("/proc/self/stat", "rb") as d:
            self.baslangiclar[kendi] = (stat_coz(d.read())[2], None)
        self.eslesme[kendi] = Eslesme(os.getpid(), "kesin", ("kendi",), (), "bu")
        self.servisler = {}
        self.topicler = {}
        self.tur_no = 0
        self.son_gonderilen = {}
        self.dugum_sayisi = 0
        self.kesif_ms = None
        self.clock_yayinci = 0
        self.son_cpu = (time.monotonic(), time.process_time())
        self.saat_farki = time.time_ns() - time.monotonic_ns()

    # --- Ana döngü ---

    def calis(self):
        k, o = self.ayar["kesif"], self.ayar["olcum"]
        sonraki_kesif = time.monotonic()
        sonraki_olcum = sonraki_kesif + o["aralik_ms"] / 1000
        kesif = None
        while True:
            simdi = time.monotonic()
            if kesif is None and simdi >= sonraki_kesif:
                sonraki_kesif = simdi + k["aralik_ms"] / 1000
                kesif = self.kesif_turu()
            if kesif is not None and self._dilim(kesif, k["dilim_ms"] / 1000):
                kesif = None
            if time.monotonic() >= sonraki_olcum:
                self.olcum_yaz()
                sonraki_olcum = max(sonraki_olcum + o["aralik_ms"] / 1000, time.monotonic())
            hedef = sonraki_olcum if kesif is not None else min(sonraki_olcum, sonraki_kesif)
            bekleme = 0 if kesif is not None else max(0.0, hedef - time.monotonic())
            if not self.bekle(bekleme):
                return

    @staticmethod
    def _dilim(uretec, sure):
        """Keşfi en çok `sure` kadar ilerletir; bittiyse True."""
        son = time.monotonic() + sure
        for _ in uretec:
            if time.monotonic() >= son:
                return False
        return True

    def bekle(self, sure):
        """Komut veya mesaj bekler. Çıkış istendiyse False."""
        try:
            if any(i.abonelik for i in self.izlenen.values()):
                self.mesajlari_al(min(sure, 0.1))
                tur, satir = self.komutlar.get_nowait()
            elif sure > 0:
                tur, satir = self.komutlar.get(timeout=sure)
            else:
                tur, satir = self.komutlar.get_nowait()
        except queue.Empty:
            return True
        if tur == "cik":
            return False
        if tur == "tasti":
            self.yazici.yaz("cevap", komut=None, topic=None, sonuc="hata", neden="kuyruk_dolu")
        else:
            self.komut_isle(satir)
        return True

    # --- Komutlar ---

    def komut_isle(self, satir):
        try:
            if satir is None:
                raise ValueError("satir_cok_uzun")
            komut, topic = cekirdek.komut_coz(satir)
        except ValueError as h:
            self.yazici.yaz("cevap", komut=None, topic=None, sonuc="hata", neden=str(h))
            return
        neden = None
        if komut == "birak":
            i = self.izlenen.pop(topic, None)
            if i is None:
                neden = "izlenmiyor"
            else:
                self.abonelik_kapat(i)
        elif topic not in self.izlenen:
            if len(self.izlenen) >= self.ayar["olcum"]["en_cok_izlenen"]:
                neden = "sinir_dolu"
            else:
                self.izlenen[topic] = Izlenen(self.ayar)
                self.abone_ol(topic)
        self.yazici.yaz("cevap", komut=komut, topic=topic, sonuc="hata" if neden else "tamam", neden=neden)

    # --- Abonelik ---

    def abone_ol(self, topic):
        """Topic'in türü biliniyorsa abone olur; değilse sonraki keşif turunda yeniden denenir."""
        i, t = self.izlenen[topic], self.topicler.get(topic)
        if not t or not t["yayin_qos"]:
            return
        tip = t["yayin_tipleri"][0]
        if i.tip == tip:
            return
        self.abonelik_kapat(i)
        i.tip, i.hata = tip, None
        i.istatistik.sifirla()
        sinif = self.ros.mesaj_sinifi(tip)
        if sinif is None:
            i.hata = "tur_bulunamadi"
            return
        try:
            i.abonelik = self.ros.abone_ol(topic, sinif, self.ayar["olcum"]["kuyruk"])
        except Exception as h:
            log(f"abone olunamadı: {type(h).__name__}")
            i.hata = "abone_olunamadi"
            return
        i.mesaj_sinifi = sinif
        i.damgali = self.ros.damgali_mi(sinif)
        self.bekleme_kumesi = None

    def abonelik_kapat(self, i):
        if i.abonelik is not None:
            self.bekleme_kumesi = None
            self.ros.dugum.destroy_subscription(i.abonelik)
            i.abonelik = None

    def mesajlari_al(self, sure):
        aktif = {i.abonelik.handle.pointer: i for i in self.izlenen.values() if i.abonelik}
        if self.bekleme_kumesi is None:
            self.bekleme_kumesi = self.ros.bekleme_kumesi(len(aktif))
        bk = self.bekleme_kumesi
        bk.clear_entities()
        for i in aktif.values():
            bk.add_subscription(i.abonelik.handle)
        bk.wait(int(sure * 1e9))
        hazir = bk.get_ready_entities("subscription")
        for isaretci in hazir:
            i = aktif[isaretci]
            for _ in range(BIR_UYANISTA_EN_COK):
                try:
                    sonuc = self.ros.mesaj_al(i.abonelik, i.mesaj_sinifi)
                except Exception as h:
                    log(f"mesaj alınamadı: {type(h).__name__}")
                    break
                if sonuc is None:
                    break
                ham, bilgi = sonuc
                # Varışı DDS damgalar, toplu almak ölçümü bozmaz. CycloneDDS varışı bildirmez.
                varis = bilgi["received_timestamp"] or time.time_ns()
                i.istatistik.ekle(varis, len(ham), (cekirdek.damga_coz(ham) or 0) if i.damgali else None)
        if hazir:
            time.sleep(self.ayar["olcum"]["birlestirme_ms"] / 1000)

    # --- Keşif ---

    def kesif_turu(self):
        """Üreteç: bir keşif turu. Ölçümü bekletmemek için sık sık durur."""
        bas = time.monotonic()
        k = self.ayar["kesif"]
        self.tur_no += 1
        dugum = self.ros.dugum
        kendi = cekirdek.tam_ad(dugum.get_name(), dugum.get_namespace())

        sayilar = {}
        for ad, uzay in dugum.get_node_names_and_namespaces():
            sayilar[ad, uzay] = sayilar.get((ad, uzay), 0) + 1
        toplam_dugum = len(sayilar)
        sayilar = dict(sorted(sayilar.items())[:k["en_cok_dugum"]])
        yield

        yayinlar, abonelikler, on_ekler = {}, {}, {}
        topicler = {}
        listesi = sorted(dugum.get_topic_names_and_types())
        for ad, tipler in listesi[:k["en_cok_topic"]]:
            try:
                yayin = dugum.get_publishers_info_by_topic(ad)
                yield
                abone = dugum.get_subscriptions_info_by_topic(ad)
            except Exception:
                continue  # Geçersiz ad veya tam o anda kaybolan topic.
            for uclar, hedef in ((yayin, yayinlar), (abone, abonelikler)):
                for u in uclar:
                    sahip = (u.node_name, u.node_namespace)
                    on_ek = bytes(u.endpoint_gid)[:ON_EK_BOYU]
                    if cekirdek.tam_ad(*sahip) == kendi:
                        self.makineler.add(on_ek[2:4])
                        continue
                    hedef.setdefault(sahip, set()).add(ad)
                    on_ekler.setdefault(sahip, set()).add(on_ek)
            abone = [u for u in abone if cekirdek.tam_ad(u.node_name, u.node_namespace) != kendi]
            if yayin or abone:
                topicler[ad] = self.topic_ozeti(tipler, yayin, abone)
            yield
        self.topicler = topicler
        self.clock_yayinci = topicler.get("/clock", {}).get("yayinci_sayisi", 0)

        for sahip in sayilar:
            # Node, servislerinden önce keşfedilebilir; boş liste bu yüzden her tur yeniden sorulur.
            if not self.servisler.get(sahip) or self.tur_no % k["servis_turu"] == 0:
                try:
                    self.servisler[sahip] = {
                        a for a, _ in dugum.get_service_names_and_types_by_node(*sahip)}
                except Exception:
                    self.servisler.setdefault(sahip, set())  # Node o anda kayboldu.
                yield
        self.servisler = {s: v for s, v in self.servisler.items() if s in sayilar}

        yield from self.surecleri_esle(sayilar, on_ekler)

        zaman = simdi_ms()
        adlar = {cekirdek.tam_ad(*s): s for s in sayilar}
        for ad, kaybolma_ms in self.takip.guncelle(adlar, zaman):
            self.yazici.yaz("kayboldu", dugum=cekirdek.temiz_ad(ad), zaman_ms=kaybolma_ms)
        self.dugum_sayisi = sum(1 for d in self.takip.kayitlar.values() if d["durum"] != "kayboldu")
        self.dugumleri_yaz(adlar, sayilar, yayinlar, abonelikler, kendi, toplam_dugum)
        yield
        self.topicleri_yaz(len(listesi))
        for topic in list(self.izlenen):  # Araya giren izle/birak komutu sözlüğü değiştirir.
            if topic in self.izlenen:
                self.abone_ol(topic)
                yield
        self.kesif_ms = round((time.monotonic() - bas) * 1000, 1)

    def topic_ozeti(self, tipler, yayin, abone):
        yq, aq = {}, {}
        for uclar, hedef in ((yayin, yq), (abone, aq)):
            for u in uclar:
                q = self.ros.qos_ozeti(u.qos_profile)
                hedef[tuple(q.values())] = (q, u.qos_profile)
        uyumsuz = any(not self.ros.qos_uyumlu(yk, y, ak, a)
                      for yk, (_, y) in yq.items() for ak, (_, a) in aq.items())
        return {
            "tipler": sorted(tipler),
            "yayin_tipleri": sorted({u.topic_type for u in yayin}),
            "yayinci_sayisi": len(yayin),
            "abone_sayisi": len(abone),
            "yayin_qos": [q for q, _ in yq.values()],
            "abone_qos": [q for q, _ in aq.values()],
            "qos_uyumsuz": uyumsuz,
        }

    def surecleri_esle(self, sayilar, on_ekler):
        for s, e in list(self.eslesme.items()):
            if s not in sayilar and cekirdek.tam_ad(*s) not in self.takip.kayitlar:
                del self.eslesme[s]
        eksik = [s for s in sayilar
                 if s not in self.eslesme or self.eslesme[s].kesinlik != "kesin" or not self.surec_var(s)]
        # Yeni gelen ya da süreci biten (belki yeniden başlayan) node varsa beklemeden bakılır.
        yeni = any(s not in self.eslesme or self.eslesme[s].pid and not self.surec_var(s) for s in eksik)
        if not eksik or not (yeni or self.tur_no % self.ayar["kesif"]["surec_tarama_turu"] == 0):
            return
        yield from self.tablo.tara()
        girdi = {}
        for s, n in sayilar.items():
            kimlikler = frozenset(on_ekler.get(s, ()))
            e = self.eslesme.get(s)
            if e and e.pid and not self.surec_var(s):
                # Ölen süreç DDS'te ~20 sn daha görünür; aynı adla yeniden başlayan node'u gölgelemesin.
                kimlikler = olenleri_ayikla(kimlikler, e.pid)
            girdi[s] = (kimlikler, n)
        sonuc = esle(girdi, self.tablo.surecler, self.tablo.ros_mu, self.makineler, self.yalniz_yerel)
        for s in eksik:
            e, eski = sonuc[s], self.eslesme.get(s)
            # Süreci ölen node DDS'te bir süre daha görünür; bilinen PID silinmez, "bitti" diye bildirilir.
            if e.pid is None and eski and eski.pid and not self.surec_var(s):
                continue
            self.eslesme[s] = e
            if e.pid:
                surec = self.tablo.surecler[e.pid]
                self.baslangiclar[s] = (surec.baslangic, surec.sim)
        self.baslangiclar = {s: b for s, b in self.baslangiclar.items() if s in self.eslesme}

    def surec_var(self, sahip):
        e = self.eslesme.get(sahip)
        return bool(e and e.pid and self.tablo.yasiyor(e.pid, self.baslangiclar[sahip][0]))

    # --- Çıktı ---

    def degisti(self, ad, icerik):
        """Liste değiştiyse ya da yineleme zamanı geldiyse True."""
        if self.son_gonderilen.get(ad) == icerik and self.tur_no % self.ayar["kesif"]["yineleme_turu"]:
            return False
        self.son_gonderilen[ad] = icerik
        return True

    def dugumleri_yaz(self, adlar, sayilar, yayinlar, abonelikler, kendi, toplam):
        def adlari(kume):
            return [cekirdek.temiz_ad(a) for a in sorted(kume)[:cekirdek.EN_COK_BAGLANTI]]

        surecte = {}
        for s in sayilar:
            e = self.eslesme.get(s)
            if e and e.pid:
                surecte[e.pid] = surecte.get(e.pid, 0) + 1
        sahipler = {**{cekirdek.tam_ad(*s): s for s in self.eslesme}, **adlar}
        ogeler = []
        for tam, k in sorted(self.takip.kayitlar.items()):
            sahip = sahipler.get(tam)
            ad, uzay = sahip or (tam.rpartition("/")[2], tam.rpartition("/")[0] or "/")
            e = self.eslesme.get(sahip, Eslesme())
            y, a, s = (yayinlar.get(sahip, ()), abonelikler.get(sahip, ()), self.servisler.get(sahip, ()))
            baslangic, sim = self.baslangiclar.get(sahip, (None, None)) if e.pid else (None, None)
            ogeler.append({
                "ad": cekirdek.temiz_ad(ad),
                "uzay": cekirdek.temiz_ad(uzay),
                "gizli": cekirdek.gizli_mi(tam),
                "kendi": tam == kendi,
                "durum": k["durum"],
                "gorunme_ms": k["gorunme_ms"],
                "kaybolma_ms": k["kaybolma_ms"],
                "geri_gelme": k["geri_gelme"],
                "ayni_adli": sayilar.get(sahip, 0),
                "yayinlar": adlari(y),
                "abonelikler": adlari(a),
                "servisler": adlari(s),
                "kirpilan": sum(max(0, len(x) - cekirdek.EN_COK_BAGLANTI) for x in (y, a, s)),
                "pid": e.pid,
                "surec_baslangic": baslangic,
                "kesinlik": e.kesinlik,
                "kanit": list(e.kanit),
                "aday_pidler": list(e.adaylar[:20]),
                "surec": None if not e.pid else "calisiyor" if self.surec_var(sahip) else "bitti",
                "surecteki_node": surecte.get(e.pid, 0) if e.pid else None,
                "makine": e.makine,
                "sim_saati": sim,
            })
        if self.degisti("dugumler", ogeler):
            ust = {"tur": "dugumler", "zaman_ms": simdi_ms(), "tur_no": self.tur_no,
                   "alinmayan": toplam - len(sayilar)}
            for satir in cekirdek.parcala(ust, "dugumler", ogeler):
                self.yazici.ham(satir)

    def topicleri_yaz(self, toplam):
        ogeler = [{
            "ad": cekirdek.temiz_ad(ad),
            "gizli": cekirdek.gizli_mi(ad),
            "tipler": [cekirdek.temiz_ad(x) for x in t["tipler"][:10]],
            "yayinci_sayisi": t["yayinci_sayisi"],
            "abone_sayisi": t["abone_sayisi"],
            "yayin_qos": t["yayin_qos"][:10],
            "abone_qos": t["abone_qos"][:10],
            "qos_uyumsuz": t["qos_uyumsuz"],
            "izleniyor": ad in self.izlenen,
        } for ad, t in self.topicler.items()]
        if self.degisti("topicler", ogeler):
            ust = {"tur": "topicler", "zaman_ms": simdi_ms(), "tur_no": self.tur_no,
                   "alinmayan": max(0, toplam - self.ayar["kesif"]["en_cok_topic"])}
            for satir in cekirdek.parcala(ust, "topicler", ogeler):
                self.yazici.ham(satir)

    def izleme_durumu(self, topic, i):
        t = self.topicler.get(topic)
        if i.hata:
            return i.hata
        if not t or not t["yayin_qos"]:
            return "yayinci_yok"
        if i.abonelik is None:
            return "bekliyor"
        if not self.ros.dinlenebilir(t["yayin_qos"]):
            return "qos_uyumsuz"
        return "olculuyor" if i.istatistik.toplam else "mesaj_yok"

    def olcum_yaz(self):
        fark = time.time_ns() - time.monotonic_ns()
        if abs(fark - self.saat_farki) > 100 * 10**6:
            # Bilgisayarın saati değişti; eski varış zamanları yanlış boşluk gösterirdi.
            for i in self.izlenen.values():
                i.istatistik.sifirla()
        self.saat_farki = fark

        an = time.time_ns()
        if self.izlenen:
            liste = []
            for topic, i in self.izlenen.items():
                t = self.topicler.get(topic)
                ozet = i.istatistik.ozet(an)
                if ozet["yas_durumu"] == "saat_uyumsuz" and self.clock_yayinci:
                    ozet["yas_durumu"] = "sim_saati"
                liste.append({
                    "topic": topic,
                    "tip": cekirdek.temiz_ad(i.tip) if i.tip else None,
                    "durum": self.izleme_durumu(topic, i),
                    "birden_cok_tip": bool(t and len(t["yayin_tipleri"]) > 1),
                    **ozet,
                })
            self.yazici.yaz("olcum", zaman_ms=an // 10**6,
                            pencere_ms=self.ayar["olcum"]["pencere_ms"], topicler=liste)
        simdi, cpu = time.monotonic(), time.process_time()
        yuzde = 100 * (cpu - self.son_cpu[1]) / max(simdi - self.son_cpu[0], 1e-3)
        self.son_cpu = (simdi, cpu)
        with open("/proc/self/statm", "rb") as d:
            rss = int(d.read().split()[1]) * os.sysconf("SC_PAGE_SIZE")
        self.yazici.yaz("durum", zaman_ms=an // 10**6, cpu_yuzde=round(yuzde, 2), rss_bayt=rss,
                        kesif_ms=self.kesif_ms, dugum_sayisi=self.dugum_sayisi,
                        topic_sayisi=len(self.topicler), izlenen_sayisi=len(self.izlenen),
                        clock_yayinci=self.clock_yayinci)


def main():
    # stdout yalnız sözleşme satırlarınındır: kitaplıkların yazacağı her şey stderr'e gider.
    cikti = os.dup(1)
    os.dup2(2, 1)
    yazici = cekirdek.Yazici(cikti)

    secenek = argparse.ArgumentParser(description="sysblackbox ROS 2 köprüsü")
    secenek.add_argument("--ayar", help="varsayılanların yerine geçecek yaml dosyası")
    ayar = ayar_modulu.yukle(secenek.parse_args().ayar)

    komutlar = queue.SimpleQueue()
    # Öteki iş parçacıkları (DDS'inkiler dahil) bu engeli devralır; sinyali yalnız bekleyen alır.
    signal.pthread_sigmask(signal.SIG_BLOCK, CIKIS_SINYALLERI)
    threading.Thread(target=sinyal_bekle, args=(komutlar,), daemon=True).start()
    threading.Thread(target=stdin_oku, args=(komutlar,), daemon=True).start()

    ros = None
    try:
        yazici.yaz("surum", sozlesme=cekirdek.SOZLESME, kopru=SURUM)
        try:
            from ros_baglanti import RosBaglanti
        except ImportError as h:
            log(f"ROS yüklenemedi: {h.name}")
            yazici.yaz("hata", kod="ros_yok")
            return 3
        try:
            ros = RosBaglanti()
        except Exception as h:
            log(f"ROS başlatılamadı: {type(h).__name__}")
            yazici.yaz("hata", kod="ros_baslamadi")
            return 4
        yazici.yaz("hazir", **ros.bilgi())
        Kopru(ros, ayar, yazici, komutlar).calis()
        return 0
    except BrokenPipeError:
        return 0  # Pencere kapandı.
    finally:
        if ros:
            ros.kapat()


if __name__ == "__main__":
    sys.exit(main())
