"""roscore'a ve node'lara giden XML-RPC istekleri. Karşı taraf güvenilmezdir: süre ve boy sınırlıdır.

Buradan yalnız okuyan çağrılar yapılır (`getPid` ve roscore'un sorgu çağrıları).
"""

import socket
import time
import xmlrpc.client
from collections import namedtuple
from urllib.parse import urlsplit

EN_BUYUK_NODE_CEVABI = 64 * 1024
EN_BUYUK_ROSCORE_CEVABI = 32 * 1024 * 1024

# sonuc: cevap / kapali (bağlantı reddedildi) / zaman_asimi / adres_yok / bozuk
Yoklama = namedtuple("Yoklama", "sonuc pid yerel port")


class AdresYok(Exception):
    pass


class Adresler:
    """Makine adlarını adrese çevirir; bulunamayan adı da hatırlar, çünkü DNS cevabı saniyeler sürebilir."""

    def __init__(self, saklama_sn):
        self._saklama = saklama_sn
        self._bilinen = {}

    def bul(self, host, port):
        son, adres = self._bilinen.get(host, (0, None))
        if time.monotonic() >= son:
            try:
                aile, _, _, _, hedef = socket.getaddrinfo(host, port, type=socket.SOCK_STREAM)[0]
                adres = (aile, hedef[0])
            except (OSError, UnicodeError):
                adres = None
            if len(self._bilinen) > 1000:
                self._bilinen.clear()
            self._bilinen[host] = (time.monotonic() + self._saklama, adres)
        if adres is None:
            raise AdresYok()
        return adres


def _kalan(son):
    kalan = son - time.monotonic()
    if kalan <= 0:
        raise socket.timeout()
    return kalan


def istek(uri, govde, sure_sn, en_buyuk, adresler):
    """XML gövdesini yollar; `(cevap gövdesi, aynı makine mi, port)` döner. Toplam süre sınırlıdır."""
    u = urlsplit(uri)
    if u.scheme != "http" or not u.hostname or not u.port:
        raise ValueError("geçersiz adres")
    aile, ip = adresler.bul(u.hostname, u.port)
    son = time.monotonic() + sure_sn
    with socket.socket(aile, socket.SOCK_STREAM) as s:
        s.settimeout(_kalan(son))
        s.connect((ip, u.port))
        # Kendi adresine bağlanan sokette iki uç aynı adrestir.
        karsi = s.getpeername()[0]
        yerel = karsi == s.getsockname()[0] or karsi.startswith("127.") or karsi == "::1"
        s.sendall(b"POST /RPC2 HTTP/1.0\r\nHost: " + u.hostname.encode("idna") + b"\r\nContent-Type: text/xml\r\n"
                  b"Content-Length: " + str(len(govde)).encode() + b"\r\n\r\n" + govde)
        ham, boy = bytearray(), None
        while boy is None or len(ham) < boy:
            s.settimeout(_kalan(son))
            parca = s.recv(65536)
            if not parca:
                break
            ham += parca
            if len(ham) > en_buyuk:
                raise ValueError("cevap çok büyük")
            if boy is None and b"\r\n\r\n" in ham:
                boy = _toplam_boy(bytes(ham))
    bas, _, icerik = bytes(ham).partition(b"\r\n\r\n")
    if bas.split(b" ", 2)[1:2] != [b"200"]:
        raise ValueError("beklenmeyen HTTP cevabı")
    return icerik, yerel, u.port


def _toplam_boy(ham):
    """Başlıkla birlikte beklenen bayt sayısı; bildirilmemişse sonsuz (bağlantı kapanana dek okunur)."""
    bas = ham.partition(b"\r\n\r\n")[0]
    for satir in bas.split(b"\r\n")[1:]:
        ad, _, deger = satir.partition(b":")
        if ad.strip().lower() == b"content-length":
            return len(bas) + 4 + int(deger)
    return float("inf")


def xml_coz(icerik):
    if b"<!" in icerik:  # Belge türü tanımı, küçük cevabı bellekte dev boyuta şişirebilir.
        raise ValueError("beklenmeyen XML")
    return xmlrpc.client.loads(icerik)[0]


class Tasima(xmlrpc.client.Transport):
    """rosgraph.Master'ın süre sınırı olmayan bağlantısının yerine geçer."""

    def __init__(self, uri, sure_sn, adresler):
        super().__init__()
        self._ayrinti = (uri, sure_sn, adresler)

    def request(self, host, handler, request_body, verbose=False):
        uri, sure, adresler = self._ayrinti
        return xml_coz(istek(uri, request_body, sure, EN_BUYUK_ROSCORE_CEVABI, adresler)[0])


def yokla(uri, soran, sure_sn, adresler):
    """Node'a PID'ini sorar."""
    govde = xmlrpc.client.dumps((soran,), "getPid").encode()
    try:
        icerik, yerel, port = istek(uri, govde, sure_sn, EN_BUYUK_NODE_CEVABI, adresler)
        kod, _, pid = xml_coz(icerik)[0]
        if kod != 1 or type(pid) is not int or pid <= 0:
            raise ValueError("beklenmeyen cevap")
        return Yoklama("cevap", pid, yerel, port)
    except AdresYok:
        sonuc = "adres_yok"
    except ConnectionRefusedError:
        sonuc = "kapali"
    except OSError:
        sonuc = "zaman_asimi"  # Yol yok, bağlantı koptu: node'un yaşayıp yaşamadığı anlaşılamadı.
    except Exception:
        sonuc = "bozuk"
    return Yoklama(sonuc, None, None, None)
