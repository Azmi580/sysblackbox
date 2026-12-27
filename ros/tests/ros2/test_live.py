"""Canlı deneme: köprüyü ve kendi yayıncılarını başlatır, yalnız onları kapatır.

Gerçek robot ağına karışmamak için kendi ROS_DOMAIN_ID'si ve ROS_LOCALHOST_ONLY=1 ile çalışır.
Aynı anda koşan testler farklı domain kullanmalı (TEST_DOMAIN).
"""

import json
import os
import signal
import subprocess
import threading
import time
import unittest

BURASI = os.path.dirname(os.path.abspath(__file__))
FASTDDS = os.environ.get("RMW_IMPLEMENTATION", "rmw_fastrtps_cpp") == "rmw_fastrtps_cpp"
ORTAM = {**os.environ, "ROS_DOMAIN_ID": os.environ.get("TEST_DOMAIN", "87"), "ROS_LOCALHOST_ONLY": "1",
         "PYTHONDONTWRITEBYTECODE": "1"}
# Öteki domain'de aynı anda koşan test aynı argümanlı bir süreç açmasın; açarsa eşleme haklı olarak belirsiz kalır.
SABIT = "sabit_" + ORTAM["ROS_DOMAIN_ID"]


class Canli(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.satirlar = []
        cls.bozuk = []
        cls.surecler = {}
        cls.addClassCleanup(cls.temizle)
        for ad, ek in (("sabit", ["--ros-args", "-r", "__node:=" + SABIT, "-r", "__ns:=/deneme",
                                  "-p", "gizli_parola:=cok_gizli"]),
                       ("yavaslayan", []), ("ikili", []), ("hizli", [])):
            cls.surecler[ad] = subprocess.Popen(
                ["/usr/bin/python3", os.path.join(BURASI, "..", "helpers", "publisher_ros2.py"), ad, *ek],
                env=ORTAM, stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL)
        cls.kopru = cls.surecler["kopru"] = subprocess.Popen(
            [os.path.join(BURASI, "..", "..", "start.sh")], env=ORTAM,
            stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.PIPE)
        cls.stderr = []
        threading.Thread(target=cls.oku, daemon=True).start()
        threading.Thread(target=lambda: cls.stderr.extend(cls.kopru.stderr), daemon=True).start()

    @classmethod
    def oku(cls):
        for ham in cls.kopru.stdout:
            try:
                cls.satirlar.append((time.monotonic(), len(ham), json.loads(ham)))
            except ValueError:
                cls.bozuk.append(ham)

    @classmethod
    def temizle(cls):
        for p in cls.surecler.values():
            if p.poll() is None:
                p.kill()
            p.wait()

    def komut(self, komut, topic):
        self.kopru.stdin.write(json.dumps({"komut": komut, "topic": topic}).encode() + b"\n")
        self.kopru.stdin.flush()

    def bekle(self, tur, kosul, sure=15, sonra=0.0):
        """`tur` türünde, `sonra` anından yeni ve koşulu sağlayan ilk satır."""
        son = time.monotonic() + sure
        while time.monotonic() < son:
            for an, _, v in list(self.satirlar):
                if an >= sonra and v["tur"] == tur and kosul(v):
                    return v
            time.sleep(0.1)
        ornek = [v for _, _, v in self.satirlar if v["tur"] == tur][-1:]
        self.fail(f"beklenen '{tur}' satırı gelmedi; sonuncusu: {json.dumps(ornek)[:3000]}")

    def dugum(self, ad, kosul=lambda d: True, **k):
        def bul(v):
            return next((d for d in v["dugumler"] if d["ad"] == ad and kosul(d)), None)
        return bul(self.bekle("dugumler", bul, **k))

    def olcum(self, topic, kosul, **k):
        def bul(v):
            return next((t for t in v["topicler"] if t["topic"] == topic and kosul(t)), None)
        return bul(self.bekle("olcum", bul, **k))

    def test_senaryo(self):
        pid = {ad: p.pid for ad, p in self.surecler.items()}

        # Node'lar ve süreçleri
        d = self.dugum(SABIT, lambda d: d["pid"] and "/deneme/nokta" in d["yayinlar"] and d["servisler"])
        self.assertEqual((d["uzay"], d["pid"], d["kesinlik"], d["surec"]),
                         ("/deneme", pid["sabit"], "kesin", "calisiyor"))
        self.assertTrue(any(s.endswith("/get_parameters") for s in d["servisler"]))
        for ad in ("ikili_a", "ikili_b"):
            if FASTDDS:
                d = self.dugum(ad, lambda d: d["surecteki_node"] == 2)
                self.assertEqual((d["pid"], d["kesinlik"]), (pid["ikili"], "kesin"))
            else:  # CycloneDDS kimliği PID taşımaz: tahmin edilmemeli.
                self.assertEqual(self.dugum(ad)["kesinlik"], "bilinmiyor")
        kendi = self.dugum(f"_sysblackbox_kopru_{pid['kopru']}")
        self.assertTrue(kendi["kendi"] and kendi["gizli"])
        self.assertEqual((kendi["yayinlar"], kendi["servisler"], kendi["pid"]), ([], [], pid["kopru"]))

        # Aboneliksiz yük
        t0 = time.monotonic()
        time.sleep(4)
        bos = self.cpu(t0)

        # Komutlar
        for t in ("nokta", "yavas", "uyumsuz", "ileri", "yok"):
            self.komut("izle", f"/deneme/{t}")
        for ham in (b"bozuk\n", b'{"komut":"yayinla","topic":"/x"}\n', b"x" * 9000 + b"\n"):
            self.kopru.stdin.write(ham)
        self.komut("birak", "/izlenmeyen")
        for neden in ("bozuk_json", "bilinmeyen_komut", "satir_cok_uzun", "izlenmiyor"):
            self.bekle("cevap", lambda v: v["neden"] == neden)

        # Ölçümler
        self.olcum("/deneme/yavas", lambda t: (t["hz"] or 0) > 16)
        yavas = self.olcum("/deneme/yavas", lambda t: t["hz"] and t["hz"] < 5, sure=25)
        self.assertGreater(yavas["en_uzun_bosluk_ms"], 200)
        t0 = time.monotonic()
        time.sleep(4)
        az = self.cpu(t0)
        nokta = self.olcum("/deneme/nokta", lambda t: True, sonra=time.monotonic() - 1.5)
        self.assertAlmostEqual(nokta["hz"], 10, delta=0.5)
        self.assertEqual((nokta["durum"], nokta["yas_durumu"]), ("olculuyor", "tamam"))
        self.assertLess(nokta["yas_ms"], 50)
        ileri = self.olcum("/deneme/ileri", lambda t: t["mesaj_sayisi"])
        self.assertEqual((ileri["yas_durumu"], ileri["yas_ms"]), ("saat_uyumsuz", None))
        self.assertEqual(self.olcum("/deneme/yok", lambda t: True)["durum"], "yayinci_yok")
        self.assertEqual(self.olcum("/deneme/uyumsuz", lambda t: t["mesaj_sayisi"])["yas_durumu"], "baslik_yok")

        # QoS uyumsuzluğu bildirilir, köprü çalışmaya devam eder
        def topic(v, ad):
            return next((t for t in v["topicler"] if t["ad"] == ad), None)
        v = self.bekle("topicler", lambda v: (topic(v, "/deneme/uyumsuz") or {}).get("qos_uyumsuz")
                       and topic(v, "/deneme/nokta"))
        self.assertEqual(topic(v, "/deneme/uyumsuz")["abone_sayisi"], 1)
        self.assertFalse(topic(v, "/deneme/nokta")["qos_uyumsuz"])

        # Hızlı topic'in yükü
        self.komut("izle", "/deneme/hizli")
        self.olcum("/deneme/hizli", lambda t: (t["hz"] or 0) > 300)
        t0 = time.monotonic()
        time.sleep(4)
        cok = self.cpu(t0)
        hizli = self.olcum("/deneme/hizli", lambda t: True, sonra=time.monotonic() - 1.5)

        # Düzgün kapanan node birkaç tur sonra kaybolur; öldürülen node'un süreci hemen "bitti" görünür
        self.komut("birak", "/deneme/nokta")
        self.surecler["sabit"].send_signal(signal.SIGINT)
        self.surecler["yavaslayan"].kill()
        self.surecler["yavaslayan"].wait()
        self.bekle("kayboldu", lambda v: v["dugum"] == "/deneme/" + SABIT)
        self.assertIsNotNone(self.dugum(SABIT, lambda d: d["durum"] == "kayboldu")["kaybolma_ms"])
        if FASTDDS:
            self.dugum("yavaslayan", lambda d: d["surec"] == "bitti" and d["pid"] == pid["yavaslayan"])

        # stdin kapanınca çıkar
        self.kopru.stdin.close()
        t0 = time.monotonic()
        self.assertEqual(self.kopru.wait(5), 0)
        cikis = time.monotonic() - t0

        # Sözleşme
        time.sleep(0.2)
        self.assertEqual(self.bozuk, [])
        self.assertEqual(self.satirlar[0][2]["tur"], "surum")
        self.assertLessEqual(max(b for _, b, _ in self.satirlar), 256 * 1024)
        hepsi = json.dumps([v for _, _, v in self.satirlar]) + repr(self.stderr)
        self.assertNotIn("cok_gizli", hepsi)
        self.assertNotIn(BURASI, hepsi)
        print(f"\n{self.bekle('hazir', bool)['rmw']}: nokta {nokta['hz']} Hz (sapma {nokta['sapma_ms']} ms, "
              f"yaş {nokta['yas_ms']} ms), yavaşlayan {yavas['hz']} Hz, hızlı {hizli['hz']} Hz\n"
              f"köprü CPU: aboneliksiz %{bos}, 4 topic %{az}, +500 Hz %{cok}; çıkış {cikis:.2f} sn")

    def cpu(self, sonra):
        d = [v["cpu_yuzde"] for an, _, v in list(self.satirlar) if an >= sonra and v["tur"] == "durum"]
        return round(sum(d) / len(d), 1)


if __name__ == "__main__":
    unittest.main()
