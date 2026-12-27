"""ROS 1 köprüsünün parçaları. ROS gerektirmez."""

import http.server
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
from unittest import mock

ROS = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
sys.path[:0] = [os.path.join(ROS, "ros1"), ROS]

import bridge
import nodes as d
import rpc
import stamp
from common import runtime, settings
from common.processes import Eslesme
from discovery import Anlik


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
                self.assertEqual(stamp.damgali_mi(tip, tanim), beklenen)

    def test_coz(self):
        self.assertEqual(stamp.damga_coz(struct.pack("<IIII", 7, 5, 3, 0)), 5 * 10**9 + 3)
        self.assertEqual(stamp.damga_coz(struct.pack("<III", 7, 5, 10**9)), 0)
        self.assertEqual(stamp.damga_coz(b"kisa"), 0)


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
        return rpc.yokla("http://127.0.0.1:{}/".format(self.port), "/deneme", sure, rpc.Adresler(60))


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
        self.assertEqual(rpc.yokla(adres, "/d", 0.3, rpc.Adresler(60)).sonuc, "zaman_asimi")
        self.assertEqual(SahteNode(ham=b"x" * 1000, damla=1).yokla(0.3).sonuc, "zaman_asimi")  # Damla damla cevap
        self.assertLess(time.monotonic() - bas, 1.5)
        s.close()
        self.assertEqual(rpc.yokla(adres, "/d", 0.3, rpc.Adresler(60)).sonuc, "kapali")

    def test_adres(self):
        a = rpc.Adresler(60)
        a._bilinen["yok.invalid"] = (time.monotonic() + 60, None)
        self.assertEqual(rpc.yokla("http://yok.invalid:1/", "/d", 0.3, a).sonuc, "adres_yok")
        for uri in ("file:///etc/passwd", "http://127.0.0.1/", "http://127.0.0.1:99999/", "", None, 5):
            with self.subTest(uri):
                self.assertEqual(rpc.yokla(uri, "/d", 0.3, a).sonuc, "bozuk")

    def test_roscore_tasimasi(self):
        n = SahteNode([1, "", 7])
        uri = "http://127.0.0.1:{}".format(n.port)
        vekil = xmlrpc.client.ServerProxy(uri, transport=rpc.Tasima(uri, 0.5, rpc.Adresler(60)))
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
        self.cevap["u/a"] = rpc.Yoklama("cevap", 10, True, 1)
        self.tablo.canli = {10}
        self.assertEqual(self.tur(), {"/a"})
        self.assertEqual((self.tur(), self.sorulan), ({"/a"}, []))  # Süreci yaşayan node'a boşuna sorulmaz.
        self.cevap["u/a"] = rpc.Yoklama("zaman_asimi", None, None, None)
        self.assertEqual(self.tur(True), {"/a"})  # Meşgul ama yaşıyor.
        self.tablo.canli = set()
        self.cevap["u/a"] = rpc.Yoklama("kapali", None, None, None)
        self.assertEqual(self.tur(), set())
        self.assertEqual(self.y.kayitlar["/a"].eslesme.pid, 10)  # "bitti" denebilsin diye PID kalır.
        self.assertEqual(self.tur(uri=lambda _a: None), set())
        self.cevap["u/a"] = rpc.Yoklama("cevap", 11, True, 1)
        self.tablo.canli = {11}
        self.assertEqual(self.tur(), {"/a"})
        self.assertEqual(self.y.kayitlar["/a"].eslesme.pid, 11)

    def test_uzak_node(self):
        self.cevap["u/a"] = rpc.Yoklama("zaman_asimi", None, None, None)
        self.assertEqual(self.tur(), {"/a"})  # Hiç ulaşılamadı: ölü denemez.
        self.cevap["u/a"] = rpc.Yoklama("cevap", 10, False, 1)
        self.assertEqual(self.tur(True), {"/a"})
        self.assertEqual(self.y.kayitlar["/a"].eslesme, Eslesme(makine="baska"))
        self.cevap["u/a"] = rpc.Yoklama("zaman_asimi", None, None, None)
        self.assertEqual(self.tur(), {"/a"})
        self.assertEqual(self.tur(True), set())

    def test_eski_kayit(self):
        self.cevap["u/a"] = rpc.Yoklama("kapali", None, None, None)
        self.assertEqual(self.tur(), set())


