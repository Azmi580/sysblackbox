"""ROS gerektirmeyen testler."""

import http.server
import inspect
import json
import os
import queue
import signal
import socket
import struct
import subprocess
import sys
import threading
import time
import unittest
import xmlrpc.client
import xmlrpc.server

sys.path.insert(0, os.path.dirname(os.path.dirname(os.path.abspath(__file__))))

import ortak
import ag
import ayar
import cekirdek
import damga
import dugumler as d
import kopru1
import surecler
from kesif import Anlik
from surecler import Eslesme


class Ayar(unittest.TestCase):
    def test_varsayilanlar_ve_yol(self):
        a = ayar.yukle()
        self.assertEqual({(b, k) for b in a for k in a[b]}, set(ayar.ARALIKLAR))
        self.assertTrue(os.path.samefile(ortak.ORTAK, os.path.join(ortak.BURASI, "..", "ros")))
        self.assertEqual(os.path.dirname(cekirdek.__file__), ortak.ORTAK)


class Damga(unittest.TestCase):
    def test_tanim(self):
        for tip, tanim, beklenen in (
                ("a/B", "# yorum\n\nHeader header\nfloat64 x\n", True),
                ("a/B", "uint8 X=1\nstd_msgs/Header h # not\n", True),
                ("a/B", "float64 x\nHeader header\n", False),
                ("std_msgs/Header", "uint32 seq\ntime stamp\n", True),
                ("std_msgs/Empty", "", False), ("a/B", None, False),
                ("a/B", "\n" + "=" * 80 + "\nMSG: std_msgs/Header\nHeader x\n", False)):
            with self.subTest(tanim):
                self.assertEqual(damga.damgali_mi(tip, tanim), beklenen)

    def test_coz(self):
        self.assertEqual(damga.damga_coz(struct.pack("<IIII", 7, 5, 3, 0)), 5 * 10**9 + 3)
        self.assertEqual(damga.damga_coz(struct.pack("<III", 7, 5, 10**9)), 0)
        self.assertEqual(damga.damga_coz(b"kisa"), 0)


class SahteNode:
    """getPid'e `cevap` döndüren ya da ham bayt yollayan yerel sunucu."""

    def __init__(self, cevap=None, ham=None, damla=0):
        if ham is None:
            self.s = xmlrpc.server.SimpleXMLRPCServer(("127.0.0.1", 0), logRequests=False)
            self.s.register_function(lambda _k: cevap, "getPid")
        else:
            class Isleyici(http.server.BaseHTTPRequestHandler):
                def do_POST(self):
                    try:
                        for i in range(0, len(ham), damla or len(ham)):
                            self.wfile.write(ham[i:i + (damla or len(ham))])
                            self.wfile.flush()
                            time.sleep(0.05 if damla else 0)
                    except OSError:
                        pass
            self.s = http.server.HTTPServer(("127.0.0.1", 0), Isleyici)
        self.port = self.s.server_address[1]
        threading.Thread(target=self.s.serve_forever, daemon=True).start()

    def yokla(self, sure=0.4):
        return ag.yokla("http://127.0.0.1:{}/".format(self.port), "/deneme", sure, ag.Adresler(60))


