"""rospy ve rosgraph'a dokunan ince katman. Yalnız okur ve dinler."""

import os
import xmlrpc.client
from urllib.parse import urlsplit

import rosgraph
import rosgraph.names
import rospy
import rospy.client
import rospy.core
import rospy.topics
from rospy.impl.registration import Registration, get_registration_listeners

import rpc

KENDI_AD = "sysblackbox_kopru_{}".format(os.getpid())  # ROS 1'de `_` ile başlayan node adı geçersizdir.


class Ros1Baglanti:
    def __init__(self, zaman_asimi_sn, ad_onbellek_sn):
        self.ad = rosgraph.names.make_caller_id(KENDI_AD)
        self._sure = zaman_asimi_sn
        self._adresler = rpc.Adresler(ad_onbellek_sn)
        uri = rosgraph.get_master_uri()
        self._roscore = rosgraph.Master(self.ad, master_uri=uri)  # Adres bozuksa ValueError
        self._roscore.handle = xmlrpc.client.ServerProxy(
            uri, transport=rpc.Tasima(uri, zaman_asimi_sn, self._adresler))
        if (urlsplit(uri).hostname or "").startswith(("localhost", "127.")):
            # roscore bu makinede: rospy'nin açtığı portlar ağa kapalı kalsın.
            os.environ.pop("ROS_IP", None)
            os.environ["ROS_HOSTNAME"] = "localhost"
        self.katildi = False

    @staticmethod
    def bilgi():
        return {"ros": os.environ.get("ROS_DISTRO"), "rmw": None, "domain": None, "yalniz_yerel": False}

    # --- Okuma ---

    def durum(self):
        """`(yayınlar, abonelikler, servisler, türler, use_sim_time)`; roscore yoksa OSError, bozuksa başka hata."""
        yayin, abone, servis = ({str(ad): {str(d) for d in dugumler} for ad, dugumler in liste}
                                for liste in self._roscore.getSystemState())
        tipler = {str(ad): tip for ad, tip in self._roscore.getTopicTypes() if isinstance(tip, str)}
        try:
            sim = self._roscore.getParam("/use_sim_time")
        except rosgraph.MasterException:
            sim = None  # Hiç ayarlanmamış.
        return yayin, abone, servis, tipler, sim if isinstance(sim, bool) else None

    def adres(self, dugum):
        """Node'un roscore'daki adresi; kaydı yoksa None."""
        try:
            return self._roscore.lookupNode(dugum)
        except rosgraph.MasterException:
            return None

    def yokla(self, uri):
        return rpc.yokla(uri, self.ad, self._sure, self._adresler)

    # --- Dinleme ---

    def katil(self):
        """Ağa node olarak girer. rospy'nin kendiliğinden açtığı yayın, servis ve log dosyası kapatılır."""
        rospy.core.configure_logging = lambda *_a, **_k: None
        rospy.client.Service = lambda *_a, **_k: None  # ~get_loggers, ~set_logger_level
        # /enable_statistics açıksa rospy her abonelik için /statistics yayınlar.
        rospy.topics.SubscriberStatisticsLogger.is_enabled = classmethod(lambda _s: False)
        rospy.init_node(KENDI_AD, argv=[], disable_rosout=True, disable_rostime=True, disable_signals=True)
        self.ad = rospy.get_name()
        self.katildi = True

    def kapatildi(self):
        """Biri `rosnode kill` ile köprünün node'unu kapattı mı?"""
        return self.katildi and rospy.is_shutdown()

    @staticmethod
    def abone_ol(topic, geldi):
        # tcp_nodelay: küçük mesajlar yayıncı tarafında bekletilip yaşı büyütmesin.
        return rospy.Subscriber(topic, rospy.AnyMsg, geldi, tcp_nodelay=True)

    @staticmethod
    def yeniden_kaydet(topic):
        """roscore yeniden açılınca aboneliği ona bildirir; süren bağlantılar kopmaz."""
        get_registration_listeners().notify_added(topic, rospy.AnyMsg._type, Registration.SUB)

    def kapat(self):
        if self.katildi:
            rospy.signal_shutdown("kopru kapandi")
