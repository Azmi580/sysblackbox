"""Köprü döngüsünün, kapanışın ve baslat.sh'nin ROS gerektirmeyen testleri."""

import json
import os
import signal
import subprocess
import sys
import tempfile
import time
import unittest
from types import SimpleNamespace

ROS = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
sys.path.insert(0, ROS)

import ayar
import kopru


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
        a = ayar.yukle()
        a["kesif"].update(kesif)
        self.dugum, self.yazici = SahteDugum(), SahteYazici()
        return kopru.Kopru(SimpleNamespace(dugum=self.dugum), a, self.yazici, None)

    def test_kesif_surerken_izle_ve_birak(self):
        k = self.kopru()
        for t in ("/a", "/b", "/c"):
            k.izlenen[t] = kopru.Izlenen(k.ayar)
        denenen = []

        def abone_ol(topic):
            k.izlenen[topic]  # Silinen topic için çağrılırsa KeyError
            denenen.append(topic)
            if topic == "/a":
                del k.izlenen["/b"]
                k.izlenen["/d"] = kopru.Izlenen(k.ayar)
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
        p = subprocess.Popen([sys.executable, "-B", os.path.join(ROS, "kopru.py")],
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
        self.assertEqual(p.wait(kopru.CIKIS_BEKLEME_SN + 3), 0)

    def test_kuyruk_doluyken_stdin_kapanir(self):
        p = self.ac()
        p.stdin.write(b'{"komut":"izle","topic":"/a"}\n' * (kopru.EN_COK_BEKLEYEN_KOMUT * 5))
        p.stdin.close()
        self.assertEqual(p.wait(kopru.CIKIS_BEKLEME_SN + 3), 0)


class Baslat(unittest.TestCase):
    """baslat.sh'nin kopyası sahte bir /opt/ros ile denenir."""

    def calistir(self, kurulu, ros1=True, ayar=None, **ortam):
        with tempfile.TemporaryDirectory() as d:
            for ad in kurulu:
                os.makedirs(f"{d}/opt/{ad}")
                with open(f"{d}/opt/{ad}/setup.sh", "w") as f:
                    f.write(f"echo gurultu\nROS_DISTRO={ad}\nexport ROS_DISTRO\n")
            os.mkdir(f"{d}/ros")
            with open(f"{ROS}/baslat.sh") as f:
                betik = f.read()
            self.assertIn("/opt/ros", betik)
            with open(f"{d}/ros/baslat.sh", "w") as f:
                f.write(betik.replace("/opt/ros", f"{d}/opt"))
            with open(f"{d}/ros/kopru.py", "w") as f:
                f.write("import os, sys\nprint('kopru', os.environ.get('ROS_DISTRO'), *sys.argv[1:])\n")
            if ros1:
                os.mkdir(f"{d}/ros1")
                with open(f"{d}/ros1/baslat.sh", "w") as f:
                    f.write('echo ros1 "$@"\n')
            os.makedirs(f"{d}/.config/sysblackbox")
            if ayar is not None:
                with open(f"{d}/.config/sysblackbox/ayar.yaml", "w") as f:
                    f.write(ayar)
            s = subprocess.run(["/bin/sh", f"{d}/ros/baslat.sh", "--ayar", "x y"], capture_output=True, text=True,
                               env={"PATH": "/usr/bin:/bin", "HOME": d, **ortam})
            return s.stdout.strip(), s.stderr

    def test_en_yeni_secilir(self):
        self.assertEqual(self.calistir(["humble"])[0], "kopru humble --ayar x y")
        self.assertEqual(self.calistir(["humble", "jazzy", "noetic"])[0], "kopru jazzy --ayar x y")
        self.assertEqual(self.calistir(["humble", "jazzy", "lyrical"])[0], "kopru lyrical --ayar x y")

        self.assertEqual(self.calistir(["foxy", "noetic"])[0], "kopru foxy --ayar x y")
        self.assertEqual(self.calistir(["jazzy", "kilted", "rolling"])[0], "kopru kilted --ayar x y")

    def test_ayar_hepsinden_once_gelir(self):
        def sec(deger, **k):
            return self.calistir(["foxy", "noetic"], ayar=f"kara_kutu:\n  ros_dagitimi: {deger}\n", **k)
        self.assertEqual(sec("noetic")[0], "ros1 --ayar x y")
        self.assertEqual(sec('"noetic"  # açıklama', ROS_DISTRO="foxy", AMENT_PREFIX_PATH="/x")[0], "ros1 --ayar x y")
        self.assertEqual(sec("foxy", ROS_DISTRO="noetic", ROS_PACKAGE_PATH="/x")[0], "kopru foxy --ayar x y")
        for gecersiz in ("", "../foxy", "$(id)", "noetic; id"):
            self.assertEqual(sec(gecersiz)[0], "kopru foxy --ayar x y")
        cikti, hata = sec("humble")
        self.assertEqual(cikti, "kopru foxy --ayar x y")
        self.assertIn("humble", hata)

    def test_yuklu_ortama_uyulur(self):
        cikti, hata = self.calistir(["humble", "jazzy"], ROS_DISTRO="humble", AMENT_PREFIX_PATH="/x")
        self.assertEqual(cikti, "kopru humble --ayar x y")
        self.assertNotIn("gurultu", hata)  # Yüklü ortamın üstüne yeniden yüklenmez.
        self.assertEqual(self.calistir(["humble", "noetic"], ROS_DISTRO="noetic")[0], "ros1 --ayar x y")

    def test_yalniz_adi_verilen_dagitim_yuklenir(self):
        self.assertEqual(self.calistir(["humble", "jazzy"], ROS_DISTRO="humble")[1].strip(), "gurultu")

    def test_yalniz_noetic(self):
        self.assertEqual(self.calistir(["noetic"])[0], "ros1 --ayar x y")
        cikti, hata = self.calistir(["noetic"], ros1=False)
        self.assertTrue(cikti.startswith("kopru"))  # Köprü sözleşmeye uygun `ros_yok` yazar.
        self.assertIn("ROS 1", hata)

    def test_ros_yok(self):
        self.assertEqual(self.calistir([])[0], "kopru None --ayar x y")


if __name__ == "__main__":
    unittest.main()
