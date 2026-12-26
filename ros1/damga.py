"""ROS 1 mesajının başındaki zaman damgası. Mesajın geri kalanına bakılmaz."""

import struct

_EN_UZUN_TANIM = 64 * 1024


def damgali_mi(tip, tanim):
    """Mesaj `Header` ile mi başlıyor? Tanım, yayıncının bağlantı bilgisinden gelir; tür kurulu olmasa da olur."""
    if tip == "std_msgs/Header":
        return True
    for satir in (tanim or "")[:_EN_UZUN_TANIM].split("\n"):
        satir = satir.split("#", 1)[0].strip()
        if satir.startswith("==="):
            return False  # Alanı olmayan mesaj; buradan sonrası alt türlerin tanımı.
        if satir and "=" not in satir:
            return satir.split()[0] in ("Header", "std_msgs/Header", "roslib/Header")
    return False


def damga_coz(ham):
    """Header `seq, secs, nsecs` ile başlar (küçük uçlu). Nanosaniye döner; doldurulmamış veya bozuksa 0."""
    if len(ham) < 12:
        return 0
    sn, ns = struct.unpack_from("<II", ham, 4)
    return sn * 10**9 + ns if ns < 10**9 else 0
