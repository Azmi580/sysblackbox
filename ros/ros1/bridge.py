"""ROS 1 köprüsü: roscore'u ve node'ları izler, her satırda bir JSON yazar.

Biçim ve ROS 1'e özgü farklar: ../PROTOCOL.md
Yalnız izleme: yayın yapmaz, servis çağırmaz, parametre yazmaz.
"""

import os
import queue
import sys
import threading
import time

sys.path.insert(1, os.path.dirname(os.path.dirname(os.path.realpath(__file__))))  # `common` için

from common import core, runtime  # noqa: E402
from common.processes import Eslesme, SurecTablosu  # noqa: E402
from common.runtime import log  # noqa: E402

import stamp  # noqa: E402

EN_COK_TIP = 10


class Izlenen:
    """İzlenmesi istenen bir topic. Mesajlar rospy'nin iş parçacıklarından gelir."""

    def __init__(self, ayar):
        y = ayar["yas"]
        self._istatistik = core.Istatistik(
            ayar["olcum"]["pencere_ms"], y["negatif_tolerans_ms"], y["asiri_ms"])
        self._pencere_ns = ayar["olcum"]["pencere_ms"] * 10**6
        self._kilit = threading.Lock()
        self._turler = {}  # (tür, md5): [damgalı mı, son varış]
        self.abone = False
        self.hata = None
        self.kayit_turu = 0

    def geldi(self, mesaj):
        varis = time.time_ns()
        baslik = mesaj._connection_header
        anahtar = (baslik.get("type"), baslik.get("md5sum"))
        with self._kilit:
            t = self._turler.get(anahtar)
            if t is None:
                if len(self._turler) >= EN_COK_TIP:
                    self._turler.clear()
                t = self._turler[anahtar] = [
                    stamp.damgali_mi(anahtar[0], baslik.get("message_definition")), varis]
            t[1] = varis
            self._istatistik.ekle(varis, len(mesaj._buff), stamp.damga_coz(mesaj._buff) if t[0] else None)

    def sifirla(self):
        with self._kilit:
            self._istatistik.sifirla()

    def ozet(self, an):
        """`(ölçüm, son penceredeki türler)`; en son gelen tür başta."""
        with self._kilit:
            turler = sorted((-son, tip) for (tip, _), (_, son) in self._turler.items()
                            if tip and an - son <= self._pencere_ns)
            return self._istatistik.ozet(an), list(dict.fromkeys(tip for _, tip in turler))


