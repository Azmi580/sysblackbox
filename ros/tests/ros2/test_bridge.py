"""ROS 2 köprüsünün döngüsü ve kapanışı. ROS gerektirmez."""

import json
import os
import signal
import subprocess
import sys
import time
import unittest
from types import SimpleNamespace

ROS = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
sys.path[:0] = [os.path.join(ROS, "ros2"), ROS]

import bridge
from common import runtime, settings


class SahteDugum:
    adlar = [("n", "/")]

    def get_name(self):
        return "ben"

    def get_namespace(self):
        return "/"

    def get_node_names_and_namespaces(self):
        return self.adlar

    def get_topic_names_and_types(self):
        return []

    def get_service_names_and_types_by_node(self, _ad, _uzay):
        return []


class SahteYazici:
    def __init__(self):
        self.satirlar = []

    def ham(self, satir):
        self.satirlar.append(json.loads(satir))

    def yaz(self, tur, **alanlar):
        self.satirlar.append({"tur": tur, **alanlar})


class Kesif(unittest.TestCase):
    def kopru(self, **kesif):
        a = settings.yukle()
        a["kesif"].update(kesif)
        self.dugum, self.yazici = SahteDugum(), SahteYazici()
        return bridge.Kopru(SimpleNamespace(dugum=self.dugum), a, self.yazici, None)

    def test_kesif_surerken_izle_ve_birak(self):
        k = self.kopru()
        for t in ("/a", "/b", "/c"):
            k.izlenen[t] = bridge.Izlenen(k.ayar)
        denenen = []

        def abone_ol(topic):
            k.izlenen[topic]  # Silinen topic için çağrılırsa KeyError
            denenen.append(topic)
            if topic == "/a":
                del k.izlenen["/b"]
                k.izlenen["/d"] = bridge.Izlenen(k.ayar)
        k.abone_ol = abone_ol
        list(k.kesif_turu())
        self.assertEqual(denenen, ["/a", "/c"])

    def test_cok_node_ayni_anda_kaybolur(self):
        for sinir, sayi in ((0, 1), (100, 150)):
            with self.subTest(sinir=sinir):
                k = self.kopru(en_cok_kaybolan=sinir, kayip_turu=2)
                self.dugum.adlar = [(f"n{i}", "/") for i in range(sayi)]
                list(k.kesif_turu())
                self.dugum.adlar = []
                list(k.kesif_turu())
                list(k.kesif_turu())
                kayip = [s for s in self.yazici.satirlar if s["tur"] == "kayboldu"]
                self.assertEqual(len(kayip), sayi)
                self.assertTrue(all(s["zaman_ms"] for s in kayip))


class Kapanis(unittest.TestCase):
    """stdout borusu baştan dolu: köprü ilk satırda takılır."""

    def ac(self):
        oku, yaz = os.pipe()
        os.set_blocking(yaz, False)
        try:
            while True:
                os.write(yaz, b"x" * 4096)
        except BlockingIOError:
            pass
        os.set_blocking(yaz, True)
        p = subprocess.Popen([sys.executable, "-B", os.path.join(ROS, "ros2", "bridge.py")],
                             stdin=subprocess.PIPE, stdout=yaz, stderr=subprocess.DEVNULL)
        os.close(yaz)
        self.addCleanup(os.close, oku)
        self.addCleanup(p.stdin.close)
        self.addCleanup(p.wait)
        self.addCleanup(p.kill)
        time.sleep(1.5)
        self.assertIsNone(p.poll())
        return p

    def test_sigterm(self):
        p = self.ac()
        p.send_signal(signal.SIGTERM)
        self.assertEqual(p.wait(runtime.CIKIS_BEKLEME_SN + 3), 0)

    def test_kuyruk_doluyken_stdin_kapanir(self):
        p = self.ac()
        p.stdin.write(b'{"komut":"izle","topic":"/a"}\n' * (runtime.EN_COK_BEKLEYEN_KOMUT * 5))
        p.stdin.close()
        self.assertEqual(p.wait(runtime.CIKIS_BEKLEME_SN + 3), 0)


if __name__ == "__main__":
    unittest.main()
