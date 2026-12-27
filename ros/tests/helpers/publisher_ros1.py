"""Canlı testlerin ROS 1 yayıncıları. Kullanım: publisher_ros1.py TÜR NODE_ADI"""

import sys

import rospy
from geometry_msgs.msg import PointStamped
from rosgraph_msgs.msg import Clock
from std_msgs.msg import String


def damgali(topic, hz, kayma=0.0):
    y = rospy.Publisher(topic, PointStamped, queue_size=10)

    def gonder(_olay):
        m = PointStamped()
        m.header.stamp = rospy.Time.now() + rospy.Duration(kayma)
        m.header.frame_id = "gizli_icerik"
        y.publish(m)
    return rospy.Timer(rospy.Duration(1.0 / hz), gonder)


def main():
    tur, ad = sys.argv[1:3]
    rospy.init_node(ad)
    if tur == "sabit":
        damgali("/deneme/nokta", 10)
        damgali("/deneme/ileri", 10, kayma=30.0)
        metin = rospy.Publisher("/deneme/metin", String, queue_size=10)
        rospy.Timer(rospy.Duration(0.1), lambda _o: metin.publish("gizli_icerik"))
    elif tur == "yavaslayan":
        t = damgali("/deneme/yavas", 20)
        rospy.sleep(8)
        t.shutdown()
        damgali("/deneme/yavas", 3)
    elif tur == "hizli":
        damgali("/deneme/hizli", 500)
    elif tur == "saat":  # Simülasyon saati: 100. saniyeden başlar.
        saat = rospy.Publisher("/clock", Clock, queue_size=10)
        nokta = rospy.Publisher("/deneme/nokta", PointStamped, queue_size=10)
        import time
        sn = 100.0
        while not rospy.is_shutdown():
            saat.publish(rospy.Time.from_sec(sn))
            m = PointStamped()
            m.header.stamp = rospy.Time.from_sec(sn)
            nokta.publish(m)
            sn += 0.1
            time.sleep(0.1)
        return
    rospy.spin()


main()
