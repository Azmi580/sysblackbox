"""`common` birim testleri. ROS gerektirmez."""

import json
import os
import struct
import sys
import tempfile
import unittest

sys.path.insert(0, os.path.dirname(os.path.dirname(os.path.abspath(__file__))))

from common import core as c
from common import processes as s
from common import settings

MS = 10**6
SN = 10**9


def olcer(pencere_ms=5000):
    return c.Istatistik(pencere_ms, negatif_tolerans_ms=50, asiri_ms=60000)


class Komut(unittest.TestCase):
    def test_gecerli(self):
        self.assertEqual(c.komut_coz(b'{"komut":"izle","topic":"/a/_b1"}'), ("izle", "/a/_b1"))
        self.assertEqual(c.komut_coz(b'{"komut":"birak","topic":"/a"}'), ("birak", "/a"))

    def test_gecersiz(self):
        for satir, kod in ((b"{", "bozuk_json"), (b"\xff", "bozuk_json"), (b"[" * 4000, "bozuk_json"),
                           (b"[]", "bilinmeyen_komut"), (b'{"komut":"yayinla","topic":"/a"}', "bilinmeyen_komut"),
                           (b'{"komut":["izle"],"topic":"/a"}', "bilinmeyen_komut"),
                           (b'{"komut":"izle"}', "gecersiz_topic"), (b'{"komut":"izle","topic":"a"}', "gecersiz_topic"),
                           (b'{"komut":"izle","topic":"/a/"}', "gecersiz_topic"),
                           (b'{"komut":"izle","topic":"/a\\n"}', "gecersiz_topic")):
            with self.subTest(satir[:40]), self.assertRaisesRegex(ValueError, kod):
                c.komut_coz(satir)

    def test_satir_ayirma(self):
        a = c.SatirAyirici()
        self.assertEqual(a.ekle(b"bir\ni"), [b"bir"])
        self.assertEqual(a.ekle(b"ki\n\n"), [b"iki"])
        self.assertEqual(a.ekle(b"x" * 5000), [])
        self.assertEqual(a.ekle(b"x" * 5000 + b"\nson\n"), [None, b"son"])


class Satir(unittest.TestCase):
    def test_buyuk_liste_bolunur_ve_sinir_asilmaz(self):
        ogeler = [{"ad": f"/{i}" + "x" * 250} for i in range(3000)]
        satirlar = c.parcala({"tur": "t"}, "liste", ogeler)
        self.assertGreater(len(satirlar), 2)
        toplam = []
        for i, satir in enumerate(satirlar, 1):
            self.assertLessEqual(len(satir), c.EN_UZUN_SATIR)
            self.assertEqual(satir.count(b"\n"), 1)
            veri = json.loads(satir)
            self.assertEqual((veri["parca"], veri["parca_sayisi"]), (i, len(satirlar)))
            toplam += veri["liste"]
        self.assertEqual(toplam, ogeler)

    def test_bos_liste_tek_satir(self):
        self.assertEqual(json.loads(c.parcala({}, "l", [])[0])["l"], [])

    def test_yabanci_ad(self):
        self.assertEqual(c.temiz_ad('/a"\n<b>\u202e'), "/a???b??")
        self.assertEqual(len(c.temiz_ad("a" * 9999)), c.EN_UZUN_AD)
        self.assertTrue(c.gizli_mi("/a/_b"))
        self.assertFalse(c.gizli_mi("/a_b"))

    def test_tip_denetimi(self):
        self.assertEqual(c.tip_paketi("std_msgs/msg/Header"), "std_msgs")
        for kotu in ("os", "../x/msg/A", "a.b/msg/C", "std_msgs/srv/A", "std_msgs/msg/A\n"):
            self.assertIsNone(c.tip_paketi(kotu))


class Damga(unittest.TestCase):
    def test_bayt_sirasi(self):
        self.assertEqual(c.damga_coz(b"\0\1\0\0" + struct.pack("<iI", 5, 7)), 5 * SN + 7)
        self.assertEqual(c.damga_coz(b"\0\0\0\0" + struct.pack(">iI", 5, 7)), 5 * SN + 7)

    def test_bozuk(self):
        self.assertIsNone(c.damga_coz(b"\0\1\0\0abc"))
        self.assertIsNone(c.damga_coz(b"\0\1\0\0" + struct.pack("<iI", 5, SN)))


