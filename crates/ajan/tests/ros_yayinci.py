"""ROS kaydı denemesinin yayıncısı. Argüman: node adı, hız. stdin'den gelen her satır yeni hızdır."""

import sys
import threading

import rclpy
from geometry_msgs.msg import PointStamped

rclpy.init()
d = rclpy.create_node(sys.argv[1], namespace="/kayit_deneme")
y = d.create_publisher(PointStamped, sys.argv[1] + "/nokta", 10)


def yolla():
    m = PointStamped()
    m.header.stamp = d.get_clock().now().to_msg()
    m.header.frame_id = "mesajin_icerigi"
    y.publish(m)


def hiz_ver(hz):
    global zamanlayici
    zamanlayici = d.create_timer(1.0 / hz, yolla)


def komutlari_oku():
    for satir in sys.stdin:
        eski = zamanlayici
        hiz_ver(float(satir))
        d.destroy_timer(eski)


hiz_ver(float(sys.argv[2]))
threading.Thread(target=komutlari_oku, daemon=True).start()
rclpy.spin(d)
