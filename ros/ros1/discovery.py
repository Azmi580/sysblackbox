"""Keşif ve abonelikler. roscore ya da bir node cevap vermeyince ölçüm durmasın diye ayrı iş parçacığındadır."""

import os
import threading
import time
from collections import namedtuple
from concurrent.futures import ThreadPoolExecutor

from common.processes import Eslesme

from nodes import DugumYoklama, Kayit, baslangic_oku

BOS_DURUM = ({}, {}, {}, {}, None)

Anlik = namedtuple("Anlik", "roscore yasayan toplam_dugum yayin abone servis tipler sim_saati kayitlar sure_ms")


class Kesif(threading.Thread):
    """`izlenen_al()` istenen topic'leri, `bildir(anlik)` her turun sonucunu taşır."""

    def __init__(self, ros, ayar, tablo, izlenen_al, bildir, log):
        super().__init__(daemon=True)
        self._ros = ros
        self._ayar = ayar
        self._izlenen_al = izlenen_al
        self._bildir = bildir
        self._log = log
        self._havuz = ThreadPoolExecutor(ayar["es_zamanli"])
        self._yoklama = DugumYoklama(tablo, ros.yokla, self._havuz.map)
        self._durum = BOS_DURUM
        self._roscore = False
        self._tur_no = 0
        self._acik = {}  # topic: (Izlenen, abonelik)
        self._uyandir = threading.Event()
        self._alindi = threading.Event()
        self._son_hata = None

    def uyandir(self):
        """İzlenecekler değişti; sonraki turu beklemeden abone ol."""
        self._uyandir.set()

    def alindi(self):
        """Ana iş parçacığı son sonucu işledi. O takılıyken sonuç biriktirilmez."""
        self._alindi.set()

    def run(self):
        while True:
            sonraki = time.monotonic() + self._ayar["aralik_ms"] / 1000
            try:
                self._alindi.clear()
                self._bildir(self._tur())
                while True:
                    self._abonelikleri_esitle()
                    if not self._uyandir.wait(max(0.0, sonraki - time.monotonic())):
                        break
                    self._uyandir.clear()
                self._alindi.wait()
            except Exception as h:  # Beklenmeyen hata keşfi kalıcı olarak durdurmasın.
                self._log("keşif turu tamamlanamadı: " + type(h).__name__)
                time.sleep(max(0.0, sonraki - time.monotonic()))

    def _tur(self):
        bas = time.monotonic()
        self._tur_no += 1
        onceki = self._roscore
        try:
            self._durum = self._ros.durum()
            self._roscore = True
        except Exception as h:
            # Son bilinen liste durur; node'lara doğrudan sorulabildiği için yaşayanlar yine izlenir.
            self._roscore = False
            hata = type(h).__name__
            if onceki or hata != self._son_hata:
                self._log("roscore'a ulaşılamadı: " + hata)
            self._son_hata = hata
        if self._roscore and not onceki:
            self._log("roscore bulundu")
        yayin, abone, servis, tipler, sim = self._durum
        hepsi = sorted({d for uclar in (yayin, abone, servis) for liste in uclar.values() for d in liste})
        adlar = hepsi[:self._ayar["en_cok_dugum"]]
        kendi = self._ros.ad
        if kendi in adlar:
            self._yoklama.kayitlar[kendi] = Kayit(
                None, True, True, Eslesme(os.getpid(), "kesin", ("kendi",), (), "bu"), baslangic_oku(os.getpid()))
        tazele = self._tur_no % self._ayar["yoklama_turu"] == 0 or self._roscore != onceki
        self._yoklama.unut(set(adlar))
        yasayan = self._yoklama.tur([a for a in adlar if a != kendi], self._adres, tazele)
        if kendi in adlar:
            yasayan.add(kendi)
        return Anlik(self._roscore, yasayan, len(hepsi), yayin, abone, servis, tipler, sim,
                     dict(self._yoklama.kayitlar), round((time.monotonic() - bas) * 1000, 1))

    def _adres(self, dugum):
        if not self._roscore:
            return None
        try:
            return self._ros.adres(dugum)
        except Exception:
            self._roscore = False  # Kalan node'lar için de zaman aşımı beklenmesin.
            return None

    def _abonelikleri_esitle(self):
        istenen = self._izlenen_al()
        for topic, (izlenen, abonelik) in list(self._acik.items()):
            if istenen.get(topic) is not izlenen:
                del self._acik[topic]
                abonelik.unregister()
            elif self._roscore and izlenen.kayit_turu < self._tur_no \
                    and self._ros.ad not in self._durum[1].get(topic, ()):
                izlenen.kayit_turu = self._tur_no
                self._ros.yeniden_kaydet(topic)
        for topic, izlenen in istenen.items():
            if topic in self._acik or not self._roscore or izlenen.hata:
                continue
            try:
                if not self._ros.katildi:
                    self._ros.katil()
                self._acik[topic] = (izlenen, self._ros.abone_ol(topic, izlenen.geldi))
                izlenen.kayit_turu = self._tur_no
                izlenen.abone = True
            except Exception as h:
                self._log("abone olunamadı: " + type(h).__name__)
                izlenen.hata = "abone_olunamadi"
