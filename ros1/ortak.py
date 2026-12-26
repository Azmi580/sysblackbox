"""ROS 2 köprüsüyle ortak saf modülleri (`cekirdek`, `surecler`, `ayar`) içe aktarılabilir yapar.

Yol kuralı: bu klasörün yanında `ros` klasörü durur; hem kaynakta hem kurulu pakette. Başka yere bakılmaz.
Ortak modüllerden yalnız Python 3.8'de çalışan parçalar kullanılır.
"""

import os
import sys

BURASI = os.path.dirname(os.path.realpath(__file__))
ORTAK = os.path.join(os.path.dirname(BURASI), "ros")

if not os.path.isfile(os.path.join(ORTAK, "cekirdek.py")):
    raise ImportError("ros1 klasörünün yanında ros klasörü yok", name="cekirdek")
if ORTAK not in sys.path:
    sys.path.insert(1, ORTAK)

import ayar  # noqa: E402

ayar.VARSAYILAN_YOL = os.path.join(BURASI, "varsayilan.yaml")
# ros1/varsayilan.yaml'daki açıklamalarla aynı olmalı.
ayar.ARALIKLAR = {
    ("kesif", "aralik_ms"): (500, 30000),
    ("kesif", "kayip_turu"): (2, 20),
    ("kesif", "yoklama_turu"): (1, 100),
    ("kesif", "yineleme_turu"): (1, 1000),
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
    ("yas", "negatif_tolerans_ms"): (0, 10000),
    ("yas", "asiri_ms"): (1000, 3600000),
}
