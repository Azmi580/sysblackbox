"""Canlı testlerin ROS 2 yayıncıları. Kullanım:

    publisher_ros2.py sabit|yavaslayan|ikili|hizli
    publisher_ros2.py ayarli NAMESPACE NODE TOPIC HZ    (Rust testleri)
"""

import sys
import threading
import time

import rclpy
from geometry_msgs.msg import PointStamped
from rclpy.executors import ExternalShutdownException, SingleThreadedExecutor
from rclpy.node import Node
from std_msgs.msg import Header, String


def sabit():
    """10 Hz; adını ve namespace'ini komut satırından alır."""
    d = Node("ad_verilmedi")
    y = d.create_publisher(PointStamped, "nokta", 10)

    def yolla():
        m = PointStamped()
        m.header.stamp = d.get_clock().now().to_msg()
        y.publish(m)
    d.create_timer(0.1, yolla)
    return [d]


def yavaslayan():
    """İlk 12 saniye 20 Hz, sonra 4 Hz; adı kodun içinde."""
    d = Node("yavaslayan", namespace="/deneme")
    y = d.create_publisher(Header, "yavas", 10)
    bas = time.monotonic()
    sayac = [0]

    def yolla():
        sayac[0] += 1
        if time.monotonic() - bas < 12 or sayac[0] % 5 == 0:
            y.publish(Header(stamp=d.get_clock().now().to_msg()))
    d.create_timer(0.05, yolla)
    return [d]


def ikili():
    """Tek süreçte iki node: biri best_effort ve ileri saatli yayın yapar, öteki reliable dinler (uyumsuz)."""
    from rclpy.qos import qos_profile_sensor_data
    a, b = Node("ikili_a", namespace="/deneme"), Node("ikili_b", namespace="/deneme")
    y1 = a.create_publisher(String, "uyumsuz", qos_profile_sensor_data)
    b.create_subscription(String, "uyumsuz", lambda _m: None, 10)
    y2 = b.create_publisher(Header, "ileri", 10)

    def yolla():
        y1.publish(String(data="x"))
        damga = b.get_clock().now().to_msg()
        damga.sec += 3600
        y2.publish(Header(stamp=damga))
    a.create_timer(0.1, yolla)
    return [a, b]


def hizli():
    """500 Hz; köprünün kendi yükünü ölçmek için."""
    d = Node("hizli", namespace="/deneme")
    y = d.create_publisher(PointStamped, "hizli", 10)
    d.create_timer(0.002, lambda: y.publish(PointStamped()))
    return [d]


def ayarli(uzay, ad, topic, hz):
    """Node adı, topic ve hız dışarıdan gelir; stdin'den okunan her satır yeni hızdır."""
    d = Node(ad, namespace=uzay)
    y = d.create_publisher(PointStamped, topic, 10)

    def yolla():
        m = PointStamped()
        m.header.stamp = d.get_clock().now().to_msg()
        m.header.frame_id = "mesajin_icerigi"
        y.publish(m)

    def hizlari_oku(zamanlayici):
        for satir in sys.stdin:
            yeni = d.create_timer(1.0 / float(satir), yolla)
            d.destroy_timer(zamanlayici)
            zamanlayici = yeni
    ilk = d.create_timer(1.0 / float(hz), yolla)
    threading.Thread(target=hizlari_oku, args=(ilk,), daemon=True).start()
    return [d]


SENARYOLAR = {"sabit": sabit, "yavaslayan": yavaslayan, "ikili": ikili, "hizli": hizli}


def main():
    rclpy.init()
    y = SingleThreadedExecutor()
    for d in ayarli(*sys.argv[2:6]) if sys.argv[1] == "ayarli" else SENARYOLAR[sys.argv[1]]():
        y.add_node(d)
    try:
        y.spin()
    except (KeyboardInterrupt, ExternalShutdownException):
        pass


main()
