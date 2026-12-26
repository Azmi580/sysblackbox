#!/usr/bin/python3 -I
"""Testlerin sahte köprüsü. Ortam: SAHTE = davranış, SAHTE_KAYIT = PID'lerin ve komutların yazıldığı dosya."""

import json
import os
import signal
import sys
import threading
import time

KIP = os.environ["SAHTE"]
KAYIT = os.environ["SAHTE_KAYIT"]


def kaydet(metin):
    with open(KAYIT, "a", encoding="ascii") as d:
        d.write(metin + "\n")


def yaz(**alanlar):
    ham(json.dumps(alanlar).encode() + b"\n")


def ham(veri):
    sys.stdout.buffer.write(veri)
    sys.stdout.buffer.flush()


def komutlari_oku():
    kabul = 0
    for satir in sys.stdin:
        k = json.loads(satir)
        kaydet(f"{k['komut']} {k['topic']}")
        ret = KIP == "tek_yer" and k["komut"] == "izle" and kabul >= 1
        kabul += {"izle": 0 if ret else 1, "birak": -1}[k["komut"]]
        yaz(tur="cevap", komut=k["komut"], topic=k["topic"], sonuc="hata" if ret else "tamam",
            neden="sinir_dolu" if ret else None)
        if k["komut"] == "izle" and not ret:
            yaz(tur="olcum", zaman_ms=int(time.time() * 1000), pencere_ms=5000,
                topicler=[{"topic": k["topic"], "durum": "olculuyor", "hz": 10.0}])
            if KIP == "kopan":
                sys.stderr.write("deneme: koptu\n")
                sys.stderr.flush()
                os._exit(7)
    if KIP != "inatci":
        os._exit(0)


kaydet(f"pid {os.getpid()}")
if KIP == "inatci":
    signal.signal(signal.SIGTERM, signal.SIG_IGN)
if KIP == "sessiz":
    time.sleep(60)
yaz(tur="surum", sozlesme=2 if KIP == "yeni_surum" else 1, kopru="deneme")
if KIP == "ros_yok":
    yaz(tur="hata", kod="ros_yok")
    sys.exit(3)
if KIP == "ros_baslamadi":
    yaz(tur="hata", kod="ros_baslamadi")
    sys.exit(4)
yaz(tur="hazir", ros="noetic" if KIP == "roscore" else "humble", rmw=None, domain=None)
if KIP == "bozuk":
    ham(b"bu json degil\n\xff\xfe\n{\"tur\":\"durum\",\"cpu_yuzde\":\"x\"}\n{\"tur\":\"gelecek\"}\n")
if KIP == "dev_satir":
    ham(b'{"tur":"durum","x":"' + b"x" * 20_000_000 + b'"}\n')
threading.Thread(target=komutlari_oku, daemon=True).start()
yaz(tur="dugumler", tur_no=1, parca=1, parca_sayisi=2, dugumler=[{"ad": "a", "uzay": "/"}])
yaz(tur="dugumler", tur_no=1, parca=2, parca_sayisi=2, dugumler=[{"ad": "b", "uzay": "/r"}])
bas = time.monotonic()
while KIP != "donan":
    yaz(tur="durum", cpu_yuzde=1.0, **({"roscore": time.monotonic() - bas > 0.6} if KIP == "roscore" else {}))
    if KIP != "yagmur":
        time.sleep(0.05)
time.sleep(60)