class Kopru(runtime.TemelKopru):
    def __init__(self, ros, ayar, yazici, olaylar):
        from discovery import Kesif

        super().__init__(ayar, yazici)
        self.ros = ros
        self.olaylar = olaylar
        self.tablo = SurecTablosu()
        self.kayitlar = {}  # tam ad: nodes.Kayit
        self.topicler = {}
        self.anlik = None
        self.anlik_zamani = 0.0
        self.kesif = Kesif(ros, ayar["kesif"], self.tablo, lambda: dict(self.izlenen),
                           lambda a: olaylar.put(("kesif", a)), log)

    # --- Ana döngü ---

    def calis(self):
        """Çıkış kodunu döner."""
        aralik = self.ayar["olcum"]["aralik_ms"] / 1000
        self.kesif.start()
        sonraki = time.monotonic() + aralik
        while True:
            if self.ros.kapatildi():
                log("köprünün node'u dışarıdan kapatıldı")
                self.yazici.yaz("hata", kod="ros_baslamadi")
                return runtime.ROS_BASLAMADI
            if time.monotonic() >= sonraki:
                self.olcum_yaz()
                sonraki = max(sonraki + aralik, time.monotonic())
            try:
                tur, veri = self.olaylar.get(timeout=max(0.0, sonraki - time.monotonic()))
            except queue.Empty:
                continue
            if tur == "cik":
                return 0
            self.olay_isle(tur, veri)

    def olay_isle(self, tur, veri):
        if tur == "kesif":
            self.kesif_isle(veri)
            self.kesif.alindi()
        else:
            self.komut_isle(tur, veri)

    # --- Komutlar ---

    def yeni_izlenen(self):
        return Izlenen(self.ayar)

    def izleme_basladi(self, _topic):
        self.kesif.uyandir()

    def izleme_bitti(self, _izlenen):
        self.kesif.uyandir()

    # --- Keşif sonucu ---

    def kesif_isle(self, a):
        self.anlik, self.anlik_zamani = a, time.monotonic()
        self.tur_no += 1
        self.kayiplari_yaz(a.yasayan)
        self.kayitlar.update(a.kayitlar)
        self.kayitlar = {ad: k for ad, k in self.kayitlar.items() if ad in self.takip.kayitlar}

        # roscore ölen node'ların kayıtlarını silmez; onlar sayılmaz.
        canli = {ad for ad, k in self.takip.kayitlar.items() if k["durum"] != "kayboldu"}
        self.dugum_sayisi = len(canli)
        yayin, abone, servis = ({ad: d & canli for ad, d in uclar.items() if d & canli}
                                for uclar in (a.yayin, a.abone, a.servis))
        abone_disi = {ad: d - {self.ros.ad} for ad, d in abone.items()}
        self.topicler = {
            ad: {"tip": a.tipler.get(ad), "yayinci": len(yayin.get(ad, ())), "abone": len(abone_disi.get(ad, ()))}
            for ad in sorted(set(yayin) | {x for x, d in abone_disi.items() if d})}
        self.dugumleri_yaz(yayin, abone, servis, a)
        self.topicleri_yaz()

    def surec_durumu(self, k):
        if not k or not k.eslesme.pid:
            return None
        return "calisiyor" if self.tablo.yasiyor(k.eslesme.pid, k.baslangic) else "bitti"

    # --- Çıktı ---

    def dugumleri_yaz(self, yayin, abone, servis, a):
        def tersle(uclar):
            sonuc = {}
            for ad in sorted(uclar):
                for d in uclar[ad]:
                    sonuc.setdefault(d, []).append(ad)
            return sonuc

        def adlari(liste):
            return [core.temiz_ad(x) for x in liste[:core.EN_COK_BAGLANTI]]

        yayin, abone, servis = tersle(yayin), tersle(abone), tersle(servis)
        surecte = {}
        for ad, t in self.takip.kayitlar.items():
            pid = self.kayitlar[ad].eslesme.pid if ad in self.kayitlar else None
            if pid and t["durum"] != "kayboldu":
                surecte[pid] = surecte.get(pid, 0) + 1
        ogeler = []
        for tam, t in sorted(self.takip.kayitlar.items()):
            k = self.kayitlar.get(tam)
            e = k.eslesme if k else Eslesme()
            uzay, _, ad = tam.rpartition("/")
            listeler = [x.get(tam, []) for x in (yayin, abone, servis)]
            ogeler.append({
                "ad": core.temiz_ad(ad),
                "uzay": core.temiz_ad(uzay or "/"),
                "gizli": core.gizli_mi(tam),
                "kendi": tam == self.ros.ad,
                "durum": t["durum"],
                "gorunme_ms": t["gorunme_ms"],
                "kaybolma_ms": t["kaybolma_ms"],
                "geri_gelme": t["geri_gelme"],
                "ayni_adli": int(t["durum"] == "var"),
                "yayinlar": adlari(listeler[0]),
                "abonelikler": adlari(listeler[1]),
                "servisler": adlari(listeler[2]),
                "kirpilan": sum(max(0, len(x) - core.EN_COK_BAGLANTI) for x in listeler),
                "pid": e.pid,
                "surec_baslangic": k.baslangic if e.pid else None,
                "kesinlik": e.kesinlik,
                "kanit": list(e.kanit),
                "aday_pidler": [],
                "surec": self.surec_durumu(k),
                "surecteki_node": surecte.get(e.pid, 0) if e.pid else None,
                "makine": e.makine,
                "sim_saati": a.sim_saati,
            })
        self.liste_yaz("dugumler", ogeler, max(0, a.toplam_dugum - self.ayar["kesif"]["en_cok_dugum"]))

    def topicleri_yaz(self):
        sinir = self.ayar["kesif"]["en_cok_topic"]
        ogeler = [{
            "ad": core.temiz_ad(ad),
            "gizli": core.gizli_mi(ad),
            "tipler": [core.temiz_ad(t["tip"])] if t["tip"] not in (None, "*") else [],
            "yayinci_sayisi": t["yayinci"],
            "abone_sayisi": t["abone"],
            "yayin_qos": [],  # ROS 1'de QoS yoktur.
            "abone_qos": [],
            "qos_uyumsuz": False,
            "izleniyor": ad in self.izlenen,
        } for ad, t in list(self.topicler.items())[:sinir]]
        self.liste_yaz("topicler", ogeler, max(0, len(self.topicler) - sinir))

    def izleme_durumu(self, topic, i, ozet):
        if i.hata:
            return i.hata
        sessizlik = ozet["sessizlik_ms"]
        akiyor = sessizlik is not None and sessizlik < self.ayar["olcum"]["pencere_ms"]
        # roscore kapansa da kurulmuş bağlantılardan mesaj gelmeye devam eder.
        if not akiyor and not self.topicler.get(topic, {}).get("yayinci"):
            return "yayinci_yok"
        if not i.abone:
            return "bekliyor"
        return "olculuyor" if ozet["mesaj_sayisi"] else "mesaj_yok"

    def olcum_yaz(self):
        if self.saat_atladi():
            for i in self.izlenen.values():
                i.sifirla()

        an = time.time_ns()
        sim = self.anlik.sim_saati if self.anlik else None
        clock = self.topicler.get("/clock", {}).get("yayinci", 0)
        if self.izlenen:
            liste = []
            for topic, i in self.izlenen.items():
                ozet, turler = i.ozet(an)
                if ozet["yas_durumu"] == "saat_uyumsuz" and (clock or sim):
                    ozet["yas_durumu"] = "sim_saati"
                tip = turler[0] if turler else self.topicler.get(topic, {}).get("tip")
                liste.append({
                    "topic": topic,
                    "tip": core.temiz_ad(tip) if tip and tip != "*" else None,
                    "durum": self.izleme_durumu(topic, i, ozet),
                    "birden_cok_tip": len(turler) > 1,
                    **ozet,
                })
            self.yazici.yaz("olcum", zaman_ms=an // 10**6,
                            pencere_ms=self.ayar["olcum"]["pencere_ms"], topicler=liste)
        # Keşif takıldıysa (ör. roscore donduysa) son bilinen "var" bilgisine güvenilmez.
        taze = time.monotonic() - self.anlik_zamani < self.ayar["kesif"]["takilma_ms"] / 1000 \
            + self.ayar["kesif"]["aralik_ms"] / 1000
        self.yazici.yaz("durum", zaman_ms=an // 10**6, **self.yuk(),
                        kesif_ms=self.anlik.sure_ms if self.anlik else None, dugum_sayisi=self.dugum_sayisi,
                        topic_sayisi=len(self.topicler), izlenen_sayisi=len(self.izlenen),
                        clock_yayinci=clock, roscore=bool(self.anlik and self.anlik.roscore and taze),
                        sim_saati=sim)