class Olcum(unittest.TestCase):
    def test_duzenli_10_hz(self):
        o = olcer()
        for i in range(101):
            o.ekle(100 * SN + i * 100 * MS, 50)
        z = o.ozet(110 * SN)
        self.assertEqual((z["hz"], z["sapma_ms"], z["en_uzun_bosluk_ms"]), (10.0, 0.0, 100.0))
        self.assertEqual((z["bayt_sn"], z["mesaj_sayisi"], z["yas_durumu"]), (500, 101, "baslik_yok"))

    def test_sapma_ve_bosluk(self):
        o = olcer()
        for t in (0, 100, 200, 600, 700):
            o.ekle(SN + t * MS, 1)
        z = o.ozet(SN + 700 * MS)
        self.assertEqual(z["en_uzun_bosluk_ms"], 400.0)
        self.assertAlmostEqual(z["sapma_ms"], 129.9, places=1)

    def test_yayin_durunca_hiz_duser(self):
        o = olcer()
        for i in range(11):
            o.ekle(SN + i * 100 * MS, 1)
        self.assertEqual(o.ozet(2 * SN + 3 * SN)["hz"], 2.5)
        z = o.ozet(20 * SN)
        self.assertEqual((z["hz"], z["en_uzun_bosluk_ms"]), (0, 18000.0))

    def test_seyrek_topic(self):
        o = olcer()
        for i in range(3):
            o.ekle((10 + i * 10) * SN, 1)
        self.assertEqual(o.ozet(30 * SN)["hz"], 0.1)
        self.assertEqual(o.ozet(38 * SN)["hz"], 0.1)

    def test_mesaj_yok_ve_tek_mesaj(self):
        o = olcer()
        self.assertIsNone(o.ozet(SN)["hz"])
        o.ekle(SN, 1)
        self.assertIsNone(o.ozet(2 * SN)["hz"])
        self.assertEqual(o.ozet(2 * SN)["sessizlik_ms"], 1000.0)

    def test_saat_geri_giderse_pencere_sifirlanir(self):
        o = olcer()
        o.ekle(10 * SN, 1)
        o.ekle(5 * SN, 1)
        o.ekle(5 * SN + 100 * MS, 1)
        self.assertEqual(o.ozet(5 * SN + 100 * MS)["hz"], 10.0)

    def test_yas(self):
        o = olcer()
        o.ekle(100 * SN, 1, 100 * SN - 20 * MS)
        o.ekle(101 * SN, 1, 101 * SN - 40 * MS)
        z = o.ozet(101 * SN)
        self.assertEqual((z["yas_ms"], z["yas_en_cok_ms"], z["yas_durumu"]), (30.0, 40.0, "tamam"))

    def test_uyumsuz_saat(self):
        for damga, durum in ((200 * SN, "saat_uyumsuz"), (1 * SN, "saat_uyumsuz"), (0, "damga_bos")):
            o = olcer()
            o.ekle(100 * SN, 1, damga)
            z = o.ozet(100 * SN)
            self.assertEqual((z["yas_ms"], z["yas_durumu"]), (None, durum))


class Takip(unittest.TestCase):
    def test_kisa_kaybolus_cokme_degil(self):
        t = c.DugumTakip(3, 10)
        t.guncelle({"/a"}, 1)
        self.assertEqual(t.guncelle(set(), 2) + t.guncelle(set(), 3), [])
        self.assertEqual(t.kayitlar["/a"]["durum"], "bekliyor")
        t.guncelle({"/a"}, 4)
        self.assertEqual((t.kayitlar["/a"]["durum"], t.kayitlar["/a"]["geri_gelme"]), ("var", 0))

    def test_kaybolma_zamani_son_gorulmedir(self):
        t = c.DugumTakip(3, 10)
        t.guncelle({"/a"}, 1)
        self.assertEqual([t.guncelle(set(), z) for z in (2, 3, 4, 5)], [[], [], [("/a", 1)], []])
        self.assertEqual(t.kayitlar["/a"]["kaybolma_ms"], 1)
        t.guncelle({"/a"}, 9)
        self.assertEqual((t.kayitlar["/a"]["gorunme_ms"], t.kayitlar["/a"]["geri_gelme"]), (9, 1))

    def test_kaybolan_siniri(self):
        t = c.DugumTakip(2, 1)
        t.guncelle({"/a"}, 1)
        t.guncelle({"/b"}, 2)
        t.guncelle(set(), 3)
        t.guncelle(set(), 4)
        self.assertEqual(list(t.kayitlar), ["/b"])


