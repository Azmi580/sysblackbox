"""Canlı deneme: her senaryo kendi roscore'unu ayrı portta açar, yalnız kendi süreçlerini kapatır.

ROS 1 Noetic ister. Senaryolar: `test_live.py Canli.test_...`
"""

import json
import os
import re
import shutil
import signal
import subprocess
import sys
import tempfile
import threading
import time
import unittest

BURASI = os.path.dirname(os.path.abspath(__file__))
SOZLESME = os.path.join(BURASI, "..", "..", "PROTOCOL.md")
FAZLA_ALANLAR = {"durum": {"roscore", "sim_saati"}}  # PROTOCOL.md, ROS 1 farkları


def sozlesme_alanlari():
    """PROTOCOL.md'deki örnek satırlardan `{tur: alanlar}`; liste öğeleri `tur[]` adıyla."""
    alanlar = {}
    with open(SOZLESME, encoding="utf-8") as d:
        for satir in re.findall(r'^\{"tur".*\}$', d.read(), re.M):
            topla(json.loads(satir), alanlar)
    return alanlar


def topla(v, alanlar):
    alanlar.setdefault(v["tur"], set()).update(v)
    for deger in v.values():
        if isinstance(deger, list) and deger and isinstance(deger[0], dict):
            for o in deger:
                alanlar.setdefault(v["tur"] + "[]", set()).update(o)