def calistir(yazici, ayar):
    olaylar = queue.SimpleQueue()
    runtime.dinlemeye_basla(olaylar)

    yazici.yaz("surum", sozlesme=core.SOZLESME, kopru=runtime.SURUM)
    try:
        from connection import Ros1Baglanti
    except ImportError as h:
        log("ROS yüklenemedi: {}".format(h.name))
        yazici.yaz("hata", kod="ros_yok")
        return runtime.ROS_YOK
    try:
        ros = Ros1Baglanti(ayar["kesif"]["zaman_asimi_ms"] / 1000, ayar["kesif"]["ad_onbellek_sn"])
    except Exception as h:
        log("ROS başlatılamadı: " + type(h).__name__)
        yazici.yaz("hata", kod="ros_baslamadi")
        return runtime.ROS_BASLAMADI
    yazici.yaz("hazir", **ros.bilgi())
    try:
        return Kopru(ros, ayar, yazici, olaylar).calis()
    finally:
        threading.Thread(target=runtime.kapanisi_sinirla, daemon=True).start()
        ros.kapat()


def main():
    yazici, ayar = runtime.hazirla("sysblackbox ROS 1 köprüsü")
    try:
        kod = calistir(yazici, ayar)
    except BrokenPipeError:
        kod = 0  # Pencere kapandı.
    sys.stderr.flush()
    os._exit(kod)  # rospy'nin ve bekleyen isteklerin iş parçacıkları çıkışı geciktirmesin.


if __name__ == "__main__":
    main()
