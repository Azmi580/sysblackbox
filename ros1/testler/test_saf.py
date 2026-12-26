"""ROS gerektirmeyen testler."""

import http.server
import os
import socket
import struct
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
import damga
import dugumler as d
from surecler import Eslesme


class Ayar(unittest.TestCase):
    def test_varsayilanlar_ve_yol(self):
        a = ayar.yukle()
        self.assertEqual({(b, k) for b in a for k in a[b]}, set(ayar.ARALIKLAR))
        self.assertTrue(os.path.samefile(ortak.ORTAK, os.path.join(ortak.BURASI, "..", "ros")))
        import cekirdek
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


if __name__ == "__main__":
    unittest.main()