class Ag(unittest.TestCase):
    def test_cevap_ve_surec_dogrulama(self):
        y = SahteNode([1, "", os.getpid()]).yokla()
        self.assertEqual((y.sonuc, y.pid, y.yerel), ("cevap", os.getpid(), True))
        e, baslangic = d.surece_bagla(y)
        self.assertEqual((e.pid, e.kesinlik, e.makine), (os.getpid(), "kesin", "bu"))
        self.assertEqual(baslangic, d.baslangic_oku(os.getpid()))
        # Var olan ama portu dinlemeyen süreç (konteynerdeki node'un iç numarası): PID verilmez.
        e, _ = d.surece_bagla(y._replace(pid=os.getppid()))
        self.assertIn((e.pid, e.kesinlik), ((None, "bilinmiyor"), (os.getppid(), "olasi")))
        self.assertEqual(d.surece_bagla(y._replace(pid=2**22 + 5))[0], Eslesme(makine="bu"))
        self.assertEqual(d.surece_bagla(y._replace(yerel=False))[0], Eslesme(makine="baska"))

    def test_bozuk_cevaplar(self):
        for cevap in ([1, "", "12"], [1, "", -1], [1, "", True], [0, "", 5], "x"):
            with self.subTest(cevap):
                self.assertEqual(SahteNode(cevap).yokla().sonuc, "bozuk")
        bas = b"HTTP/1.0 200 OK\r\n\r\n"
        for ham in (b"sacma", b"HTTP/1.0 500 X\r\n\r\n", bas + b"<!DOCTYPE a>", bas + b"x" * 200000,
                    b"HTTP/1.0 200 OK\r\nContent-Length: abc\r\n\r\n"):
            with self.subTest(ham[:30]):
                self.assertEqual(SahteNode(ham=ham).yokla().sonuc, "bozuk")

    def test_sureler(self):
        s = socket.create_server(("127.0.0.1", 0))  # Bağlantıyı alır, cevap vermez.
        self.addCleanup(s.close)
        adres = "http://127.0.0.1:{}/".format(s.getsockname()[1])
        bas = time.monotonic()
        self.assertEqual(ag.yokla(adres, "/d", 0.3, ag.Adresler(60)).sonuc, "zaman_asimi")
        self.assertEqual(SahteNode(ham=b"x" * 1000, damla=1).yokla(0.3).sonuc, "zaman_asimi")  # Damla damla cevap
        self.assertLess(time.monotonic() - bas, 1.5)
        s.close()
        self.assertEqual(ag.yokla(adres, "/d", 0.3, ag.Adresler(60)).sonuc, "kapali")

    def test_adres(self):
        a = ag.Adresler(60)
        a._bilinen["yok.invalid"] = (time.monotonic() + 60, None)
        self.assertEqual(ag.yokla("http://yok.invalid:1/", "/d", 0.3, a).sonuc, "adres_yok")
        for uri in ("file:///etc/passwd", "http://127.0.0.1/", "http://127.0.0.1:99999/", "", None, 5):
            with self.subTest(uri):
                self.assertEqual(ag.yokla(uri, "/d", 0.3, a).sonuc, "bozuk")

    def test_roscore_tasimasi(self):
        n = SahteNode([1, "", 7])
        uri = "http://127.0.0.1:{}".format(n.port)
        vekil = xmlrpc.client.ServerProxy(uri, transport=ag.Tasima(uri, 0.5, ag.Adresler(60)))
        self.assertEqual(vekil.getPid("/d"), [1, "", 7])
        self.assertEqual(vekil.getPid("/d"), [1, "", 7])


class Tablo:
    def __init__(self):
        self.canli = set()

    def yasiyor(self, pid, _baslangic):
        return pid in self.canli


class Yoklama(unittest.TestCase):
    def setUp(self):
        self.tablo, self.cevap, self.sorulan = Tablo(), {}, []

        def yokla(uri):
            self.sorulan.append(uri)
            return self.cevap[uri]

        def bagla(y):
            return (Eslesme(y.pid, "kesin"), 1) if y.yerel else (Eslesme(makine="baska"), None)
        self.y = d.DugumYoklama(self.tablo, yokla, map, bagla)

    def tur(self, tazele=False, adlar=("/a",), uri=lambda ad: "u" + ad):
        self.sorulan.clear()
        return self.y.tur(adlar, uri, tazele)

    def test_yerel_node(self):
        self.cevap["u/a"] = ag.Yoklama("cevap", 10, True, 1)
        self.tablo.canli = {10}
        self.assertEqual(self.tur(), {"/a"})
        self.assertEqual((self.tur(), self.sorulan), ({"/a"}, []))  # Süreci yaşayan node'a boşuna sorulmaz.
        self.cevap["u/a"] = ag.Yoklama("zaman_asimi", None, None, None)
        self.assertEqual(self.tur(True), {"/a"})  # Meşgul ama yaşıyor.
        self.tablo.canli = set()
        self.cevap["u/a"] = ag.Yoklama("kapali", None, None, None)
        self.assertEqual(self.tur(), set())
        self.assertEqual(self.y.kayitlar["/a"].eslesme.pid, 10)  # "bitti" denebilsin diye PID kalır.
        self.assertEqual(self.tur(uri=lambda _a: None), set())
        self.cevap["u/a"] = ag.Yoklama("cevap", 11, True, 1)
        self.tablo.canli = {11}
        self.assertEqual(self.tur(), {"/a"})
        self.assertEqual(self.y.kayitlar["/a"].eslesme.pid, 11)

    def test_uzak_node(self):
        self.cevap["u/a"] = ag.Yoklama("zaman_asimi", None, None, None)
        self.assertEqual(self.tur(), {"/a"})  # Hiç ulaşılamadı: ölü denemez.
        self.cevap["u/a"] = ag.Yoklama("cevap", 10, False, 1)
        self.assertEqual(self.tur(True), {"/a"})
        self.assertEqual(self.y.kayitlar["/a"].eslesme, Eslesme(makine="baska"))
        self.cevap["u/a"] = ag.Yoklama("zaman_asimi", None, None, None)
        self.assertEqual(self.tur(), {"/a"})
        self.assertEqual(self.tur(True), set())

    def test_eski_kayit(self):
        self.cevap["u/a"] = ag.Yoklama("kapali", None, None, None)
        self.assertEqual(self.tur(), set())


