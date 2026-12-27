"""Foxy'nin rclpy'sinde bulunmayan parçaların karşılıkları. `ros_baglanti` yenisi varsa onu kullanır."""

import re

from rclpy.impl.implementation_singleton import rclpy_implementation as _rclpy

_SONSUZ_NS = 10**9 * 86400 * 365


class BeklemeKumesi:
    """Yeni rclpy'deki `WaitSet` sınıfının burada kullanılan kısmı."""

    def __init__(self, sayi, baglam):
        self._kume = _rclpy.rclpy_get_zero_initialized_wait_set()
        with baglam.handle as b:
            _rclpy.rclpy_wait_set_init(self._kume, sayi, 0, 0, 0, 0, 0, b)

    def __del__(self):
        _rclpy.rclpy_destroy_wait_set(self._kume)

    def clear_entities(self):
        _rclpy.rclpy_wait_set_clear_entities(self._kume)

    def add_subscription(self, tutamac):
        with tutamac as t:
            _rclpy.rclpy_wait_set_add_entity("subscription", self._kume, t)

    def wait(self, sure_ns):
        _rclpy.rclpy_wait(self._kume, sure_ns)

    def get_ready_entities(self, tur):
        return _rclpy.rclpy_get_ready_entities(tur, self._kume)


def mesaj_al(tutamac, sinif):
    """`(ham bayt, bilgi)`; mesaj yoksa None."""
    with tutamac as t:
        sonuc = _rclpy.rclpy_take(t, sinif, True)
    return sonuc if sonuc and sonuc[0] is not None else None


def _sure(d):
    """0 ve çok büyük değer "sınır yok" demektir."""
    return d.nanoseconds if 0 < d.nanoseconds < _SONSUZ_NS else float("inf")


def politika_adi(deger):
    """Foxy'de adlar `RMW_QOS_POLICY_HISTORY_KEEP_LAST` biçimindedir; yalnız sonu alınır."""
    return re.sub(r"^rmw_qos_policy_(history|reliability|durability|liveliness)_", "", deger.name.lower())


def qos_uyumlu(yayin, abone):
    """DDS kuralı: yayıncının sunduğu, abonenin istediğinden zayıf olamaz. Bilinmeyen değer uyumsuz sayılmaz."""
    def cift(alan):
        return politika_adi(getattr(yayin, alan)), politika_adi(getattr(abone, alan))

    return not (
        cift("reliability") == ("best_effort", "reliable")
        or cift("durability") == ("volatile", "transient_local")
        or cift("liveliness") == ("automatic", "manual_by_topic")
        or _sure(yayin.deadline) > _sure(abone.deadline)
        or _sure(yayin.liveliness_lease_duration) > _sure(abone.liveliness_lease_duration)
    )
