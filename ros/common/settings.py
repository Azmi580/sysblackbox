"""Köprü ayarları: açıklamalı yaml dosyasından, sınırlı boyda ve aralık denetimiyle okunur.

Tek dosya iki köprüye de yeter; yalnız birinin kullandığı ayarlar defaults.yaml'da belirtilir.
"""

import os

import yaml

EN_BUYUK_DOSYA = 64 * 1024
VARSAYILAN_YOL = os.path.join(os.path.dirname(os.path.abspath(__file__)), "defaults.yaml")

# (bölüm, ad): (en az, en çok). defaults.yaml'daki açıklamalarla aynı olmalı.
ARALIKLAR = {
    ("kesif", "aralik_ms"): (500, 30000),
    ("kesif", "kayip_turu"): (2, 20),
    ("kesif", "servis_turu"): (1, 100),
    ("kesif", "surec_tarama_turu"): (1, 100),
    ("kesif", "yineleme_turu"): (1, 1000),
    ("kesif", "dilim_ms"): (1, 50),
    ("kesif", "yoklama_turu"): (1, 100),
    ("kesif", "zaman_asimi_ms"): (50, 5000),
    ("kesif", "es_zamanli"): (1, 32),
    ("kesif", "ad_onbellek_sn"): (1, 3600),
    ("kesif", "takilma_ms"): (3000, 120000),
    ("kesif", "en_cok_dugum"): (10, 2000),
    ("kesif", "en_cok_topic"): (10, 5000),
    ("kesif", "en_cok_kaybolan"): (0, 1000),
    ("olcum", "aralik_ms"): (250, 10000),
    ("olcum", "pencere_ms"): (1000, 60000),
    ("olcum", "en_cok_izlenen"): (1, 8),
    ("olcum", "kuyruk"): (1, 100),
    ("olcum", "birlestirme_ms"): (0, 50),
    ("yas", "negatif_tolerans_ms"): (0, 10000),
    ("yas", "asiri_ms"): (1000, 3600000),
}


def _oku(yol):
    """Bozuk, büyük veya okunamayan dosyada boş sözlük döner."""
    try:
        with open(yol, "rb") as d:
            ham = d.read(EN_BUYUK_DOSYA + 1)
        if len(ham) > EN_BUYUK_DOSYA:
            return {}
        veri = yaml.safe_load(ham)
    except (OSError, ValueError, RecursionError, yaml.YAMLError):
        return {}
    return veri if isinstance(veri, dict) else {}


def yukle(kullanici_yolu=None):
    """`{bölüm: {ad: sayı}}` döner."""
    varsayilan = _oku(VARSAYILAN_YOL)
    kullanici = _oku(kullanici_yolu) if kullanici_yolu else {}
    sonuc = {}
    for (bolum, ad), (az, cok) in ARALIKLAR.items():
        for kaynak in (kullanici, varsayilan):
            b = kaynak.get(bolum)
            deger = b.get(ad) if isinstance(b, dict) else None
            if type(deger) is int and az <= deger <= cok:
                sonuc.setdefault(bolum, {})[ad] = deger
                break
        else:
            raise ValueError(f"defaults.yaml bozuk: {bolum}.{ad}")
    return sonuc
