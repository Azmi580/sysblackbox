"""Node -> PID eşleme.

Yalnız kendi kullanıcımızın süreçlerine bakılır. Komut satırında parola olabileceği için yalnız bellekte
ayrıştırılır: saklanmaz, çıktıya ve log'a yazılmaz.

Kanıtlar, güçlüden zayıfa:
- kimlik: Fast DDS uç nokta kimliğinin içinde makine kimliği ve PID'in son 16 biti bulunur.
- arguman: `__node:=` ve `__ns:=` argümanları.
- ayni_katilimci: aynı DDS katılımcısındaki başka bir node'un süreci biliniyor (component container).
- ad: süreç adı node adıyla aynı.
"""

import os
import re
from dataclasses import dataclass, field

FASTDDS = b"\x01\x0f"
ON_EK_BOYU = 12  # DDS kimliğinin katılımcıya ait kısmı

_KURAL = re.compile(r"(?:([A-Za-z0-9_/]+):)?__(node|name|ns):=([A-Za-z0-9_/~]+)")
_SIM = re.compile(r"(?:[A-Za-z0-9_/*]+:)?use_sim_time:=(true|false)", re.IGNORECASE)
_EN_UZUN_ARGUMAN = 256 * 1024
# Süreç açıldıktan hemen sonra başka programa dönüşebilir (exec); bu yaşa kadar yeniden okunur.
_OTURMA_SN = 15


@dataclass
class Surec:
    pid: int
    baslangic: int
    ust: int
    adlar: frozenset = frozenset()
    node_adlari: frozenset = frozenset()
    uzay: str = None  # `__ns:=` verilmediyse None
    sim: bool = None
    kesinlesti: bool = field(default=False, compare=False)
    ros: bool = field(default=False, compare=False)


@dataclass(frozen=True)
class Eslesme:
    pid: int = None
    kesinlik: str = "bilinmiyor"  # kesin / olasi / bilinmiyor
    kanit: tuple = ()
    adaylar: tuple = ()
    makine: str = None  # bu / baska / None


def argumanlari_coz(argumanlar):
    """`(node adları, namespace, use_sim_time)` döner; başka hiçbir argüman dışarı çıkmaz."""
    adlar, uzay, sim = set(), None, None
    for a in argumanlar:
        m = _KURAL.fullmatch(a)
        if m:
            if m[2] == "ns":
                uzay = uzay or "/" + m[3].strip("/")
            else:
                adlar.add(m[3])
            continue
        m = _SIM.fullmatch(a)
        if m:
            sim = m[1].lower() == "true"
    return frozenset(adlar), uzay, sim


def _oku(yol, sinir):
    with open(yol, "rb") as d:
        return d.read(sinir)


def stat_coz(ham):
    """/proc/PID/stat içinden `(durum, üst pid, başlangıç)`. Süreç adında boşluk ve parantez olabilir."""
    alanlar = ham[ham.rindex(b")") + 2:].split()
    return alanlar[0].decode("ascii"), int(alanlar[1]), int(alanlar[19])


class SurecTablosu:
    def __init__(self, kok="/proc"):
        self._kok = kok
        self._uid = os.getuid()
        self._tik = os.sysconf("SC_CLK_TCK")
        self.surecler = {}

    def yasiyor(self, pid, baslangic):
        try:
            durum, _, b = stat_coz(_oku(f"{self._kok}/{pid}/stat", 4096))
        except (OSError, ValueError, IndexError):
            return False
        return b == baslangic and durum not in ("Z", "X")

    def tara(self):
        """Üreteç: ölçümü bekletmemek için her süreçten sonra durur."""
        try:
            acik = float(_oku(f"{self._kok}/uptime", 256).split()[0])
            pidler = [int(a) for a in os.listdir(self._kok) if a.isdigit()]
        except (OSError, ValueError, IndexError):
            return
        yeni = {}
        for pid in pidler:
            s = self._surec_oku(pid, acik)
            if s:
                yeni[pid] = s
            yield
        self.surecler = yeni

    def _surec_oku(self, pid, acik):
        dizin = f"{self._kok}/{pid}"
        try:
            if os.stat(dizin).st_uid != self._uid:
                return None
            durum, ust, baslangic = stat_coz(_oku(f"{dizin}/stat", 4096))
            if durum in ("Z", "X"):
                return None
            eski = self.surecler.get(pid)
            if eski and eski.baslangic == baslangic and eski.kesinlesti:
                eski.ust = ust
                return eski
            argumanlar = [a.decode("utf-8", "replace")
                          for a in _oku(f"{dizin}/cmdline", _EN_UZUN_ARGUMAN).split(b"\0")]
            kisa = _oku(f"{dizin}/comm", 64).decode("utf-8", "replace").strip()
        except (OSError, ValueError, IndexError):
            return None
        # Program adı ve yorumlayıcıyla çalışan betiğin adı.
        adlar = {kisa} | {re.sub(r"\.py$", "", os.path.basename(a)) for a in argumanlar[:2]}
        node_adlari, uzay, sim = argumanlari_coz(argumanlar)
        return Surec(pid, baslangic, ust, frozenset(adlar - {""}), node_adlari, uzay, sim,
                     kesinlesti=acik - baslangic / self._tik > _OTURMA_SN)

    def ros_mu(self, s):
        """Süreç ROS kitaplığını yüklemiş mi? Yalnız aday süreçler için bakılır."""
        if not s.ros:
            try:
                with open(f"{self._kok}/{s.pid}/maps", "rb") as d:
                    s.ros = any(b"/librcl.so" in satir or b"/librmw" in satir for satir in d)
            except OSError:
                pass
        return s.ros