class Xml(unittest.TestCase):
    """Küçük bir cevap bellekte dev boyuta şişmemeli; tanım hangi kodlamayla gizlenirse gizlensin."""

    BELGE = ('<?xml version="1.0"{}?><!DOCTYPE a [<!ENTITY b "{}">]><methodResponse><params><param><value><string>'
             '{}</string></value></param></params></methodResponse>')

    def belge(self, bildirim=""):
        return self.BELGE.format(bildirim, "x" * 100, "&b;" * 100)

    def test_belge_turu_tanimi_her_kodlamada_reddedilir(self):
        for kodlama, bildirim in (
                ("utf-8", ""), ("utf-8-sig", ""), ("ascii", "ascii"), ("latin-1", "ISO-8859-1"),
                ("utf-16", "UTF-16"), ("utf-16", ""), ("utf-16-le", "UTF-16"), ("utf-16-be", "UTF-16"),
                ("utf-32", "UTF-32"), ("utf-32-le", "UTF-32"), ("cp037", "cp037"), ("utf-7", "UTF-7")):
            ham = self.belge(' encoding="{}"'.format(bildirim) if bildirim else "").encode(kodlama)
            with self.subTest(kodlama=kodlama, bildirim=bildirim):
                bas = b"HTTP/1.0 200 OK\r\n\r\n"
                self.assertEqual(SahteNode(ham=bas + ham).yokla().sonuc, "bozuk")
                # rospy'nin kendi istekleri ve sunucusu da bu ayrıştırıcıyı kullanır.
                with self.assertRaises(ValueError):
                    xmlrpc.client.loads(ham)

    def test_boy_siniri(self):
        with mock.patch.object(rpc, "EN_BUYUK_ROSCORE_CEVABI", 1000), self.assertRaises(ValueError):
            xmlrpc.client.loads(xmlrpc.client.dumps(("x" * 1000,), "a"))

    def test_gecerli_cevap(self):
        govde = xmlrpc.client.dumps((["ş", 1],), methodresponse=True)
        for ham in (govde, govde.encode(), b"\xef\xbb\xbf" + govde.encode(),
                    govde.replace("ş", "s").replace("?>", ' encoding="ISO-8859-1"?>', 1).encode()):
            with self.subTest(ham[:50]):
                self.assertEqual(xmlrpc.client.loads(ham)[0][0][1], 1)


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
    a = settings.yukle()
    a["kesif"].update(kayip_turu=2, **kesif)
    yazici = SahteYazici()
    return bridge.Kopru(SahteRos(), a, yazici, queue.SimpleQueue()), yazici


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
        kod = ("import sys, time, queue; sys.path.insert(0, {!r}); from common import runtime; "
               "runtime.dinlemeye_basla(queue.SimpleQueue()); print('hazir', flush=True); time.sleep(60)")
        p = subprocess.Popen([sys.executable, "-B", "-c", kod.format(ROS)],
                             stdin=subprocess.PIPE, stdout=subprocess.PIPE)
        self.addCleanup(p.stdout.close)
        self.addCleanup(p.wait)
        self.addCleanup(p.kill)
        self.assertEqual(p.stdout.readline(), b"hazir\n")
        return p

    def test_kuyruk_doluyken_stdin_kapanir(self):
        p = self.baslat()
        p.stdin.write(b'{"komut":"izle","topic":"/a"}\n' * (runtime.EN_COK_BEKLEYEN_KOMUT * 5))
        p.stdin.close()
        self.assertEqual(p.wait(runtime.CIKIS_BEKLEME_SN + 2), 0)

    def test_sigterm(self):
        p = self.baslat()
        self.addCleanup(p.stdin.close)
        p.send_signal(signal.SIGTERM)
        self.assertEqual(p.wait(runtime.CIKIS_BEKLEME_SN + 2), 0)

    def test_tasma_bildirilir(self):
        k, y = kopru_kur()
        k.olay_isle("tasti", None)
        self.assertEqual(y.satirlar, [{"tur": "cevap", "komut": None, "topic": None, "sonuc": "hata",
                                       "neden": "kuyruk_dolu"}])


if __name__ == "__main__":
    unittest.main()
