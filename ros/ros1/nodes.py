"""ROS 1 node'larının yaşayıp yaşamadığı ve hangi süreç olduğu.

roscore, öldürülen node'u listesinden silmez; bu yüzden her node'un kendisine sorulur (`getPid`).
Node'un söylediği PID tek başına yetmez: konteynerdeki node kendi iç numarasını söyler. Sorulan portu
gerçekten o sürecin dinlediği /proc'tan doğrulanırsa "kesin" denir.
"""

import os
from collections import namedtuple

from common.processes import Eslesme, stat_coz

BILINMIYOR = Eslesme()

# goruldu: son yoklamada yaşıyordu. cevapladi: en az bir kez cevap verdi.
Kayit = namedtuple("Kayit", "uri goruldu cevapladi eslesme baslangic")


def port_inode(port, kok="/proc"):
    """Bu portu dinleyen soketlerin numaraları."""
    bulunan = set()
    for ad in ("tcp", "tcp6"):
        try:
            with open("{}/net/{}".format(kok, ad)) as d:
                next(d, None)
                for satir in d:
                    a = satir.split()
                    if a[3] == "0A" and int(a[1].rpartition(":")[2], 16) == port:
                        bulunan.add(a[9])
        except (OSError, ValueError, IndexError):
            continue
    return bulunan


def portu_dinliyor(pid, port, kok="/proc"):
    """Süreç bu portu dinliyor mu? Sürece bakma iznimiz yoksa None."""
    hedefler = {"socket:[{}]".format(i) for i in port_inode(port, kok)}
    dizin = "{}/{}/fd".format(kok, pid)
    try:
        fdler = os.listdir(dizin)
    except PermissionError:
        return None
    except OSError:
        return False
    for fd in fdler:
        try:
            if os.readlink(os.path.join(dizin, fd)) in hedefler:
                return True
        except OSError:
            continue
    return False


def baslangic_oku(pid, kok="/proc"):
    try:
        with open("{}/{}/stat".format(kok, pid), "rb") as d:
            durum, _, baslangic = stat_coz(d.read(4096))
    except (OSError, ValueError, IndexError):
        return None
    return None if durum in ("Z", "X") else baslangic


def surece_bagla(y, kok="/proc"):
    """Cevap veren node için `(Eslesme, süreç başlangıcı)`."""
    if not y.yerel:
        return Eslesme(makine="baska"), None
    baslangic = baslangic_oku(y.pid, kok)
    dinliyor = portu_dinliyor(y.pid, y.port, kok) if baslangic is not None else False
    if dinliyor is False:  # PID bu bilgisayarın numarası değil (ör. konteynerdeki node).
        return Eslesme(makine="bu"), None
    if dinliyor is None:
        return Eslesme(y.pid, "olasi", ("xmlrpc",), (), "bu"), baslangic
    return Eslesme(y.pid, "kesin", ("xmlrpc", "port"), (), "bu"), baslangic


class DugumYoklama:
    """Node'ları yoklar, sonuçları hatırlar.

    uri_bul(ad): roscore'daki adres ya da None. yokla(uri): rpc.Yoklama. eslestir(f, liste): map gibi, paralel.
    """

    def __init__(self, tablo, yokla, eslestir=map, bagla=surece_bagla):
        self._tablo = tablo
        self._yokla = yokla
        self._eslestir = eslestir
        self._bagla = bagla
        self.kayitlar = {}

    def surec_canli(self, ad):
        k = self.kayitlar.get(ad)
        return bool(k and k.eslesme.pid and self._tablo.yasiyor(k.eslesme.pid, k.baslangic))

    def tur(self, adlar, uri_bul, tazele):
        """Yaşayan node adlarını döner. `tazele`: iyi durumdakilere de yeniden sor."""
        sorulacak = []
        for ad in adlar:
            k = self.kayitlar.get(ad)
            if k and k.goruldu and not tazele and (k.eslesme.pid is None or self.surec_canli(ad)):
                continue
            sorulacak.append((ad, uri_bul(ad) or (k.uri if k else None)))
        for (ad, uri), y in zip(sorulacak, self._eslestir(self._sor, [u for _, u in sorulacak])):
            self.kayitlar[ad] = self._isle(ad, uri, y)
        return {ad for ad in adlar if self.kayitlar[ad].goruldu}

    def unut(self, tutulacak):
        self.kayitlar = {a: k for a, k in self.kayitlar.items() if a in tutulacak}

    def _sor(self, uri):
        return self._yokla(uri) if uri else None

    def _isle(self, ad, uri, y):
        eski = self.kayitlar.get(ad) or Kayit(uri, False, False, BILINMIYOR, None)
        if y is None:
            return eski._replace(goruldu=False)
        if y.sonuc == "cevap":
            eslesme, baslangic = self._bagla(y)
            return Kayit(uri, True, True, eslesme, baslangic)
        if y.sonuc == "kapali":
            goruldu = False
        elif eski.eslesme.pid:
            goruldu = self.surec_canli(ad)  # Meşgul node geç cevap verebilir.
        else:
            # Hiç ulaşılamamış node ölü sayılmaz: roscore'da kayıtlı ama ağ ayarı eksik olabilir.
            goruldu = not eski.cevapladi
        return eski._replace(uri=uri, goruldu=goruldu)
