"""start.sh doğru ROS'u ve doğru köprüyü seçiyor mu? ROS gerektirmez."""

import os
import subprocess
import tempfile
import unittest

ROS = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))


class Baslat(unittest.TestCase):
    """start.sh'nin kopyası sahte bir /opt/ros ile denenir."""

    def calistir(self, kurulu, ayar=None, **ortam):
        with tempfile.TemporaryDirectory() as d:
            for ad in kurulu:
                os.makedirs(f"{d}/opt/{ad}")
                with open(f"{d}/opt/{ad}/setup.sh", "w") as f:
                    f.write(f"echo gurultu\nROS_DISTRO={ad}\nexport ROS_DISTRO\n")
            os.mkdir(f"{d}/ros")
            with open(f"{ROS}/start.sh") as f:
                betik = f.read()
            self.assertIn("/opt/ros", betik)
            with open(f"{d}/ros/start.sh", "w") as f:
                f.write(betik.replace("/opt/ros", f"{d}/opt"))
            for surum in ("ros1", "ros2"):
                os.mkdir(f"{d}/ros/{surum}")
                with open(f"{d}/ros/{surum}/bridge.py", "w") as f:
                    f.write(f"import os, sys\nprint('{surum}', os.environ.get('ROS_DISTRO'), *sys.argv[1:])\n")
            os.makedirs(f"{d}/.config/sysblackbox")
            if ayar is not None:
                with open(f"{d}/.config/sysblackbox/ayar.yaml", "w") as f:
                    f.write(ayar)
            s = subprocess.run(["/bin/sh", f"{d}/ros/start.sh", "--ayar", "x y"], capture_output=True, text=True,
                               env={"PATH": "/usr/bin:/bin", "HOME": d, **ortam})
            return s.stdout.strip(), s.stderr

    def test_en_yeni_secilir(self):
        self.assertEqual(self.calistir(["humble"])[0], "ros2 humble --ayar x y")
        self.assertEqual(self.calistir(["humble", "jazzy", "noetic"])[0], "ros2 jazzy --ayar x y")
        self.assertEqual(self.calistir(["humble", "jazzy", "lyrical"])[0], "ros2 lyrical --ayar x y")
        self.assertEqual(self.calistir(["foxy", "noetic"])[0], "ros2 foxy --ayar x y")
        self.assertEqual(self.calistir(["jazzy", "kilted", "rolling"])[0], "ros2 kilted --ayar x y")

    def test_ayar_hepsinden_once_gelir(self):
        def sec(deger, **k):
            return self.calistir(["foxy", "noetic"], ayar=f"kara_kutu:\n  ros_dagitimi: {deger}\n", **k)
        self.assertEqual(sec("noetic")[0], "ros1 noetic --ayar x y")
        self.assertEqual(sec('"noetic"  # açıklama', ROS_DISTRO="foxy", AMENT_PREFIX_PATH="/x")[0], "ros1 noetic --ayar x y")
        self.assertEqual(sec("foxy", ROS_DISTRO="noetic", ROS_PACKAGE_PATH="/x")[0], "ros2 foxy --ayar x y")
        for gecersiz in ("", "../foxy", "$(id)", "noetic; id"):
            self.assertEqual(sec(gecersiz)[0], "ros2 foxy --ayar x y")
        cikti, hata = sec("humble")
        self.assertEqual(cikti, "ros2 foxy --ayar x y")
        self.assertIn("humble", hata)

    def test_yuklu_ortama_uyulur(self):
        cikti, hata = self.calistir(["humble", "jazzy"], ROS_DISTRO="humble", AMENT_PREFIX_PATH="/x")
        self.assertEqual(cikti, "ros2 humble --ayar x y")
        self.assertNotIn("gurultu", hata)  # Yüklü ortamın üstüne yeniden yüklenmez.
        self.assertEqual(self.calistir(["humble", "noetic"], ROS_DISTRO="noetic")[0], "ros1 noetic --ayar x y")

    def test_yalniz_adi_verilen_dagitim_yuklenir(self):
        self.assertEqual(self.calistir(["humble", "jazzy"], ROS_DISTRO="humble")[1].strip(), "gurultu")

    def test_yalniz_noetic(self):
        self.assertEqual(self.calistir(["noetic"])[0], "ros1 noetic --ayar x y")

    def test_ros_yok(self):
        self.assertEqual(self.calistir([])[0], "ros2 None --ayar x y")


if __name__ == "__main__":
    unittest.main()