class SahteYazici:
    def __init__(self):
        self.satirlar = []

    def yaz(self, tur, **alanlar):
        self.satirlar.append(dict(alanlar, tur=tur))

    def ham(self, satir):
        self.satirlar.append(json.loads(satir))


class SahteRos:
    ad = "/kopru"

    def yokla(self, uri):
        raise AssertionError("bu testte sorulmamalı")


def kopru_kur(**kesif):
    a = ayar.yukle()
    a["kesif"].update(kayip_turu=2, **kesif)
    yazici = SahteYazici()
    return kopru1.Kopru(SahteRos(), a, yazici, queue.SimpleQueue()), yazici


def anlik(*yasayan):
    kayit = d.Kayit("u", True, True, Eslesme(os.getpid(), "kesin", ("xmlrpc", "port"), (), "bu"),
                    d.baslangic_oku(os.getpid()))
    return Anlik(True, set(yasayan), 2, {"/t": {"/a", "/b"}}, {}, {}, {"/t": "std_msgs/String"}, None,
                 {ad: kayit for ad in ("/a", "/b")}, 1.0)


class DugumKaybi(unittest.TestCase):
    def test_kayip_bildirilir(self):
        k, y = kopru_kur()
        for canli in (("/a", "/b"), ("/a",), ("/a",), ("/a",)):
            k.kesif_isle(anlik(*canli))
        kayip = [s for s in y.satirlar if s["tur"] == "kayboldu"]
        self.assertEqual([s["dugum"] for s in kayip], ["/b"])
        son = [s for s in y.satirlar if s["tur"] == "dugumler"][-1]["dugumler"]
        self.assertEqual([(x["ad"], x["durum"]) for x in son], [("a", "var"), ("b", "kayboldu")])
        self.assertEqual(kayip[0]["zaman_ms"], son[1]["kaybolma_ms"])
        self.assertEqual(k.topicler["/t"]["yayinci"], 1)
        k.kesif_isle(anlik("/a", "/b"))
        son = [s for s in y.satirlar if s["tur"] == "dugumler"][-1]["dugumler"]
        self.assertEqual((son[1]["durum"], son[1]["geri_gelme"]), ("var", 1))

    def test_kayip_kaydi_hemen_silinse_de(self):
        k, y = kopru_kur(en_cok_kaybolan=0)
        for canli in (("/a", "/b"), ("/a",), ("/a",)):
            k.kesif_isle(anlik(*canli))
        kayip = [s for s in y.satirlar if s["tur"] == "kayboldu"]
        self.assertEqual([(s["dugum"], type(s["zaman_ms"])) for s in kayip], [("/b", int)])


class Cikis(unittest.TestCase):
    """Ana iş parçacığı takılıyken bile stdin kapanınca ya da SIGTERM gelince süreç biter."""

    def baslat(self):
        kod = ("import sys, time, queue; sys.path.insert(0, {!r}); import kopru1; "
               "kopru1.dinlemeye_basla(queue.SimpleQueue()); print('hazir', flush=True); time.sleep(60)")
        p = subprocess.Popen([sys.executable, "-B", "-c", kod.format(ortak.BURASI)],
                             stdin=subprocess.PIPE, stdout=subprocess.PIPE)
        self.addCleanup(p.stdout.close)
        self.addCleanup(p.wait)
        self.addCleanup(p.kill)
        self.assertEqual(p.stdout.readline(), b"hazir\n")
        return p

    def test_kuyruk_doluyken_stdin_kapanir(self):
        p = self.baslat()
        p.stdin.write(b'{"komut":"izle","topic":"/a"}\n' * (kopru1.EN_COK_BEKLEYEN_KOMUT * 5))
        p.stdin.close()
        self.assertEqual(p.wait(kopru1.CIKIS_BEKLEME_SN + 2), 0)

    def test_sigterm(self):
        p = self.baslat()
        self.addCleanup(p.stdin.close)
        p.send_signal(signal.SIGTERM)
        self.assertEqual(p.wait(kopru1.CIKIS_BEKLEME_SN + 2), 0)

    def test_tasma_bildirilir(self):
        k, y = kopru_kur()
        k.olay_isle("tasti", None)
        self.assertEqual(y.satirlar, [{"tur": "cevap", "komut": None, "topic": None, "sonuc": "hata",
                                       "neden": "kuyruk_dolu"}])