def kimlik(pid, makine=b"AB", son=b"\0" * 6):
    return s.FASTDDS + makine + (pid & 0xFFFF).to_bytes(2, "little") + son


def surec(pid, node=(), uzay=None, ust=1, adlar=()):
    return s.Surec(pid, 1, ust, frozenset(adlar), frozenset(node), uzay)


class Esleme(unittest.TestCase):
    def esle(self, dugumler, surecler, makineler=None, ros=lambda _: True, **k):
        girdi = {d: (frozenset(o), n) for d, (o, n) in dugumler.items()}
        self.makineler = set() if makineler is None else makineler
        return s.esle(girdi, {p.pid: p for p in surecler}, ros, self.makineler, **k)

    def bir(self, on_ekler, surecler, sayi=1, uzay="/", **k):
        return self.esle({("a", uzay): (on_ekler, sayi)}, surecler, **k)["a", uzay]

    def test_arguman_cozme(self):
        self.assertEqual(s.argumanlari_coz(["x", "-r", "__node:=a", "-r", "__ns:=/r/", "-p", "use_sim_time:=true"]),
                         (frozenset({"a"}), "/r", True))
        self.assertEqual(s.argumanlari_coz(["eski:__node:=b", "--parola=__node:=c", "sh -c __node:=d e"]),
                         (frozenset({"b"}), None, None))

    def test_stat_adinda_parantez(self):
        ham = b"5 (a) b (c) S 3 " + b"0 " * 17 + b"777 0"
        self.assertEqual(s.stat_coz(ham), ("S", 3, 777))

    def test_arguman_tek(self):
        e = self.bir([], [surec(10, ["a"]), surec(11, ["b"])])
        self.assertEqual((e.pid, e.kesinlik, e.kanit), (10, "kesin", ("arguman",)))

    def test_namespace(self):
        self.assertEqual(self.bir([], [surec(10, ["a"], "/r")], uzay="/r").kesinlik, "kesin")
        self.assertEqual(self.bir([], [surec(10, ["a"])], uzay="/r").kesinlik, "olasi")
        self.assertIsNone(self.bir([], [surec(10, ["a"], "/x")], uzay="/r").pid)

    def test_sarmalayici_elenir(self):
        self.assertEqual(self.bir([], [surec(10, ["a"]), surec(11, ust=10), surec(12, ["a"], ust=11)]).pid, 12)

    def test_belirsizse_tahmin_yok(self):
        e = self.bir([], [surec(10, ["a"]), surec(20, ["a"])])
        self.assertEqual((e.pid, e.kesinlik, e.adaylar), (None, "bilinmiyor", (10, 20)))
        self.assertIsNone(self.bir([], [surec(10, ["a"])], sayi=2).pid)

    def test_ros_olmayan_surec_sayilmaz(self):
        self.assertIsNone(self.bir([], [surec(10, ["a"])], ros=lambda _: False).pid)

    def test_surec_adi_yalniz_olasi(self):
        e = self.bir([], [surec(10, adlar=["a"])])
        self.assertEqual((e.pid, e.kesinlik, e.kanit), (10, "olasi", ("ad",)))

    def test_kimlik(self):
        pid = 70000  # 16 bite sığmayan PID
        e = self.bir([kimlik(pid)], [surec(pid)])
        self.assertEqual((e.pid, e.kesinlik), (pid, "olasi"))
        self.assertEqual(self.bir([kimlik(pid)], [surec(pid)], yalniz_yerel=True).kesinlik, "kesin")
        self.assertEqual(self.bir([kimlik(pid)], [surec(pid)], makineler={b"AB"}).kesinlik, "kesin")
        baska = self.bir([kimlik(pid)], [surec(pid, ["a"])], makineler={b"CD"})
        self.assertEqual((baska.pid, baska.makine), (None, "baska"))

    def test_kimlik_argumani_yalanlar(self):
        self.assertIsNone(self.bir([kimlik(99)], [surec(10, ["a"])]).pid)

    def test_makine_kimligi_ogrenilir(self):
        r = self.esle({("b", "/"): ([kimlik(20)], 1), ("z", "/"): ([kimlik(10)], 1)},
                      [surec(10, ["z"]), surec(20)])
        self.assertEqual({e.kesinlik for e in r.values()}, {"kesin"})
        self.assertEqual(self.makineler, {b"AB"})

    def test_ayni_surecte_iki_node(self):
        on_ek = b"\x01\x10" + b"x" * 10  # PID taşımayan kimlik
        r = self.esle({("kutu", "/"): ([on_ek], 1), ("parca", "/"): ([on_ek], 1)}, [surec(10, ["kutu"])])
        self.assertEqual((r["parca", "/"].pid, r["parca", "/"].kanit), (10, ("ayni_katilimci",)))

    def test_son16_cakisinca_celisen_surec_elenir(self):
        celisen = surec(10, ["z"])
        self.assertIsNone(self.bir([kimlik(10)], [celisen], yalniz_yerel=True).pid)
        self.assertIsNone(self.bir([kimlik(10)], [surec(10, uzay="/x")], yalniz_yerel=True).pid)
        e = self.bir([kimlik(10)], [celisen, surec(10 + 65536)], yalniz_yerel=True)
        self.assertEqual((e.pid, e.kesinlik), (10 + 65536, "kesin"))

    def test_component_container_celisen_sayilmaz(self):
        # Parçaların adı kapsayıcının argümanında yazmaz; aynı katılımcıda oldukları için yine bulunurlar.
        r = self.esle({("kutu", "/"): ([kimlik(10)], 1), ("parca", "/"): ([kimlik(10)], 1)}, [surec(10, ["kutu"])])
        self.assertEqual((r["parca", "/"].pid, r["parca", "/"].kesinlik), (10, "kesin"))

    def test_ayni_adli_node_yalniz_argumanla_kesin_olmaz(self):
        o1, o2 = b"\x01\x10" + b"x" * 10, b"\x01\x10" + b"y" * 10
        for on_ekler in ([o1, o2], [o1], []):
            with self.subTest(len(on_ekler)):
                e = self.bir(on_ekler, [surec(10, ["a"]), surec(20)], sayi=2)
                self.assertEqual((e.pid, e.kesinlik, e.adaylar), (None, "bilinmiyor", (10,)))
        # Aynı katılımcıdaki başka node'lara da yanlış PID bulaşmamalı.
        r = self.esle({("a", "/"): ([o1, o2], 2), ("b", "/"): ([o2], 1)}, [surec(10, ["a"])])
        self.assertIsNone(r["b", "/"].pid)

    def test_olen_surecin_kimligi_ayiklanir(self):
        eski, yeni = kimlik(70000), kimlik(70001)
        self.assertEqual(s.olenleri_ayikla(frozenset({eski, yeni}), 70000), {yeni})
        self.assertEqual(s.olenleri_ayikla(frozenset({eski}), 70000), {eski})

    def test_proc_okuma(self):
        t = s.SurecTablosu()
        list(t.tara())
        ben = t.surecler[os.getpid()]
        self.assertTrue(t.yasiyor(ben.pid, ben.baslangic))
        self.assertFalse(t.yasiyor(ben.pid, ben.baslangic + 1))
        self.assertFalse(t.ros_mu(ben))


class Ayar(unittest.TestCase):
    def test_gecersiz_deger_varsayilana_doner(self):
        v = settings.yukle()
        with tempfile.NamedTemporaryFile("w", suffix=".yaml") as d:
            d.write("olcum: {en_cok_izlenen: 99, kuyruk: 20, pencere_ms: true}\nkesif: 5\n")
            d.flush()
            a = settings.yukle(d.name)
        self.assertEqual(a["olcum"]["kuyruk"], 20)
        self.assertEqual(a["olcum"]["en_cok_izlenen"], 8)
        self.assertEqual(a["olcum"]["pencere_ms"], v["olcum"]["pencere_ms"])
        self.assertEqual(a["kesif"], v["kesif"])

    def test_bozuk_ve_buyuk_dosya(self):
        for icerik in ("a: [", "x" * 70000):
            with tempfile.NamedTemporaryFile("w") as d:
                d.write(icerik)
                d.flush()
                self.assertEqual(settings.yukle(d.name), settings.yukle())


if __name__ == "__main__":
    unittest.main()
