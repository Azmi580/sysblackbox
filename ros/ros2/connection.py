"""rclpy'ye dokunan ince katman. Yalnız dinler; hiçbir yayıncı, servis veya istemci açmaz."""

import os

import rclpy
from ament_index_python import get_resource
from rclpy.impl.implementation_singleton import rclpy_implementation
from rclpy.node import Node
from rclpy.parameter import Parameter
from rclpy.qos import QoSDurabilityPolicy, QoSHistoryPolicy, QoSProfile, QoSReliabilityPolicy
from rosidl_runtime_py.utilities import get_message

import legacy_rclpy
from common.core import tip_paketi

try:
    from rclpy.event_handler import SubscriptionEventCallbacks
except ImportError:  # Humble'da modülün adı farklı.
    from rclpy.qos_event import SubscriptionEventCallbacks

try:
    from rclpy.qos import QoSCompatibility, qos_check_compatible

    def _uyumlu(yayin, abone):
        return qos_check_compatible(yayin, abone)[0] != QoSCompatibility.ERROR
except ImportError:  # Foxy
    _uyumlu = legacy_rclpy.qos_uyumlu

try:
    from rclpy.signals import SignalHandlerOptions
    _SINYAL = {"signal_handler_options": SignalHandlerOptions.NO}
except ImportError:  # Foxy ve Galactic: sinyale yalnız executor dokunur, köprü onu kullanmaz.
    _SINYAL = {}

# Bu süreden uzun deadline "yok" demektir (DDS sonsuzu çok büyük bir sayıyla anlatır).
_SONSUZ_NS = 10**9 * 86400 * 365


class _SessizYayinci:
    def publish(self, _mesaj):
        pass


class _SessizDugum(Node):
    """rclpy her node için `/parameter_events` yayıncısı açar ve açılışta bir mesaj yollar; burada kapalı."""

    def create_publisher(self, *_a, **_k):
        return _SessizYayinci()


class RosBaglanti:
    def __init__(self):
        rclpy.init(args=["--ros-args", "--disable-rosout-logs", "--disable-external-lib-logs"], **_SINYAL)
        # Alt çizgiyle başlayan node ROS araçlarında gizli sayılır.
        # Jazzy ve sonrası her node'a tür açıklama servisi ekler; o da kapatılır. Humble bu ayarı yok sayar.
        self.dugum = _SessizDugum(f"_sysblackbox_kopru_{os.getpid()}", use_global_arguments=False,
                                  enable_rosout=False, start_parameter_services=False,
                                  parameter_overrides=[Parameter("start_type_description_service", value=False)])
        self._uyum = {}

    def bilgi(self):
        return {
            "ros": os.environ.get("ROS_DISTRO"),
            "rmw": rclpy.get_rmw_implementation_identifier(),
            "domain": self._domain(),
            "yalniz_yerel": os.environ.get("ROS_LOCALHOST_ONLY") == "1",
        }

    def _domain(self):
        try:
            return self.dugum.context.get_domain_id()
        except AttributeError:  # Foxy
            no = os.environ.get("ROS_DOMAIN_ID", "")
            return int(no) if no.isdigit() else 0

    def kapat(self):
        self.dugum.destroy_node()
        rclpy.try_shutdown()

    def mesaj_sinifi(self, tip):
        """Türü yalnız kurulu bir ROS arayüz paketindeyse yükler; yoksa None."""
        paket = tip_paketi(tip)
        if paket is None:
            return None
        try:
            get_resource("rosidl_interfaces", paket)
            return get_message(tip)
        except Exception:
            return None

    @staticmethod
    def damgali_mi(sinif):
        """Mesaj zaman damgasıyla mı başlıyor? (ilk alan Header ya da mesajın kendisi Header)"""
        ilk = next(iter(sinif.get_fields_and_field_types().items()), None)
        return ilk in (("header", "std_msgs/Header"), ("stamp", "builtin_interfaces/Time"))

    def abone_ol(self, topic, sinif, derinlik):
        # best_effort + volatile her yayıncıyla uyumludur ve yayıncıyı onay beklemeye zorlamaz.
        qos = QoSProfile(depth=derinlik, reliability=QoSReliabilityPolicy.BEST_EFFORT,
                         durability=QoSDurabilityPolicy.VOLATILE)
        return self.dugum.create_subscription(
            sinif, topic, lambda _m: None, qos, raw=True,
            event_callbacks=SubscriptionEventCallbacks(use_default_callbacks=False))

    def bekleme_kumesi(self, sayi):
        """Executor yerine: her mesajda bütün listeyi yeniden kurmadığı için hızlı topic'te çok daha az CPU."""
        if not hasattr(rclpy_implementation, "WaitSet"):  # Foxy
            return legacy_rclpy.BeklemeKumesi(sayi, self.dugum.context)
        return rclpy_implementation.WaitSet(sayi, 0, 0, 0, 0, 0, self.dugum.context.handle)

    @staticmethod
    def mesaj_al(abonelik, sinif):
        """`(ham bayt, bilgi)`; bekleyen mesaj yoksa None."""
        tutamac = abonelik.handle
        if not hasattr(tutamac, "take_message"):  # Foxy
            return legacy_rclpy.mesaj_al(tutamac, sinif)
        return tutamac.take_message(sinif, True)

    @staticmethod
    def qos_ozeti(q):
        bilinmiyor = q.history in (QoSHistoryPolicy.UNKNOWN, QoSHistoryPolicy.SYSTEM_DEFAULT)
        deadline = q.deadline.nanoseconds
        return {
            "guvenilirlik": legacy_rclpy.politika_adi(q.reliability),
            "kalicilik": legacy_rclpy.politika_adi(q.durability),
            "gecmis": None if bilinmiyor else legacy_rclpy.politika_adi(q.history),
            "derinlik": None if bilinmiyor else q.depth,
            "deadline_ms": deadline / 1e6 if 0 < deadline < _SONSUZ_NS else None,
            "canlilik": legacy_rclpy.politika_adi(q.liveliness),
        }

    def qos_uyumlu(self, yayin_anahtar, yayin, abone_anahtar, abone):
        anahtar = (yayin_anahtar, abone_anahtar)
        if anahtar not in self._uyum:
            if len(self._uyum) > 1000:
                self._uyum.clear()
            self._uyum[anahtar] = _uyumlu(yayin, abone)
        return self._uyum[anahtar]

    @staticmethod
    def dinlenebilir(yayin_qos):
        """Aboneliğimiz en gevşek QoS ile açılır; yalnız tanınmayan güvenilirlik uyumsuz sayılır."""
        return any(q["guvenilirlik"] in ("reliable", "best_effort") for q in yayin_qos)