class Canli(unittest.TestCase):
    def setUp(self):
        port = {"test_olcum": 11511, "test_roscore_kesintisi": 11521, "test_sim": 11531}[self._testMethodName]
        self.log = tempfile.mkdtemp()
        self.addCleanup(shutil.rmtree, self.log, True)
        self.port = port
        self.ortam = dict(os.environ, ROS_MASTER_URI="http://localhost:{}".format(port), ROS_LOG_DIR=self.log,
                          ROS_HOME=self.log, PYTHONDONTWRITEBYTECODE="1", PYTHONUNBUFFERED="1")
        self.satirlar, self.bozuk, self.stderr = [], [], []
        self.addCleanup(self.sozlesmeyi_denetle)

    # --- Süreçler ---

    def ac(self, komut, **k):
        k.setdefault("stdin", subprocess.DEVNULL)
        k.setdefault("stdout", subprocess.DEVNULL)
        k.setdefault("stderr", subprocess.DEVNULL)
        p = subprocess.Popen(komut, env=self.ortam, **k)
        self.addCleanup(self.oldur, p)
        return p

    @staticmethod
    def oldur(p):
        if p.poll() is None:
            p.kill()
        p.wait()

    def roscore(self):
        # roscore yerine doğrudan rosmaster: tek süreç, kapatması kesin.
        return self.ac(["rosmaster", "--core", "-p", str(self.port)])

    def yayinci(self, tur, ad):
        return self.ac([sys.executable, os.path.join(BURASI, "..", "helpers", "publisher_ros1.py"), tur, ad])

    def kopru_ac(self):
        self.kopru = self.ac([os.path.join(BURASI, "..", "..", "start.sh")], stdin=subprocess.PIPE,
                             stdout=subprocess.PIPE, stderr=subprocess.PIPE)
        threading.Thread(target=self.oku, daemon=True).start()
        threading.Thread(target=lambda: self.stderr.extend(self.kopru.stderr), daemon=True).start()

    def oku(self):
        for ham in self.kopru.stdout:
            try:
                self.satirlar.append((time.monotonic(), json.loads(ham.decode("ascii"))))
            except ValueError:
                self.bozuk.append(ham)

    def ros(self, *komut):
        return subprocess.run(komut, env=self.ortam, stdout=subprocess.PIPE, stderr=subprocess.STDOUT,
                              universal_newlines=True, timeout=15).stdout

    # --- Satırlar ---

    def komut(self, komut, topic):
        self.kopru.stdin.write(json.dumps({"komut": komut, "topic": topic}).encode() + b"\n")
        self.kopru.stdin.flush()

    def bekle(self, tur, kosul, sure=15, sonra=0.0):
        son = time.monotonic() + sure
        while time.monotonic() < son:
            for an, v in list(self.satirlar):
                if an >= sonra and v["tur"] == tur and kosul(v):
                    return v
            time.sleep(0.05)
        ornek = [v for _, v in self.satirlar if v["tur"] == tur][-1:]
        self.fail("beklenen '{}' satırı gelmedi; sonuncusu: {}\nstderr: {}".format(
            tur, json.dumps(ornek)[:3000], b"".join(self.stderr)[-2000:]))

    def oge(self, tur, liste, anahtar, ad, kosul, **k):
        def bul(v):
            return next((x for x in v[liste] if x[anahtar] == ad and kosul(x)), None)
        return bul(self.bekle(tur, bul, **k))

    def dugum(self, ad, kosul=lambda _d: True, **k):
        return self.oge("dugumler", "dugumler", "ad", ad, kosul, **k)

    def olcum(self, topic, kosul=lambda _t: True, **k):
        return self.oge("olcum", "topicler", "topic", topic, kosul, **k)

    def cpu(self, sure):
        t0 = time.monotonic()
        time.sleep(sure)
        d = [v["cpu_yuzde"] for an, v in list(self.satirlar) if an >= t0 and v["tur"] == "durum"]
        return round(sum(d) / len(d), 1)

    def sozlesmeyi_denetle(self):
        self.assertEqual(self.bozuk, [])
        self.assertEqual(self.satirlar[0][1]["tur"], "surum")
        beklenen, gelen = sozlesme_alanlari(), {}
        for _, v in self.satirlar:
            topla(v, gelen)
        for tur, alanlar in gelen.items():
            self.assertEqual(alanlar - FAZLA_ALANLAR.get(tur, set()), beklenen[tur], tur)
        hepsi = json.dumps([v for _, v in self.satirlar]) + repr(self.stderr)
        self.assertNotIn("gizli_icerik", hepsi)
        self.assertNotIn(BURASI, hepsi)

    # --- Senaryolar ---

    def test_olcum(self):
        self.roscore()
        sabit = self.yayinci("sabit", "sabit")
        yavas = self.yayinci("yavaslayan", "yavaslayan")
        self.yayinci("hizli", "hizli")
        self.kopru_ac()
        self.assertEqual(self.bekle("hazir", bool)["ros"], "noetic")

        d = self.dugum("sabit", lambda d: d["pid"] and "/deneme/nokta" in d["yayinlar"])
        self.assertEqual((d["uzay"], d["pid"], d["kesinlik"], d["kanit"], d["surec"], d["makine"]),
                         ("/", sabit.pid, "kesin", ["xmlrpc", "port"], "calisiyor", "bu"))
        self.assertIn("/sabit/get_loggers", d["servisler"])
        bos = self.cpu(3)

        for t in ("nokta", "ileri", "metin", "yavas", "yok"):
            self.komut("izle", "/deneme/" + t)
        for ham in (b"bozuk\n", b'{"komut":"yayinla","topic":"/x"}\n', b"x" * 9000 + b"\n"):
            self.kopru.stdin.write(ham)
        self.komut("birak", "/izlenmeyen")
        for neden in ("bozuk_json", "bilinmeyen_komut", "satir_cok_uzun", "izlenmiyor"):
            self.bekle("cevap", lambda v, n=neden: v["neden"] == n)
        hizli_donem = self.olcum("/deneme/yavas", lambda t: (t["hz"] or 0) > 16)
        yavas_donem = self.olcum("/deneme/yavas", lambda t: t["hz"] and t["hz"] < 5, sure=25)
        self.assertGreater(yavas_donem["en_uzun_bosluk_ms"], 200)

        az = self.cpu(3)
        nokta = self.olcum("/deneme/nokta", sonra=time.monotonic() - 1.5)
        self.assertAlmostEqual(nokta["hz"], 10, delta=0.5)
        self.assertEqual((nokta["durum"], nokta["yas_durumu"], nokta["tip"]),
                         ("olculuyor", "tamam", "geometry_msgs/PointStamped"))
        self.assertLess(nokta["yas_ms"], 50)
        # Header (seq 4, damga 8, uzunluk 4 + 12 karakter) + 3 float64 = 52 bayt
        self.assertAlmostEqual(nokta["bayt_sn"], 520, delta=30)
        self.assertEqual(self.olcum("/deneme/ileri", lambda t: t["mesaj_sayisi"])["yas_durumu"], "saat_uyumsuz")
        self.assertEqual(self.olcum("/deneme/metin", lambda t: t["mesaj_sayisi"])["yas_durumu"], "baslik_yok")
        self.assertEqual(self.olcum("/deneme/yok")["durum"], "yayinci_yok")

        # Köprünün node'u: yayın ve servis yok, yalnız istenen abonelikler
        kendi = self.dugum("sysblackbox_kopru_{}".format(self.kopru.pid), lambda d: len(d["abonelikler"]) == 5)
        self.assertTrue(kendi["kendi"])
        self.assertEqual((kendi["yayinlar"], kendi["servisler"], kendi["pid"]), ([], [], self.kopru.pid))
        bilgi = self.ros("rosnode", "info", "/" + kendi["ad"])
        self.assertIn("Publications: None", bilgi)
        self.assertIn("Services: None", bilgi)
        self.assertEqual([a for a in os.listdir(self.log) if "sysblackbox" in a], [])
        self.oge("topicler", "topicler", "ad", "/deneme/nokta",
                 lambda t: (t["yayinci_sayisi"], t["abone_sayisi"], t["izleniyor"]) == (1, 0, True))

        self.komut("izle", "/deneme/hizli")
        self.olcum("/deneme/hizli", lambda t: (t["hz"] or 0) > 400)
        cok = self.cpu(3)
        hizli = self.olcum("/deneme/hizli", sonra=time.monotonic() - 1.5)

        # Öldürülen node: roscore onu listede tutar, köprü fark eder
        self.komut("birak", "/deneme/nokta")
        yavas.kill()
        yavas.wait()
        t0 = time.monotonic()
        self.dugum("yavaslayan", lambda d: d["surec"] == "bitti" and d["pid"] == yavas.pid)
        bitti = time.monotonic() - t0
        self.bekle("kayboldu", lambda v: v["dugum"] == "/yavaslayan")
        kayip = time.monotonic() - t0
        self.assertIn("/yavaslayan", self.ros("rosnode", "list"))
        self.olcum("/deneme/yavas", lambda t: t["durum"] == "yayinci_yok")
        yeni = self.yayinci("yavaslayan", "yavaslayan")
        self.dugum("yavaslayan", lambda d: d["geri_gelme"] == 1 and d["pid"] == yeni.pid)
        self.olcum("/deneme/yavas", lambda t: (t["hz"] or 0) > 16, sonra=time.monotonic())

        self.kopru.stdin.close()
        t0 = time.monotonic()
        self.assertEqual(self.kopru.wait(5), 0)
        cikis = time.monotonic() - t0
        self.assertNotIn("sysblackbox", self.ros("rosnode", "list"))
        durum = self.bekle("durum", lambda v: v["izlenen_sayisi"] == 5)
        print("\nölçüm: nokta {hz} Hz, sapma {sapma_ms} ms, boşluk {en_uzun_bosluk_ms} ms, yaş {yas_ms} ms, "
              "{bayt_sn} bayt/sn".format(**nokta))
        print("yavaşlayan {} -> {} Hz (boşluk {} ms); hızlı {} Hz; ölüm {:.1f} sn'de 'bitti', {:.1f} sn'de "
              "'kayboldu'".format(hizli_donem["hz"], yavas_donem["hz"], yavas_donem["en_uzun_bosluk_ms"],
                                  hizli["hz"], bitti, kayip))
        print("köprü CPU: aboneliksiz %{}, 4 topic %{}, +500 Hz %{}; RAM {} MB; keşif {} ms; çıkış {:.2f} sn".format(
            bos, az, cok, durum["rss_bayt"] // 10**6, durum["kesif_ms"], cikis))

    def test_roscore_kesintisi(self):
        # roscore yokken açılır, komut kabul eder
        self.kopru_ac()
        self.komut("izle", "/deneme/nokta")
        self.bekle("durum", lambda v: not v["roscore"] and v["izlenen_sayisi"] == 1)
        self.assertEqual(self.olcum("/deneme/nokta")["durum"], "yayinci_yok")

        core = self.roscore()
        self.yayinci("sabit", "ilk")
        self.bekle("durum", lambda v: v["roscore"])
        self.olcum("/deneme/nokta", lambda t: t["durum"] == "olculuyor" and (t["hz"] or 0) > 9)

        # roscore donar: köprü ölçmeye ve yazmaya devam eder
        core.send_signal(signal.SIGSTOP)
        t0 = time.monotonic()
        self.bekle("durum", lambda v: not v["roscore"], sonra=t0)
        core.send_signal(signal.SIGCONT)
        self.bekle("durum", lambda v: v["roscore"], sonra=time.monotonic() + 1)

        # roscore ölür: bağlantılar sürer, node kayıp sayılmaz
        core.kill()
        core.wait()
        t0 = time.monotonic()
        self.bekle("durum", lambda v: not v["roscore"], sonra=t0)
        fark = time.monotonic() - t0
        time.sleep(8)
        kesik = self.olcum("/deneme/nokta", sonra=time.monotonic() - 1.5)
        self.assertEqual(kesik["durum"], "olculuyor")
        self.assertAlmostEqual(kesik["hz"], 10, delta=0.5)
        self.assertFalse([v for _, v in self.satirlar if v["tur"] == "kayboldu"])

        # Yeni roscore eski node'u tanımaz; yeni gelen node yeni komut gerekmeden ölçülür
        self.roscore()
        self.yayinci("sabit", "ikinci")
        t0 = time.monotonic()
        self.bekle("durum", lambda v: v["roscore"], sonra=t0)
        self.dugum("ikinci", lambda d: d["pid"])
        self.bekle("kayboldu", lambda v: v["dugum"] == "/ilk")
        iki = self.olcum("/deneme/nokta", lambda t: (t["hz"] or 0) > 19, sonra=t0)  # Eski bağlantı + yeni yayıncı
        self.kopru.send_signal(signal.SIGTERM)
        self.assertEqual(self.kopru.wait(5), 0)
        print("\nkesinti: roscore kaybı {:.1f} sn'de bildirildi, kesintide {} Hz, dönünce iki yayıncıdan {} Hz".format(
            fark, kesik["hz"], iki["hz"]))

    def test_sim(self):
        self.roscore()
        time.sleep(1.5)
        self.ros("rosparam", "set", "/use_sim_time", "true")
        self.ros("rosparam", "set", "/enable_statistics", "true")
        self.yayinci("saat", "saat")
        self.kopru_ac()
        self.komut("izle", "/deneme/nokta")
        # /clock topic'ten sonra keşfedilebilir; o ana kadar yaş "saat_uyumsuz" görünür.
        self.bekle("durum", lambda v: v["sim_saati"] is True and v["clock_yayinci"] == 1)
        t = self.olcum("/deneme/nokta", lambda t: (t["hz"] or 0) > 8 and t["yas_durumu"] != "saat_uyumsuz")
        self.assertEqual((t["yas_durumu"], t["yas_ms"]), ("sim_saati", None))
        self.assertIs(self.dugum("saat")["sim_saati"], True)
        kendi = "sysblackbox_kopru_{}".format(self.kopru.pid)
        self.assertEqual(self.dugum(kendi)["yayinlar"], [])
        self.assertNotIn("/statistics", self.ros("rostopic", "list"))
        # Dışarıdan kapatılan köprü sessizce donmaz
        self.ros("rosnode", "kill", "/" + kendi)
        self.assertEqual(self.bekle("hata", bool)["kod"], "ros_baslamadi")
        self.assertEqual(self.kopru.wait(5), 4)


if __name__ == "__main__":
    unittest.main(warnings="ignore")