class OrtakKod(unittest.TestCase):
    """ros/ ile paylaşılan her şeyin imzası ve dönüş biçimi. Düşerse ros1/ de uyarlanmalı."""

    def test_imzalar(self):
        for islev, beklenen in (
                (ayar.yukle, "(kullanici_yolu=None)"),
                (cekirdek.temiz_ad, "(ad)"),
                (cekirdek.gizli_mi, "(ad)"),
                (cekirdek.komut_coz, "(satir)"),
                (cekirdek.parcala, "(ust, alan, ogeler, sinir={})".format(cekirdek.EN_UZUN_SATIR)),
                (cekirdek.SatirAyirici, "()"),
                (cekirdek.SatirAyirici.ekle, "(self, veri)"),
                (cekirdek.Yazici, "(fd)"),
                (cekirdek.Yazici.ham, "(self, satir)"),
                (cekirdek.Yazici.yaz, "(self, tur, **alanlar)"),
                (cekirdek.Istatistik, "(pencere_ms, negatif_tolerans_ms, asiri_ms)"),
                (cekirdek.Istatistik.sifirla, "(self)"),
                (cekirdek.Istatistik.ekle, "(self, varis, boyut, damga=None)"),
                (cekirdek.Istatistik.ozet, "(self, simdi)"),
                (cekirdek.DugumTakip, "(kayip_turu, en_cok_kaybolan)"),
                (cekirdek.DugumTakip.guncelle, "(self, adlar, zaman_ms)"),
                (surecler.stat_coz, "(ham)"),
                (surecler.SurecTablosu, "(kok='/proc')"),
                (surecler.SurecTablosu.yasiyor, "(self, pid, baslangic)")):
            with self.subTest(islev.__qualname__):
                self.assertEqual(str(inspect.signature(islev)), beklenen)
        self.assertEqual(list(inspect.signature(Eslesme).parameters),
                         ["pid", "kesinlik", "kanit", "adaylar", "makine"])

    def test_donus_bicimleri(self):
        self.assertEqual((cekirdek.SOZLESME, cekirdek.EN_COK_BAGLANTI), (1, 200))
        self.assertEqual((cekirdek.temiz_ad("/a b"), cekirdek.gizli_mi("/a/_b")), ("/a?b", True))
        self.assertEqual(cekirdek.komut_coz(b'{"komut":"izle","topic":"/a"}'), ("izle", "/a"))
        self.assertEqual(cekirdek.SatirAyirici().ekle(b"a\n" + b"x" * 5000 + b"\n"), [b"a", None])
        satirlar = cekirdek.parcala({"tur": "t"}, "l", [{"a": 1}])
        self.assertEqual([json.loads(s) for s in satirlar],
                         [{"tur": "t", "parca": 1, "parca_sayisi": 1, "l": [{"a": 1}]}])
        t = cekirdek.DugumTakip(1, 5)
        self.assertEqual(t.guncelle({"/a"}, 10), [])
        self.assertEqual(t.guncelle(set(), 20), [("/a", 10)])
        self.assertEqual({k: t.kayitlar["/a"][k] for k in ("durum", "gorunme_ms", "kaybolma_ms", "geri_gelme")},
                         {"durum": "kayboldu", "gorunme_ms": 10, "kaybolma_ms": 10, "geri_gelme": 0})
        i = cekirdek.Istatistik(5000, 50, 60000)
        i.ekle(10**9, 4, None)
        self.assertEqual(set(i.ozet(10**9)), {"hz", "sapma_ms", "en_uzun_bosluk_ms", "sessizlik_ms", "bayt_sn",
                                              "yas_ms", "yas_en_cok_ms", "yas_durumu", "mesaj_sayisi"})
        with open("/proc/self/stat", "rb") as dosya:
            durum, ust, baslangic = surecler.stat_coz(dosya.read())
        self.assertEqual((durum, ust), ("R", os.getppid()))
        tablo = surecler.SurecTablosu()
        self.assertEqual((tablo.yasiyor(os.getpid(), baslangic), tablo.yasiyor(os.getpid(), baslangic + 1)),
                         (True, False))


if __name__ == "__main__":
    unittest.main()
