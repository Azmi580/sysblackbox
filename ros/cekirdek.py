"""Köprünün ROS gerektirmeyen kısmı: komut okuma, satır yazma, istatistik, node takibi."""

import json
import math
import os
import re
import struct
from collections import deque

SOZLESME = 1
EN_UZUN_SATIR = 256 * 1024
EN_UZUN_KOMUT = 4096
EN_UZUN_AD = 256
EN_COK_BAGLANTI = 200

_TOPIC = re.compile(r"(?:/[A-Za-z_][A-Za-z0-9_]*)+")
_TIP = re.compile(r"([a-z][a-z0-9_]*)/msg/[A-Za-z][A-Za-z0-9_]*")
_YABANCI = re.compile(r"[^A-Za-z0-9_/~.]")


def temiz_ad(ad):
    """Ağdan gelen ad güvenilmezdir: ROS adında olamayacak karakterler `?` olur, boyu sınırlanır."""
    return _YABANCI.sub("?", ad[:EN_UZUN_AD])


def gizli_mi(ad):
    """ROS kuralı: herhangi bir parçası `_` ile başlayan ad gizlidir."""
    return any(p.startswith("_") for p in ad.split("/"))


def tam_ad(ad, uzay):
    return uzay.rstrip("/") + "/" + ad


def tip_paketi(tip):
    """Geçerli bir mesaj türüyse paket adı, değilse None. Ağdan gelen türü yüklemeden önce denetlenir."""
    m = _TIP.fullmatch(tip)
    return m.group(1) if m else None


def komut_coz(satir):
    """`(komut, topic)` döner; geçersizse ValueError(hata kodu)."""
    try:
        veri = json.loads(satir)
    except (ValueError, RecursionError):
        raise ValueError("bozuk_json") from None
    if not isinstance(veri, dict) or veri.get("komut") not in ("izle", "birak"):
        raise ValueError("bilinmeyen_komut")
    topic = veri.get("topic")
    if not isinstance(topic, str) or len(topic) > EN_UZUN_AD or not _TOPIC.fullmatch(topic):
        raise ValueError("gecersiz_topic")
    return veri["komut"], topic


class SatirAyirici:
    """Bayt akışını satırlara böler. Çok uzun satır biriktirilmez, yerine None verilir."""

    def __init__(self):
        self._tampon = b""
        self._atla = False

    def ekle(self, veri):
        *satirlar, self._tampon = (self._tampon + veri).split(b"\n")
        sonuc = []
        for s in satirlar:
            if self._atla or len(s) > EN_UZUN_KOMUT:
                self._atla = False
                sonuc.append(None)
            elif s.strip():
                sonuc.append(s)
        if len(self._tampon) > EN_UZUN_KOMUT:
            self._tampon = b""
            self._atla = True
        return sonuc


def json_satiri(veri):
    return json.dumps(veri, separators=(",", ":"), allow_nan=False).encode("ascii") + b"\n"


def parcala(ust, alan, ogeler, sinir=EN_UZUN_SATIR):
    """Listeyi, her biri sınırın altında kalan JSON satırlarına böler."""
    pay = len(json_satiri({**ust, "parca": 10**6, "parca_sayisi": 10**6, alan: []}))
    parcalar, simdiki, boy = [], [], pay
    for o in ogeler:
        metin = json.dumps(o, separators=(",", ":"), allow_nan=False)
        if pay + len(metin) + 1 > sinir:
            continue  # Tek başına sığmayan öğe; ad ve liste sınırları yüzünden beklenmez.
        if boy + len(metin) + 1 > sinir:
            parcalar.append(simdiki)
            simdiki, boy = [], pay
        simdiki.append(metin)
        boy += len(metin) + 1
    parcalar.append(simdiki)
    satirlar = []
    for i, p in enumerate(parcalar, 1):
        bas = json.dumps({**ust, "parca": i, "parca_sayisi": len(parcalar)}, separators=(",", ":"))
        satirlar.append(f'{bas[:-1]},"{alan}":[{",".join(p)}]}}\n'.encode("ascii"))
    return satirlar


class Yazici:
    """Sözleşme satırlarını verilen dosya tanıtıcısına yazar."""

    def __init__(self, fd):
        self._fd = fd

    def ham(self, satir):
        if len(satir) > EN_UZUN_SATIR:
            raise ValueError("satır sınırı aşıldı")
        gorunum = memoryview(satir)
        while gorunum:
            gorunum = gorunum[os.write(self._fd, gorunum):]

    def yaz(self, tur, **alanlar):
        self.ham(json_satiri({"tur": tur, **alanlar}))


def damga_coz(ham):
    """CDR mesajın başındaki `sec, nanosec` alanını nanosaniye olarak verir; okunamazsa None."""
    if len(ham) < 12 or ham[0] != 0:
        return None
    # İkinci baytın son biti bayt sırasını söyler: 1 küçük uçlu, 0 büyük uçlu.
    sn, ns = struct.unpack_from("<iI" if ham[1] & 1 else ">iI", ham, 4)
    return sn * 10**9 + ns if ns < 10**9 else None