def _yapraklar(adaylar, tablo):
    """`ros2 run` gibi sarmalayıcılar aynı argümanları taşır; asıl node en alttaki süreçtir."""
    pidler = {s.pid for s in adaylar}
    ustler = set()
    for s in adaylar:
        ust, gorulen = s.ust, set()
        while ust in tablo and ust not in gorulen:
            gorulen.add(ust)
            if ust in pidler:
                ustler.add(ust)
            ust = tablo[ust].ust
    return [s for s in adaylar if s.pid not in ustler]


def _tek(adaylar, kesinlik, kanit, makine=None):
    if len(adaylar) == 1:
        return Eslesme(adaylar[0].pid, kesinlik, kanit, (), makine)
    return Eslesme(adaylar=tuple(sorted(s.pid for s in adaylar)), makine=makine)


def _argumanla(ad, uzay, tablo, ros_mu):
    """`(namespace'i de tutanlar, yalnız adı tutanlar)`"""
    tam, zayif = [], []
    for s in tablo.values():
        if ad not in s.node_adlari or not ros_mu(s):
            continue
        if (s.uzay or "/") == uzay:
            tam.append(s)
        elif s.uzay is None:  # Namespace kodun içinde verilmiş olabilir.
            zayif.append(s)
    return _yapraklar(tam, tablo), _yapraklar(zayif, tablo)


def _celisiyor(s, ad, uzay):
    """Süreç argümanla başka bir ad veya namespace almış mı?"""
    return bool(s.node_adlari) and ad not in s.node_adlari or s.uzay is not None and s.uzay != uzay


def _on_ek_esle(on_ek, ad, uzay, tek, tablo, ros_mu, makineler, yalniz_yerel):
    tam, zayif = _argumanla(ad, uzay, tablo, ros_mu)
    if on_ek is not None and on_ek[:2] == FASTDDS:
        makine = on_ek[2:4]
        if not yalniz_yerel and makineler and makine not in makineler:
            return Eslesme(makine="baska")
        son16 = pid_son16(on_ek)
        # Son 16 bit başka süreçle çakışabilir: argümanı çelişen elenir. Component container'daki parçalar da
        # burada elenir ama `esle` onları kapsayıcının katılımcısından bulur.
        adaylar = [s for s in tablo.values()
                   if s.pid & 0xFFFF == son16 and not _celisiyor(s, ad, uzay) and ros_mu(s)]
        ortak = [s for s in tam if s in adaylar]
        if len(ortak) == 1:
            makineler.add(makine)
            return _tek(ortak, "kesin", ("kimlik", "arguman"), "bu")
        if yalniz_yerel or makine in makineler:
            return _tek(adaylar, "kesin", ("kimlik",), "bu")
        return _tek(adaylar, "olasi", ("kimlik",))
    if not tek:  # Aynı adlı node'lardan hangisinin bu süreç olduğunu argüman söylemez.
        return Eslesme(adaylar=tuple(sorted(s.pid for s in tam or zayif)))
    if tam:
        return _tek(tam, "kesin", ("arguman",))
    if zayif:
        return _tek(zayif, "olasi", ("arguman",))
    # Çekirdek süreç adını 15 karakterde keser.
    return _tek([s for s in tablo.values() if (ad in s.adlar or ad[:15] in s.adlar) and ros_mu(s)],
                "olasi", ("ad",))


def pid_son16(on_ek):
    return int.from_bytes(on_ek[4:6], "little")


def olenleri_ayikla(on_ekler, olen_pid):
    """Öldüğü bilinen sürecin kimliğini çıkarır; geriye kimlik kalmıyorsa dokunmaz."""
    kalan = frozenset(o for o in on_ekler if o[:2] != FASTDDS or pid_son16(o) != olen_pid & 0xFFFF)
    return kalan or on_ekler


def esle(dugumler, tablo, ros_mu, makineler, yalniz_yerel=False):
    """Node'ları süreçlere bağlar.

    dugumler: `{(ad, namespace): (DDS ön ekleri, aynı adlı node sayısı)}`
    makineler: bu bilgisayara ait olduğu anlaşılan makine kimlikleri; yenisi öğrenilirse eklenir.
    """
    def tur():
        return {(d, o): _on_ek_esle(o, *d, sayi == 1 and len(on_ekler) < 2, tablo, ros_mu, makineler, yalniz_yerel)
                for d, (on_ekler, sayi) in dugumler.items() for o in (on_ekler or (None,))}

    bilinen = len(makineler)
    parcalar = tur()
    if len(makineler) != bilinen:
        parcalar = tur()  # Makine kimliği öğrenildi; ötekilerin kesinliği değişebilir.

    # Aynı katılımcı aynı süreç demektir.
    katilimci = {}
    for (_, o), e in parcalar.items():
        if o is not None and e.kesinlik == "kesin":
            katilimci.setdefault(o, set()).add(e.pid)
    sonuc = {}
    for d, (on_ekler, sayi) in dugumler.items():
        bulunan = []
        for o in on_ekler or (None,):
            e = parcalar[d, o]
            if e.kesinlik != "kesin" and len(katilimci.get(o, ())) == 1:
                e = Eslesme(next(iter(katilimci[o])), "kesin", ("ayni_katilimci",), (), e.makine)
            bulunan.append(e)
        pidler = {e.pid for e in bulunan}
        if len(pidler) == 1 and (sayi == 1 or on_ekler):
            sonuc[d] = min(bulunan, key=lambda e: e.kesinlik == "kesin")
        else:  # Aynı adlı birden çok node: hangisinin hangi süreç olduğu ayırt edilemez.
            adaylar = {p for p in pidler if p} | {p for e in bulunan for p in e.adaylar}
            sonuc[d] = Eslesme(adaylar=tuple(sorted(adaylar)))
    return sonuc