class Istatistik:
    """Bir topic'in kayan pencere ölçümü. Zamanlar nanosaniyedir; mesaj içeriği tutulmaz."""

    def __init__(self, pencere_ms, negatif_tolerans_ms, asiri_ms):
        self._pencere = pencere_ms * 10**6
        self._negatif = -negatif_tolerans_ms * 10**6
        self._asiri = asiri_ms * 10**6
        self.toplam = 0
        self.sifirla()

    def sifirla(self):
        """Pencereyi boşaltır; saat değişince eski zamanlar yeni zamanlarla karışmasın diye."""
        self._kayit = deque()  # (varış, boyut, yaş veya None)
        self._son_aralik = None
        self._damga_durumu = None

    def ekle(self, varis, boyut, damga=None):
        """`damga`: None = başlıksız tür, 0 = damga doldurulmamış."""
        if self._kayit:
            aralik = varis - self._kayit[-1][0]
            if aralik < 0:
                self.sifirla()
            else:
                self._son_aralik = aralik
        self.toplam += 1
        yas = None
        if damga is None:
            self._damga_durumu = "baslik_yok"
        elif damga == 0:
            self._damga_durumu = "damga_bos"
        else:
            yas = varis - damga
            if self._negatif <= yas <= self._asiri:
                self._damga_durumu = "tamam"
            else:
                self._damga_durumu, yas = "saat_uyumsuz", None
        self._kayit.append((varis, boyut, yas))
        self._buda(varis)

    def _buda(self, simdi):
        # Pencereden eski son kayıt tutulur: pencereye taşan boşluk ve seyrek topic'ler böyle ölçülür.
        sinir = simdi - self._pencere
        while len(self._kayit) > 1 and self._kayit[1][0] <= sinir:
            self._kayit.popleft()

    def ozet(self, simdi):
        self._buda(simdi)
        k = self._kayit
        s = dict.fromkeys(("hz", "sapma_ms", "en_uzun_bosluk_ms", "sessizlik_ms", "bayt_sn",
                           "yas_ms", "yas_en_cok_ms", "yas_durumu"))
        s["mesaj_sayisi"] = self.toplam
        if not k:
            return s
        s["yas_durumu"] = self._damga_durumu
        sessizlik = max(0, simdi - k[-1][0])
        s["sessizlik_ms"] = round(sessizlik / 1e6, 1)
        zamanlar = [z for z, _, _ in k]
        araliklar = [b - a for a, b in zip(zamanlar, zamanlar[1:])]
        if araliklar:
            ort = sum(araliklar) / len(araliklar)
            sure = zamanlar[-1] - zamanlar[0]
            if sessizlik > 2 * ort:
                sure += sessizlik  # Yayın durduysa hız eski değerde donup kalmasın.
            if sure > 0:
                s["hz"] = round(len(araliklar) * 1e9 / sure, 2)
                s["bayt_sn"] = round(sum(b for _, b, _ in list(k)[1:]) * 1e9 / sure)
            if len(araliklar) > 1:
                kare = sum((a - ort) ** 2 for a in araliklar) / len(araliklar)
                s["sapma_ms"] = round(math.sqrt(kare) / 1e6, 2)
            s["en_uzun_bosluk_ms"] = round(max(max(araliklar), sessizlik) / 1e6, 1)
        elif self._son_aralik is not None:
            s["en_uzun_bosluk_ms"] = round(max(self._son_aralik, sessizlik) / 1e6, 1)
            hiz = 1e9 / self._son_aralik if 0 < self._son_aralik and sessizlik <= 2 * self._son_aralik else 0
            s["hz"] = round(hiz, 2)
            s["bayt_sn"] = round(hiz * k[-1][1])
        yaslar = [y for _, _, y in k if y is not None]
        if yaslar:
            s["yas_ms"] = round(sum(yaslar) / len(yaslar) / 1e6, 2)
            s["yas_en_cok_ms"] = round(max(yaslar) / 1e6, 2)
        return s


class DugumTakip:
    """Node'ların görünme ve kaybolma zamanı. Keşif gecikmesi kaybolma sayılmaz: birkaç tur beklenir."""

    def __init__(self, kayip_turu, en_cok_kaybolan):
        self._kayip_turu = kayip_turu
        self._en_cok_kaybolan = en_cok_kaybolan
        self.kayitlar = {}

    def guncelle(self, adlar, zaman_ms):
        """Bu turda görülen tam adları işler; bu turda kaybolduğu kesinleşenleri döner: `[(ad, kaybolma_ms)]`.

        Kaybolan kayıt sınır yüzünden hemen silinmiş olabilir; zaman bu yüzden birlikte verilir.
        """
        kaybolan = []
        for ad in adlar:
            k = self.kayitlar.get(ad)
            if k is None:
                k = self.kayitlar[ad] = {"gorunme_ms": zaman_ms, "geri_gelme": 0}
            elif k["durum"] == "kayboldu":
                k["gorunme_ms"] = zaman_ms
                k["geri_gelme"] += 1
            k.update(durum="var", son_gorulme_ms=zaman_ms, kaybolma_ms=None, eksik=0)
        for ad, k in self.kayitlar.items():
            if ad in adlar or k["durum"] == "kayboldu":
                continue
            k["eksik"] += 1
            k["durum"] = "bekliyor"
            if k["eksik"] >= self._kayip_turu:
                k["durum"] = "kayboldu"
                k["kaybolma_ms"] = k["son_gorulme_ms"]
                kaybolan.append((ad, k["kaybolma_ms"]))
        eski = sorted((a for a, k in self.kayitlar.items() if k["durum"] == "kayboldu"),
                      key=lambda a: self.kayitlar[a]["kaybolma_ms"])
        for ad in eski[:max(0, len(eski) - self._en_cok_kaybolan)]:
            del self.kayitlar[ad]
        return kaybolan
